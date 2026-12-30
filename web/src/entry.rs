//! Writing an entry for a pack: what is typed, and what the server is asked.

use localtt_core::types::RefId;
use localtt_protocol::{ContentKindDto, DraftRequestDto, KeepEntryDto, PacksDto};

/// What an entry can be: the value of the choice, its name and the kind.
pub const KINDS: [(&str, &str, ContentKindDto); 8] = [
    ("spell", "Spell", ContentKindDto::Spell),
    ("monster", "Creature", ContentKindDto::Monster),
    ("item", "Item", ContentKindDto::Item),
    ("race", "Race", ContentKindDto::Race),
    ("background", "Background", ContentKindDto::Background),
    ("feat", "Feat", ContentKindDto::Feat),
    ("class", "Class", ContentKindDto::Class),
    ("subclass", "Subclass", ContentKindDto::Subclass),
];

/// The pack that is made for whoever has none.
const FIRST_PACK: &str = "pack.home";

/// An entry while it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDraft {
    /// What it describes.
    pub kind: ContentKindDto,
    /// The text it is made from.
    pub pasted: String,
    /// The whole file.
    pub file: String,
    /// The pack it goes in; empty until one is picked.
    pub pack: String,
    /// The entry that is changed, instead of a new one.
    pub instead: Option<RefId>,
    /// What the file was made from.
    source: Option<DraftRequestDto>,
}

impl Default for EntryDraft {
    fn default() -> Self {
        Self {
            kind: KINDS[0].2,
            pasted: String::new(),
            file: String::new(),
            pack: String::new(),
            instead: None,
            source: None,
        }
    }
}

impl EntryDraft {
    /// The file of an entry that is there, to be changed.
    #[must_use]
    pub fn of_file(id: RefId, kind: ContentKindDto, file: String) -> Self {
        Self {
            kind,
            file,
            pack: id.namespace().to_owned(),
            instead: Some(id),
            ..Self::default()
        }
    }

    /// What to ask for the file. `None` when it was made from this text already,
    /// so that what was corrected since then stays.
    #[must_use]
    pub fn to_draft(&self) -> Option<DraftRequestDto> {
        let request = DraftRequestDto {
            kind: self.kind,
            text: self.pasted.clone(),
        };
        (self.source.as_ref() != Some(&request)).then_some(request)
    }

    /// Takes the file that was made from `request`.
    pub fn filled(&mut self, request: DraftRequestDto, file: String) {
        self.kind = request.kind;
        self.source = Some(request);
        self.file = file;
    }

    /// The entry to keep. Without a choice it goes in the first pack of `offered`.
    #[must_use]
    pub fn request(&self, offered: &[(String, String)]) -> KeepEntryDto {
        let first = || offered.first().map(|(name, _)| name.clone());
        let pack = if self.pack.is_empty() {
            first().unwrap_or_default()
        } else {
            self.pack.clone()
        };
        KeepEntryDto {
            pack,
            kind: self.kind,
            text: self.file.clone(),
            instead: self.instead.clone(),
        }
    }
}

/// The packs that take entries, as name and label. One that is not there yet is
/// offered as long as its name is free.
#[must_use]
pub fn offered(packs: &PacksDto) -> Vec<(String, String)> {
    let by_hand = packs.packs.iter().filter(|pack| pack.by_hand && pack.used);
    let mut offered: Vec<_> = by_hand
        .map(|pack| {
            let label = if pack.title.is_empty() {
                pack.name.clone()
            } else {
                format!("{} ({})", pack.title, pack.name)
            };
            (pack.name.clone(), label)
        })
        .collect();
    if packs.packs.iter().all(|pack| pack.name != FIRST_PACK) {
        offered.push((
            FIRST_PACK.to_owned(),
            format!("House rules ({FIRST_PACK}, new)"),
        ));
    }
    offered
}

/// Whether an entry may be of a pack that is written by hand. Only the server
/// knows for sure.
#[must_use]
pub fn is_own(id: &RefId) -> bool {
    id.namespace().starts_with("pack.")
}

#[cfg(test)]
mod tests {
    use localtt_protocol::PackDto;

    use super::*;

    fn pack(name: &str, used: bool, by_hand: bool) -> PackDto {
        PackDto {
            name: name.to_owned(),
            used,
            by_hand,
            ..PackDto::default()
        }
    }

    fn names(packs: Vec<PackDto>) -> Vec<String> {
        let packs = PacksDto {
            packs,
            ..PacksDto::default()
        };
        offered(&packs).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn a_first_pack_is_offered_while_its_name_is_free() {
        assert_eq!(names(vec![pack("srd2014", true, false)]), ["pack.home"]);
        assert_eq!(
            names(vec![pack("pack.mine", true, true)]),
            ["pack.mine", "pack.home"]
        );
        assert_eq!(names(vec![pack("pack.home", true, true)]), ["pack.home"]);
        assert!(names(vec![pack("pack.home", false, true)]).is_empty());
    }

    #[test]
    fn a_pack_shows_its_title() {
        let titled = PackDto {
            title: "Mine".to_owned(),
            ..pack("pack.home", true, true)
        };
        let packs = PacksDto {
            packs: vec![titled],
            ..PacksDto::default()
        };

        assert_eq!(offered(&packs)[0].1, "Mine (pack.home)");
    }

    #[test]
    fn a_file_is_made_once_from_the_same_text() {
        let mut draft = EntryDraft {
            pasted: "Zap".to_owned(),
            ..EntryDraft::default()
        };
        let request = draft.to_draft().expect("nothing is made yet");

        draft.filled(request, "+++".to_owned());
        assert_eq!(draft.to_draft(), None);

        draft.kind = ContentKindDto::Item;
        let request = draft.to_draft().expect("it is another kind");
        assert_eq!(
            (request.kind, &*request.text),
            (ContentKindDto::Item, "Zap")
        );
    }

    #[test]
    fn an_entry_goes_in_the_pack_that_was_picked_or_the_first() {
        let offered = [("pack.mine".to_owned(), String::new())];
        let mut draft = EntryDraft::default();
        assert_eq!(draft.request(&offered).pack, "pack.mine");
        assert_eq!(draft.request(&[]).pack, "");

        draft.pack = "pack.home".to_owned();
        assert_eq!(draft.request(&offered).pack, "pack.home");
    }

    #[test]
    fn a_change_names_the_entry_it_replaces() {
        let id = RefId::parse("pack.home:item/hat").expect("a literal reference");
        let draft = EntryDraft::of_file(id.clone(), ContentKindDto::Item, "+++".to_owned());

        let request = draft.request(&[]);

        assert!(is_own(&id));
        assert_eq!((&*request.pack, &*request.text), ("pack.home", "+++"));
        assert_eq!(request.instead, Some(id));
        let rules = RefId::parse("srd2014:item/hat").expect("a literal reference");
        assert!(!is_own(&rules));
    }
}
