//! Where the builder keeps its characters between two visits.

use std::collections::BTreeMap;

use localtt_adapter::{character::CharacterFile, load::load_checked};
use localtt_core::{
    builders::CampaignBuilder,
    types::{AnyEntity, Campaign, EntityId, PlayerId, StatblockEntity},
};
use localtt_engine::ports::store::{CampaignSnapshot, CampaignStore, StatePatch, StoreFault};
use serde::Serialize;

const CAMPAIGN: &str = "localtt.builder.campaign";
const CHARACTER: &str = "localtt.builder.character.";
const FILE: &str = "localtt.builder.file.";
const SAVED: &str = "localtt.builder.saved.";

/// Whether the text called `key` is one of the builder's documents.
#[cfg(target_arch = "wasm32")]
pub(crate) fn is_kept(key: &str) -> bool {
    [CAMPAIGN, CHARACTER, FILE, SAVED]
        .iter()
        .any(|name| key.starts_with(name))
}

/// A place for named texts, such as the storage of a browser.
pub trait Shelf: Send {
    /// The text called `key`.
    fn read(&self, key: &str) -> Option<String>;

    /// Keeps `text` as `key`.
    ///
    /// # Errors
    ///
    /// [`NoRoom`] when the place is full; what was there before stays.
    fn write(&mut self, key: &str, text: &str) -> Result<(), NoRoom>;

    /// Forgets `key`.
    fn remove(&mut self, key: &str);

    /// Every name in use, in any order.
    fn keys(&self) -> Vec<String>;
}

/// There is no room for a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRoom;

impl From<NoRoom> for StoreFault {
    fn from(NoRoom: NoRoom) -> Self {
        Self::Unavailable {
            message: "the browser has no room left".to_owned(),
        }
    }
}

/// A shelf that is gone with the page.
#[derive(Clone, Debug, Default)]
pub struct MemoryShelf(BTreeMap<String, String>);

impl Shelf for MemoryShelf {
    fn read(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn write(&mut self, key: &str, text: &str) -> Result<(), NoRoom> {
        self.0.insert(key.to_owned(), text.to_owned());
        Ok(())
    }

    fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn keys(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

/// The hidden campaign on its shelf, one text per document.
pub(super) struct Kept {
    shelf: Box<dyn Shelf>,
}

impl Kept {
    pub(super) fn new(shelf: Box<dyn Shelf>) -> Self {
        Self { shelf }
    }

    /// The campaign and its one player; starts a campaign if there is none.
    pub(super) fn campaign(&mut self) -> (Campaign, PlayerId) {
        self.known_campaign().unwrap_or_else(|| {
            let mut builder = CampaignBuilder::new("Characters");
            let player = builder.player("You");
            let campaign = builder.build();
            // Without room the first change says so.
            let _ = self.shelf.write(CAMPAIGN, &text_of(&campaign));
            (campaign, player)
        })
    }

    fn known_campaign(&self) -> Option<(Campaign, PlayerId)> {
        let campaign: Campaign = load_checked(&self.shelf.read(CAMPAIGN)?).ok()?;
        let player = campaign.players.first()?.id;
        Some((campaign, player))
    }

    /// The characters, all of them owned by `player`, and how many this version
    /// cannot read. Those stay on the shelf.
    pub(super) fn characters(&self, player: PlayerId) -> (Vec<AnyEntity>, usize) {
        let mut characters = Vec::new();
        let mut unreadable = 0;
        for key in self.shelf.keys() {
            if !key.starts_with(CHARACTER) {
                continue;
            }
            let text = self.shelf.read(&key).unwrap_or_default();
            match load_checked::<StatblockEntity>(&text) {
                Ok(mut sheet) => {
                    // The campaign may be younger than the character.
                    sheet.owner = player;
                    characters.push(AnyEntity::from(sheet));
                }
                Err(_) => unreadable += 1,
            }
        }
        characters.sort_by_key(AnyEntity::id);
        (characters, unreadable)
    }

    /// The file a character came from or was last saved as.
    pub(super) fn file(&self, id: EntityId) -> Option<CharacterFile> {
        let text = self.shelf.read(&format!("{FILE}{id}"))?;
        CharacterFile::from_json(text.as_bytes())
            .ok()
            .map(|read| read.file)
    }

    /// Remembers the file a character came from or was last saved as.
    pub(super) fn keep_file(&mut self, id: EntityId, file: &CharacterFile) -> Result<(), NoRoom> {
        self.shelf.write(&format!("{FILE}{id}"), &text_of(file))
    }

    pub(super) fn forget_file(&mut self, id: EntityId) {
        self.shelf.remove(&format!("{FILE}{id}"));
    }

    /// The revision that is in a PDF.
    pub(super) fn saved(&self, id: EntityId) -> Option<u64> {
        self.shelf.read(&format!("{SAVED}{id}"))?.parse().ok()
    }

    /// Remembers that this revision is in a PDF.
    pub(super) fn mark_saved(&mut self, id: EntityId, rev: u64) {
        // Without room the page keeps asking for a PDF, which is the safe side.
        let _ = self.shelf.write(&format!("{SAVED}{id}"), &rev.to_string());
    }

    /// Writes all of `texts` or none.
    fn write_all(&mut self, texts: Vec<(String, String)>) -> Result<(), NoRoom> {
        let mut before = Vec::with_capacity(texts.len());
        for (key, text) in texts {
            let old = self.shelf.read(&key);
            if let Err(full) = self.shelf.write(&key, &text) {
                self.put_back(before);
                return Err(full);
            }
            before.push((key, old));
        }
        Ok(())
    }

    fn put_back(&mut self, before: Vec<(String, Option<String>)>) {
        for (key, old) in before {
            self.shelf.remove(&key);
            if let Some(text) = old {
                // It fitted a moment ago.
                let _ = self.shelf.write(&key, &text);
            }
        }
    }
}

fn text_of(document: &impl Serialize) -> String {
    serde_json::to_string(document).expect("a document has only text keys")
}

impl CampaignStore for Kept {
    fn load(&self) -> Result<CampaignSnapshot, StoreFault> {
        let (campaign, player) = self.known_campaign().ok_or(StoreFault::NoCampaign)?;
        let (entities, _) = self.characters(player);
        Ok(CampaignSnapshot {
            campaign,
            entities,
            feed: Vec::new(),
            chat: Vec::new(),
        })
    }

    fn apply(&mut self, patch: &StatePatch<'_>) -> Result<(), StoreFault> {
        let campaign = patch.campaign.iter();
        let campaign = campaign.map(|campaign| (CAMPAIGN.to_owned(), text_of(campaign)));
        let characters = patch.upserts.iter();
        let characters =
            characters.map(|entity| (format!("{CHARACTER}{}", entity.id()), text_of(entity)));
        self.write_all(campaign.chain(characters).collect())?;
        for id in &patch.removals {
            for prefix in [CHARACTER, FILE, SAVED] {
                self.shelf.remove(&format!("{prefix}{id}"));
            }
        }
        Ok(())
    }
}
