//! The character builder: the rules and the characters inside the page
//! (`docs/architecture.md` section 6).
//!
//! [`Builder`] takes the place of the server. It holds a hidden campaign with one
//! player and answers the same requests with the same JSON, so the screens do not
//! know the difference.

mod answer;
#[cfg(target_arch = "wasm32")]
mod page;
mod shelf;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, sync::Arc};

use localtt_adapter::{character::CharacterFile, reference::IndexedSources, rng::ChaChaRng};
use localtt_core::types::{DiceResult, EntityId, PlayerId, StatblockEntity, UnixTime, Uuid};
use localtt_engine::{
    commands::{Command, CommandEnv},
    content::ReferenceSource,
    dice::{self, RollPlan},
    error::EngineError,
    executor::Executor,
    ports::store::CampaignSnapshot,
    services::{self, CommandOutcome},
    state::{LoadedCampaign, WorkingSet},
    transfer::{CharacterExport, copy_of, export_character},
};

#[cfg(target_arch = "wasm32")]
pub(crate) use self::page::{keeps, reopen, with};
use self::shelf::Kept;
#[cfg(target_arch = "wasm32")]
pub(crate) use self::shelf::is_kept;
pub use self::shelf::{MemoryShelf, NoRoom, Shelf};

/// The time of day where the builder runs.
pub type Clock = fn() -> UnixTime;

/// What a command needs from its surroundings.
struct Env {
    rules: Arc<IndexedSources>,
    clock: Clock,
    dice: ChaChaRng,
}

impl CommandEnv for Env {
    fn now(&self) -> UnixTime {
        (self.clock)()
    }

    fn reference(&self) -> &dyn ReferenceSource {
        self.rules.as_ref()
    }

    fn roll(&mut self, plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Ok(dice::roll(plan, &mut self.dice))
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// The characters of one person, and the rules.
pub struct Builder {
    executor: Executor,
    kept: Kept,
    player: PlayerId,
    rules: Arc<IndexedSources>,
    clock: Clock,
    unreadable: usize,
    /// Files that were read, but whose character is not added yet.
    opened: BTreeMap<EntityId, CharacterFile>,
}

impl Builder {
    /// Opens what is on `shelf`.
    #[must_use]
    pub fn open(shelf: Box<dyn Shelf>, rules: Arc<IndexedSources>, clock: Clock) -> Self {
        let mut kept = Kept::new(shelf);
        let (campaign, player) = kept.campaign();
        let (entities, unreadable) = kept.characters(player);
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign,
            entities,
            feed: Vec::new(),
            chat: Vec::new(),
        });
        let env = Env {
            rules: Arc::clone(&rules),
            clock,
            dice: ChaChaRng::new(),
        };
        Self {
            executor: Executor::new(Box::new(state), Box::new(env)),
            kept,
            player,
            rules,
            clock,
            unreadable,
            opened: BTreeMap::new(),
        }
    }

    /// How many characters were made by a newer version, or are damaged. They
    /// stay where they are.
    #[must_use]
    pub fn unreadable(&self) -> usize {
        self.unreadable
    }

    /// Whether the character changed since it was last in a PDF.
    #[must_use]
    pub fn is_unsaved(&self, id: EntityId) -> bool {
        let rev = self.rev(id);
        rev.is_some() && rev != self.kept.saved(id)
    }

    /// Makes a second character of `id` to try things out on. It has an id of its
    /// own and remembers where it came from.
    ///
    /// # Errors
    ///
    /// As [`export_character`], and when there is no room to keep it.
    pub fn duplicate(&mut self, id: EntityId) -> Result<EntityId, EngineError> {
        let copy = EntityId::new();
        let mut character = copy_of(self.export(id)?.character, copy);
        character.name.push_str(" (copy)");
        let file = self.kept.file(id);
        self.add(character, file)?;
        Ok(copy)
    }

    fn state(&self) -> &dyn WorkingSet {
        self.executor.state()
    }

    fn rev(&self, id: EntityId) -> Option<u64> {
        let entity = self.state().entity(id).ok()??;
        Some(entity.rev())
    }

    fn execute(&mut self, command: &Command) -> Result<CommandOutcome, EngineError> {
        if let Command::ImportCharacter { character } = command {
            let file = self.opened.remove(&character.id);
            let opened = file.is_some();
            let outcome = self.add(character.as_ref().clone(), file)?;
            if opened && let Some(rev) = self.rev(character.id) {
                self.kept.mark_saved(character.id, rev);
            }
            return Ok(outcome);
        }
        self.run(command)
    }

    fn run(&mut self, command: &Command) -> Result<CommandOutcome, EngineError> {
        let executed = self
            .executor
            .execute_as(&mut self.kept, self.player, command)?;
        Ok(services::outcome(self.state(), self.player, executed))
    }

    /// Adds a character with the file it came from. The file goes first, because
    /// a character without it could not be merged later.
    fn add(
        &mut self,
        character: StatblockEntity,
        file: Option<CharacterFile>,
    ) -> Result<CommandOutcome, EngineError> {
        let id = character.id;
        let known = self.rev(id).is_some();
        if !known && let Some(file) = &file {
            self.kept
                .keep_file(id, file)
                .map_err(|full| EngineError::Store(full.into()))?;
        }
        let added = self.run(&Command::ImportCharacter {
            character: Box::new(character),
        });
        if !known && added.is_err() {
            self.kept.forget_file(id);
        }
        added
    }

    fn export(&self, id: EntityId) -> Result<CharacterExport, EngineError> {
        export_character(self.state(), id, self.player)
    }

    /// The PDF of a character, with the version its campaign knows and the times
    /// of the PDFs before it.
    fn pdf(&mut self, id: EntityId) -> Result<Vec<u8>, EngineError> {
        let character = self.export(id)?.character;
        let now = (self.clock)();
        let file = match self.kept.file(id) {
            Some(file) => file.changed(character, now),
            None => CharacterFile::new(character, now),
        };
        let pdf = file.to_pdf(self.rules.as_ref())?;
        // Without room the next PDF does not name this one, and a campaign that
        // has this one asks more than it had to.
        let _ = self.kept.keep_file(id, &file);
        if let Some(rev) = self.rev(id) {
            self.kept.mark_saved(id, rev);
        }
        Ok(pdf)
    }
}
