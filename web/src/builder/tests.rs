use std::sync::{Mutex, OnceLock};

use localtt_adapter::{character::ReadCharacter, pdf::PdfFile};
use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        Ability,
        AnyEntity,
        CampaignId,
        EntityKind,
        FileId,
        RefId,
        RefOrText,
        SpellEntryId,
    },
};
use localtt_protocol::{
    CampaignViewDto,
    CastDto,
    CastPlanDto,
    CatalogEntryDto,
    CommandDto,
    CommandOutcomeDto,
    ContentEntryDto,
    ContentKindDto,
    ContentSummaryDto,
    EntityViewDto,
    ErrorCode,
    FeedPageDto,
    HealthDto,
    ImportedSheetDto,
    LeftOutDto,
    NewSpellDto,
    SheetCheckDto,
    SheetViewDto,
    SourceInfoDto,
    SpellPlacementDto,
    SpellSummaryDto,
    endpoint::{self, Endpoint, Method},
};
use serde::de::DeserializeOwned;

use super::*;
use crate::{
    cast::{cast_command, components_text, usual_payment},
    import::add_command,
};

/// A shelf that outlives the builder, and has room for so many bytes.
#[derive(Clone)]
struct Drawer {
    texts: Arc<Mutex<MemoryShelf>>,
    room: usize,
}

impl Drawer {
    fn new(room: usize) -> Self {
        Self {
            texts: Arc::default(),
            room,
        }
    }

    fn texts(&self) -> std::sync::MutexGuard<'_, MemoryShelf> {
        self.texts.lock().expect("no test panics while it writes")
    }
}

impl Shelf for Drawer {
    fn read(&self, key: &str) -> Option<String> {
        self.texts().read(key)
    }

    fn write(&mut self, key: &str, text: &str) -> Result<(), NoRoom> {
        let mut texts = self.texts();
        let others = texts.keys().into_iter().filter(|known| known != key);
        let used: usize = others
            .filter_map(|known| texts.read(&known))
            .map(|text| text.len())
            .sum();
        if used + text.len() > self.room {
            return Err(NoRoom);
        }
        texts.write(key, text)
    }

    fn remove(&mut self, key: &str) {
        self.texts().remove(key);
    }

    fn keys(&self) -> Vec<String> {
        self.texts().keys()
    }
}

fn now() -> UnixTime {
    UnixTime::from_seconds(1_750_000_000)
}

fn open(drawer: &Drawer) -> Builder {
    static RULES: OnceLock<Arc<IndexedSources>> = OnceLock::new();
    let rules = RULES.get_or_init(|| Arc::new(IndexedSources::built_in().expect("the rules load")));
    Builder::open(Box::new(drawer.clone()), Arc::clone(rules), now)
}

fn builder() -> Builder {
    open(&Drawer::new(usize::MAX))
}

fn aria(owner: PlayerId) -> StatblockEntity {
    let mut sheet = StatblockBuilder::character();
    sheet.abilities(Abilities::all(12)).hp(12, 12);
    sheet
        .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
        .expect("abilities and hp are set")
}

fn get<T: DeserializeOwned>(builder: &mut Builder, path: &str) -> T {
    let answer = builder
        .answer(Method::Get, path, &[])
        .expect("the page answers");
    serde_json::from_slice(&answer).expect("the answer has the type of the route")
}

fn send(builder: &mut Builder, command: &CommandDto) -> Result<CommandOutcomeDto, ErrorCode> {
    let body = serde_json::to_vec(command).expect("the command serializes");
    let answer = builder
        .answer(Method::Post, endpoint::Commands::ROUTE, &body)
        .map_err(|refusal| refusal.body.code)?;
    Ok(serde_json::from_slice(&answer).expect("the answer is an outcome"))
}

/// Adds a character and gives its id.
fn add(builder: &mut Builder) -> EntityId {
    let sheet = aria(builder.player);
    let id = sheet.id;
    let entity = Box::new(AnyEntity::from(sheet));
    send(builder, &CommandDto::CreateEntity { entity }).expect("a player may add a character");
    id
}

fn rename(builder: &mut Builder, entity: EntityId, name: &str) -> Result<(), ErrorCode> {
    let name = name.to_owned();
    let command = CommandDto::RenameEntity {
        entity,
        name,
        expected_rev: None,
    };
    send(builder, &command).map(drop)
}

fn pdf(builder: &mut Builder, id: EntityId) -> Vec<u8> {
    builder
        .answer(Method::Get, &endpoint::entity_pdf_path(id), &[])
        .expect("the page writes the PDF")
}

/// Opens a PDF like the client does, and gives the id of the new character.
fn bring(builder: &mut Builder, pdf: &[u8]) -> EntityId {
    let answer = builder
        .answer(Method::Post, endpoint::IMPORT_SHEET_ROUTE, pdf)
        .expect("the page reads the PDF");
    let imported: Option<ImportedSheetDto> =
        serde_json::from_slice(&answer).expect("the answer is a sheet");
    let imported = imported.expect("the PDF carries a character");
    let (id, ruleset) = (imported.sheet.id, imported.sheet.ruleset.clone());
    send(builder, &add_command(imported, ruleset)).expect("the character is added");
    id
}

fn carried(pdf: &[u8]) -> CharacterFile {
    let pdf = PdfFile::read(pdf).expect("this is a PDF");
    let read = CharacterFile::from_pdf(&pdf).expect("the data is whole");
    let ReadCharacter { file, .. } = read.expect("the PDF carries a character");
    file
}

fn names(builder: &mut Builder) -> Vec<String> {
    get::<Vec<EntityViewDto>>(builder, endpoint::Entities::ROUTE)
        .into_iter()
        .filter_map(|entity| entity.name)
        .collect()
}

#[test]
fn every_read_of_the_client_gets_the_type_of_its_route() {
    let mut builder = builder();
    let id = add(&mut builder);

    let builder = &mut builder;
    get::<HealthDto>(builder, endpoint::Health::ROUTE);
    let campaign: CampaignViewDto = get(builder, endpoint::Campaign::ROUTE);
    get::<EntityViewDto>(builder, &endpoint::EntityDetail::path(id));
    get::<SheetViewDto>(builder, &endpoint::EntitySheet::path(id));
    get::<SheetCheckDto>(builder, &endpoint::EntityCheck::path(id));
    get::<LeftOutDto>(builder, &endpoint::EntityExport::path(id));
    get::<FeedPageDto>(builder, &endpoint::Feed::path(None, 100));
    let spells: Vec<SpellSummaryDto> = get(builder, endpoint::ReferenceSpells::ROUTE);
    let sources: Vec<SourceInfoDto> = get(builder, endpoint::ReferenceSources::ROUTE);
    let search = endpoint::ReferenceSearch::path("fire bolt", Some(ContentKindDto::Spell), 5);
    let hits: Vec<ContentSummaryDto> = get(builder, &search);
    let entry: ContentEntryDto = get(builder, &endpoint::ReferenceEntry::path(&hits[0].id));

    let browse = endpoint::ReferenceBrowse::path("", Some(ContentKindDto::Spell));
    let listed: Vec<CatalogEntryDto> = get(builder, &browse);

    assert_eq!(campaign.roster.len(), 1);
    assert!(spells.len() > 300);
    assert_eq!(listed.len(), spells.len());
    assert_eq!(sources.len(), 1);
    assert_eq!((hits.len(), entry.name.as_str()), (1, "Fire Bolt"));
}

#[test]
fn a_spell_is_planned_and_cast_without_a_server() {
    let mut builder = builder();
    let id = add(&mut builder);
    let fireball = RefId::parse("srd2014:spell/fireball").expect("a literal reference");
    let learn = CommandDto::AddSpell {
        entity: id,
        placement: SpellPlacementDto::New {
            source: RefOrText::Text("Wizard".to_owned()),
            ability: Ability::Intelligence,
        },
        spell: NewSpellDto {
            name: "Fireball".to_owned(),
            reference: Some(fireball),
            level: Some(3),
            prepared: true,
        },
        expected_rev: None,
    };
    send(&mut builder, &learn).expect("the owner may");
    let sheet: EntityViewDto = get(&mut builder, &endpoint::EntityDetail::path(id));
    let json = serde_json::to_value(&sheet).expect("the view serializes");
    let spell = json["body"]["spellcasting"][0]["spells"][0]["id"].clone();
    let spell: SpellEntryId = serde_json::from_value(spell).expect("the sheet has the spell");

    let body = serde_json::to_vec(&CastDto { spell }).expect("the choice serializes");
    let path = endpoint::EntityCastPlan::path(id);
    let answer = builder.answer(Method::Post, &path, &body);
    let plan: CastPlanDto = serde_json::from_slice(&answer.expect("the page answers"))
        .expect("the answer has the type of the route");
    let command = cast_command(id, spell, &plan, usual_payment(&plan), None, false);
    let outcome = send(&mut builder, &command).expect("nothing blocks a cast");

    assert_eq!(plan.level, Some(3));
    let components = plan.components.expect("the reference knows them");
    assert_eq!(
        components_text(&components),
        "V, S, M (A tiny ball of bat guano and sulfur)"
    );
    assert_eq!(outcome.executed.warnings.len(), 1, "there is no focus");
}

#[test]
fn what_only_a_server_has_is_not_found() {
    let mut builder = builder();
    let id = add(&mut builder);

    for (method, path) in [
        (Method::Get, endpoint::RosterList::ROUTE.to_owned()),
        (Method::Post, endpoint::attach_file_path(id, "a.png")),
        (Method::Get, endpoint::reference_file_path("srd2014/a.png")),
        (Method::Get, endpoint::EntityDetail::path(EntityId::new())),
        (Method::Get, "/elsewhere".to_owned()),
    ] {
        let answer = builder.answer(method, &path, &[]);
        let code = answer.expect_err("there is no such thing").body.code;
        assert_eq!(code, ErrorCode::NotFound, "{path}");
    }
}

#[test]
fn characters_are_there_on_the_next_visit() {
    let drawer = Drawer::new(usize::MAX);
    let mut first = open(&drawer);
    let id = add(&mut first);
    let gone = add(&mut first);
    rename(&mut first, id, "Arya").expect("the owner may");
    let entity = gone;
    let delete = CommandDto::DeleteEntity {
        entity,
        expected_rev: None,
    };
    send(&mut first, &delete).expect("the owner may");

    let mut next = open(&drawer);

    assert_eq!(names(&mut next), ["Arya"]);
    assert_eq!(next.player, first.player);
    rename(&mut next, id, "Aria").expect("the character still has its owner");
    assert!(
        drawer
            .keys()
            .iter()
            .all(|key| !key.contains(&gone.to_string()))
    );
}

#[test]
fn a_character_that_cannot_be_read_stays_where_it_is() {
    let mut drawer = Drawer::new(usize::MAX);
    let mut first = open(&drawer);
    let newer = add(&mut first);
    add(&mut first);
    let key = drawer
        .keys()
        .into_iter()
        .find(|key| key.contains(&newer.to_string()))
        .expect("the character is kept");
    let mut document: serde_json::Value =
        serde_json::from_str(&drawer.read(&key).expect("it has a text")).expect("it is JSON");
    document["schema_version"]["major"] = 99.into();
    let text = document.to_string();
    drawer.write(&key, &text).expect("there is room");

    let mut next = open(&drawer);
    add(&mut next);

    assert_eq!(next.unreadable(), 1);
    assert_eq!(names(&mut next).len(), 2);
    assert_eq!(drawer.read(&key), Some(text));
}

#[test]
fn a_change_without_room_is_refused_and_loses_nothing() {
    let mut drawer = Drawer::new(usize::MAX);
    let mut builder = open(&drawer);
    let id = add(&mut builder);
    let before = drawer.texts().clone();
    let used = before
        .keys()
        .into_iter()
        .filter_map(|key| before.read(&key));
    drawer.room = used.map(|text| text.len()).sum::<usize>() + 5;

    let mut builder = open(&drawer);
    let refusal = rename(&mut builder, id, "Aria of the far too long name");
    let copy = builder.duplicate(id);

    assert_eq!(refusal, Err(ErrorCode::StoreUnavailable));
    assert!(copy.is_err());
    assert_eq!(names(&mut builder), ["Aria"]);
    for key in before.keys() {
        assert_eq!(drawer.read(&key), before.read(&key));
    }
    assert_eq!(drawer.keys().len(), before.keys().len());
}

#[test]
fn a_change_makes_a_character_unsaved_and_a_pdf_saves_it() {
    let mut builder = builder();
    let id = add(&mut builder);
    assert!(builder.is_unsaved(id));

    let file = pdf(&mut builder, id);
    assert!(!builder.is_unsaved(id));
    rename(&mut builder, id, "Arya").expect("the owner may");
    assert!(builder.is_unsaved(id));

    let mut elsewhere = self::builder();
    let brought = bring(&mut elsewhere, &file);
    assert_eq!(brought, id);
    assert!(!elsewhere.is_unsaved(id));
    assert!(!elsewhere.is_unsaved(EntityId::new()));
}

#[test]
fn a_pdf_still_carries_the_version_of_its_campaign() {
    let drawer = Drawer::new(usize::MAX);
    let mut builder = open(&drawer);
    let campaign = CampaignId::new();
    let theirs = aria(PlayerId::new());
    let from_table = CharacterFile::from_campaign(theirs.clone(), campaign, now())
        .to_pdf(builder.rules.as_ref())
        .expect("the reference works");

    let id = bring(&mut builder, &from_table);
    let copy = builder.duplicate(id).expect("there is room");
    let mut builder = open(&drawer);
    rename(&mut builder, id, "Arya").expect("the owner may");
    rename(&mut builder, copy, "Arya, if she were a wizard").expect("the owner may");

    let changed = carried(&pdf(&mut builder, id));
    assert_eq!(changed.character().name, "Arya");
    assert_eq!(changed.shared_with(campaign), Some(&theirs));
    let copied = carried(&pdf(&mut builder, copy));
    assert_eq!(copied.character().origin, Some(id));
    assert_eq!(copied.shared_with(campaign), Some(&theirs));
}

#[test]
fn a_pdf_names_the_ones_before_it() {
    let drawer = Drawer::new(usize::MAX);
    let mut builder = open(&drawer);
    let id = add(&mut builder);
    let first = carried(&pdf(&mut builder, id));
    let kept_as = FileId::new();
    let merged =
        first
            .clone()
            .before_merging(first.character().clone(), first.exported_at(), kept_as);

    let later = || UnixTime::from_seconds(now().seconds() + 60);
    let mut builder = Builder::open(Box::new(drawer.clone()), Arc::clone(&builder.rules), later);
    rename(&mut builder, id, "Arya").expect("the owner may");
    let second = carried(&pdf(&mut builder, id));

    assert_eq!(second.character().name, "Arya");
    let known = merged.merged_before(&second, kept_as);
    assert_eq!(known, Some((first.exported_at(), first.character())));
}

#[test]
fn opening_the_same_pdf_twice_makes_a_copy() {
    let mut builder = builder();
    let id = add(&mut builder);
    let file = pdf(&mut builder, id);

    let copy = bring(&mut builder, &file);

    assert_ne!(copy, id);
    let origin = carried(&pdf(&mut builder, copy)).character().origin;
    assert_eq!(origin, Some(id));
}

#[test]
fn a_copy_is_for_trying_things_out() {
    let mut builder = builder();
    let id = add(&mut builder);

    let copy = builder.duplicate(id).expect("there is room");
    rename(&mut builder, copy, "Scrap").expect("the owner may");

    assert_eq!(names(&mut builder), ["Aria", "Scrap"]);
    assert!(builder.is_unsaved(copy));
    assert!(builder.duplicate(EntityId::new()).is_err());
}
