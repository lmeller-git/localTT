//! Files attached to a document (see `docs/engine.md` section 4.10).
//!
//! The engine only keeps the list. The server stores the bytes before it
//! attaches a file and is the only one that can: a client that could name a file
//! id would read any file.

use localtt_core::types::{AnyEntity, AttachedFile, EntityId, FileId};

use super::{CommandEnv, Transition, load_creature, load_target, one_upsert, stamp};
use crate::{error::EngineError, state::WorkingSet};

/// The most files one document can have.
const MAX_FILES: usize = 50;

/// The longest file name, in characters.
const MAX_NAME: usize = 120;

/// The `AttachFile` command: adds a file whose bytes are stored already. A name
/// the document has gets a number.
pub(super) fn attach_file_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    file: &AttachedFile,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut document = load_target(state, entity, None)?;
    attach(document.files_mut(), file)?;
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// Adds `file` to the files of a document.
pub(super) fn attach(
    files: &mut Vec<AttachedFile>,
    file: &AttachedFile,
) -> Result<(), EngineError> {
    if files.len() >= MAX_FILES {
        return Err(EngineError::TooLarge {
            what: "files on one document",
            limit: MAX_FILES as u32,
        });
    }
    let name = free_name(files, &clean_name(&file.name)?);
    files.push(AttachedFile {
        id: file.id,
        name,
        size: file.size,
    });
    Ok(())
}

/// The `RemoveFile` command: takes a file off a document.
pub(super) fn remove_file_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    file: FileId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut document = load_target(state, entity, expected_rev)?;
    if let AnyEntity::Statblock(statblock) = &mut document
        && statblock.body.portrait == Some(file)
    {
        statblock.body.portrait = None;
    }
    let files = document.files_mut();
    let before = files.len();
    files.retain(|attached| attached.id != file);
    if files.len() == before {
        return Err(EngineError::Malformed {
            reason: format!("the document has no file {file}"),
        });
    }
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `SetPortrait` command: names one of the attached files.
pub(super) fn set_portrait_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    file: Option<FileId>,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut creature = load_creature(state, entity, expected_rev)?;
    if let Some(file) = file
        && !creature.files.iter().any(|attached| attached.id == file)
    {
        return Err(EngineError::Malformed {
            reason: format!("the document has no file {file}"),
        });
    }
    if creature.body.portrait == file {
        return Ok(Transition::empty());
    }
    creature.body.portrait = file;
    let mut document = AnyEntity::from(creature);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The last part of a path, without what would break a line of text.
fn clean_name(raw: &str) -> Result<String, EngineError> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(EngineError::Malformed {
            reason: format!("a file name has 1 to {MAX_NAME} characters"),
        });
    }
    Ok(name.to_owned())
}

/// `name`, or the first of `name-2`, `name-3` and so on that no file has.
fn free_name(files: &[AttachedFile], name: &str) -> String {
    let taken = |name: &str| files.iter().any(|file| file.name == name);
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    // One more candidate than files, so one of them is free.
    (2..files.len() + 3)
        .map(|number| format!("{stem}-{number}{ending}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            DiceResult,
            Entity,
            EntityKind,
            NoteBody,
            PlayerId,
            StatblockEntity,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{Command, apply},
        content::{EmptyReference, ReferenceSource},
        dice::RollPlan,
        ports::store::CampaignSnapshot,
        state::LoadedCampaign,
    };

    struct FixedEnv;

    impl CommandEnv for FixedEnv {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(1_750_000_000)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Err(EngineError::Environment {
                reason: "no dice source is configured".to_owned(),
            })
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    fn file(name: &str) -> AttachedFile {
        AttachedFile {
            id: FileId::new(),
            name: name.to_owned(),
            size: 3,
        }
    }

    /// A campaign with only `document`.
    fn state_with(document: AnyEntity) -> LoadedCampaign {
        LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: CampaignBuilder::new("Vault").build(),
            entities: vec![document],
            feed: Vec::new(),
            chat: Vec::new(),
        })
    }

    /// A campaign with one page that has `files`.
    fn page(files: Vec<AttachedFile>) -> (LoadedCampaign, EntityId) {
        let mut builder = CampaignBuilder::new("Vault");
        let dm = builder.dm("Dungeon Master");
        let id = EntityId::new();
        let text = String::new();
        let page = Entity::builder(EntityKind::Note, id, "Plot", dm, NoteBody { text })
            .files(files)
            .build()
            .expect("a note body fits its kind");
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: builder.build(),
            entities: vec![AnyEntity::from(page)],
            feed: Vec::new(),
            chat: Vec::new(),
        });
        (state, id)
    }

    fn attached(files: Vec<AttachedFile>, name: &str) -> Result<Vec<AttachedFile>, EngineError> {
        let (state, entity) = page(files);
        let command = Command::AttachFile {
            entity,
            file: file(name),
        };
        let transition = apply(&state, &command, &mut FixedEnv)?;
        Ok(transition.upserts[0].files().to_vec())
    }

    #[test]
    fn a_file_is_added_last_and_moves_the_revision() {
        let (state, entity) = page(vec![file("a.png")]);
        let added = file("b.pdf");
        let command = Command::AttachFile {
            entity,
            file: added.clone(),
        };

        let transition = apply(&state, &command, &mut FixedEnv).expect("the file fits");

        assert_eq!(transition.upserts[0].files()[1], added);
        assert_eq!(transition.upserts[0].rev(), 1);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let files = attached(vec![file("map.png"), file("map-2.png")], "map.png").expect("it fits");
        assert_eq!(files[2].name, "map-3.png");
        let files = attached(vec![file(".notes")], ".notes").expect("it fits");
        assert_eq!(files[1].name, ".notes-2");
    }

    #[test]
    fn a_name_loses_its_folders_and_control_characters() {
        for (raw, name) in [
            ("C:\\maps\\crypt.png", "crypt.png"),
            ("../../etc/passwd", "passwd"),
            (" a\n\tb.txt ", "ab.txt"),
        ] {
            assert_eq!(attached(Vec::new(), raw).expect(raw)[0].name, name);
        }
        for raw in ["", "  ", "maps/", &"x".repeat(MAX_NAME + 1)] {
            assert!(
                matches!(
                    attached(Vec::new(), raw),
                    Err(EngineError::Malformed { .. })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_document_holds_a_limited_number_of_files() {
        let files = (0..MAX_FILES).map(|n| file(&n.to_string())).collect();
        assert!(matches!(
            attached(files, "one more"),
            Err(EngineError::TooLarge { .. })
        ));
    }

    #[test]
    fn a_portrait_is_an_attached_file_and_goes_with_it() {
        // Arrange
        let face = file("face.png");
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(20, 20);
        let mut sheet = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set");
        sheet.files = vec![face.clone(), file("map.png")];
        let entity = sheet.id;
        let run = |sheet: &StatblockEntity, command: Command| {
            let state = state_with(sheet.clone().into());
            let mut transition = apply(&state, &command, &mut FixedEnv)?;
            Ok::<_, EngineError>(transition.upserts.pop().map(|document| match document {
                AnyEntity::Statblock(sheet) => sheet,
                other => panic!("expected a sheet, got {other:?}"),
            }))
        };
        let set = |file| Command::SetPortrait {
            entity,
            file,
            expected_rev: None,
        };

        // Act
        let shown = run(&sheet, set(Some(face.id))).expect("it is attached");
        let shown = shown.expect("the sheet changes");
        let remove = Command::RemoveFile {
            entity,
            file: face.id,
            expected_rev: None,
        };
        let removed = run(&shown, remove).expect("it is there");
        let hidden = run(&shown, set(None)).expect("nothing is needed for that");

        // Assert
        assert_eq!(shown.body.portrait, Some(face.id));
        assert_eq!(removed.expect("a file goes").body.portrait, None);
        assert_eq!(hidden.expect("the sheet changes").body.portrait, None);
        let again = run(&shown, set(Some(face.id))).expect("it is still attached");
        assert_eq!(again, None, "nothing changes");
        assert!(matches!(
            run(&sheet, set(Some(FileId::new()))),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn removing_takes_only_the_named_file() {
        let files = vec![file("a.png"), file("b.png")];
        let (state, entity) = page(files.clone());
        let remove = |file| Command::RemoveFile {
            entity,
            file,
            expected_rev: None,
        };

        let transition = apply(&state, &remove(files[0].id), &mut FixedEnv).expect("it is there");
        assert_eq!(transition.upserts[0].files(), &files[1..]);

        assert!(matches!(
            apply(&state, &remove(FileId::new()), &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
    }
}
