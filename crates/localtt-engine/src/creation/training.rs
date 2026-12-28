//! The tools and languages of a new character.

use localtt_core::types::Proficiencies;

use super::{NewCharacter, Origin, TrainingPick, Undecided};
use crate::{
    content::{ItemSummary, Training, TrainingKind},
    level_up::{gain, mentions},
};

/// How many tools or languages a background of the player's own gives.
pub(super) const CUSTOM_TRAINING: u8 = 2;

/// The languages of the rulebook that people learn; secret ones come with a
/// class.
const LANGUAGES: [&str; 16] = [
    "Common",
    "Dwarvish",
    "Elvish",
    "Giant",
    "Gnomish",
    "Goblin",
    "Halfling",
    "Orc",
    "Abyssal",
    "Celestial",
    "Deep Speech",
    "Draconic",
    "Infernal",
    "Primordial",
    "Sylvan",
    "Undercommon",
];

/// The groups of items that are tools.
const TOOL_GROUPS: [&str; 3] = ["artisan's tools", "gaming set", "musical instrument"];

/// The tools that belong to no group.
const OTHER_TOOLS: [&str; 8] = [
    "disguise kit",
    "forgery kit",
    "herbalism kit",
    "navigator's tools",
    "poisoner's kit",
    "thieves' tools",
    "vehicles (land)",
    "vehicles (water)",
];

/// Tools or languages to choose. The lists are suggestions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainingOffer {
    /// What gives them.
    pub origin: Origin,
    /// What there is to choose.
    pub kind: TrainingKind,
    /// How many; 0 when nobody knows.
    pub choose: u8,
    /// The tools to choose from.
    pub tools: Vec<String>,
    /// The languages to choose from.
    pub languages: Vec<String>,
}

/// The choices that come with `gifts`, without what the gifts bring already.
///
/// A tool that two of them give may be another one. `own` are sources that
/// nothing describes, with how many tools or languages they give.
pub(super) fn offers(
    gifts: &[(Origin, &Training)],
    own: &[(Origin, u8)],
    items: &[ItemSummary],
) -> Vec<TrainingOffer> {
    let mut tools = String::new();
    let mut languages = String::new();
    let mut twice = Vec::new();
    for (origin, training) in gifts {
        let new = gain(&mut tools, &training.tools).len();
        if new < training.tools.len() {
            twice.push((*origin, training.tools.len() - new));
        }
        gain(&mut languages, &training.languages);
    }
    let names = Names {
        tools: &tools,
        languages: &languages,
        items,
    };
    let mut offers: Vec<TrainingOffer> = gifts
        .iter()
        .flat_map(|(origin, training)| training.choices.iter().map(|choice| (*origin, choice)))
        .map(|(origin, choice)| names.offer(origin, choice.kind, choice.choose, &choice.from))
        .collect();
    offers.extend(twice.into_iter().map(|(origin, count)| {
        let count = u8::try_from(count).unwrap_or(u8::MAX);
        names.offer(origin, TrainingKind::Tool, count, &[])
    }));
    offers
        .extend(own.iter().map(|(origin, count)| {
            names.offer(*origin, TrainingKind::ToolOrLanguage, *count, &[])
        }));
    offers
}

/// What can be chosen, next to what is there.
struct Names<'a> {
    tools: &'a str,
    languages: &'a str,
    items: &'a [ItemSummary],
}

impl Names<'_> {
    fn offer(
        &self,
        origin: Origin,
        kind: TrainingKind,
        choose: u8,
        from: &[String],
    ) -> TrainingOffer {
        let (tools, languages) = if from.is_empty() {
            (self.any_tool(), LANGUAGES.map(str::to_owned).to_vec())
        } else {
            let language = |name: &String| LANGUAGES.contains(&name.as_str());
            let (languages, tools): (Vec<_>, Vec<_>) = from.iter().cloned().partition(language);
            match kind {
                TrainingKind::Language => (Vec::new(), from.to_vec()),
                TrainingKind::Tool => (self.unpack(from), Vec::new()),
                TrainingKind::ToolOrLanguage => (self.unpack(&tools), languages),
            }
        };
        let open = |names: Vec<String>, written: &str| -> Vec<String> {
            names
                .into_iter()
                .filter(|name| !mentions(written, name))
                .collect()
        };
        let (tools, languages) = match kind {
            TrainingKind::Tool => (tools, Vec::new()),
            TrainingKind::Language => (Vec::new(), languages),
            TrainingKind::ToolOrLanguage => (tools, languages),
        };
        TrainingOffer {
            origin,
            kind,
            choose,
            tools: open(tools, self.tools),
            languages: open(languages, self.languages),
        }
    }

    fn any_tool(&self) -> Vec<String> {
        let mut tools = self.unpack(&TOOL_GROUPS.map(str::to_owned));
        tools.extend(OTHER_TOOLS.map(str::to_owned));
        tools
    }

    /// Puts the items of a group in the place of its name.
    fn unpack(&self, names: &[String]) -> Vec<String> {
        let mut tools = Vec::new();
        for name in names {
            let before = tools.len();
            let items = self.items.iter().filter(|item| item.is_any(name));
            tools.extend(items.map(|item| item.name.to_lowercase()));
            if tools.len() == before {
                tools.push(name.clone());
            }
        }
        tools
    }
}

/// Takes out of each offer what was picked somewhere else.
pub(super) fn hide_picked(choices: &NewCharacter, offers: &mut [TrainingOffer]) {
    for offer in offers {
        let origin = offer.origin;
        let elsewhere = |picks: &[TrainingPick], name: &str| {
            picks
                .iter()
                .any(|pick| pick.origin != origin && pick.name.trim().eq_ignore_ascii_case(name))
        };
        offer.tools.retain(|name| !elsewhere(&choices.tools, name));
        offer
            .languages
            .retain(|name| !elsewhere(&choices.languages, name));
    }
}

/// Writes the chosen tools and languages, and says how many are still open.
pub(super) fn choose(
    choices: &NewCharacter,
    offers: &[TrainingOffer],
    boxes: &mut Proficiencies,
) -> Vec<Undecided> {
    let mut missing = Vec::new();
    for origin in [Origin::Race, Origin::Class, Origin::Background] {
        let own = || offers.iter().filter(|offer| offer.origin == origin);
        let offered = |not: TrainingKind| own().any(|offer| offer.kind != not);
        let names = |picks: &[TrainingPick]| -> Vec<String> {
            let picks = picks.iter().filter(|pick| pick.origin == origin);
            let names = picks.map(|pick| pick.name.trim().to_owned());
            names.filter(|name| !name.is_empty()).collect()
        };
        let mut tools = 0;
        if offered(TrainingKind::Language) {
            tools = gain(&mut boxes.tools, &names(&choices.tools)).len();
        }
        let mut languages = 0;
        if offered(TrainingKind::Tool) {
            languages = gain(&mut boxes.languages, &names(&choices.languages)).len();
        }
        // Those that take both come last, so that they get what is left.
        for either in [false, true] {
            let of_kind =
                |offer: &&TrainingOffer| (offer.kind == TrainingKind::ToolOrLanguage) == either;
            for offer in own().filter(of_kind) {
                let mut open = usize::from(offer.choose);
                if offer.kind != TrainingKind::Language {
                    let used = open.min(tools);
                    (open, tools) = (open - used, tools - used);
                }
                if offer.kind != TrainingKind::Tool {
                    let used = open.min(languages);
                    (open, languages) = (open - used, languages - used);
                }
                if open > 0 {
                    missing.push(Undecided::Training {
                        origin,
                        kind: offer.kind,
                        count: open,
                    });
                }
            }
        }
    }
    missing
}
