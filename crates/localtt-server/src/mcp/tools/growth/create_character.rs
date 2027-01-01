//! `create_character`: a new character for the seat.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    AnyEntity,
    ContentRef,
    KnownStat,
    OverrideValue,
    RefOrText,
    Role,
    StatKey,
};
use localtt_engine::{
    commands::{Command, NewSpell},
    content::{ContentKind, EquipmentOption, SkillChoice, SpellSummary, Supply, TrainingKind},
    creation::{
        CharacterDraft,
        CreationPlan,
        EquipmentPick,
        NewCharacter,
        Origin,
        Person,
        StartingEquipment,
        TrainingPick,
        Undecided,
    },
    level_up::{Learns, LevelIn, LevelUp},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use super::{
    Growth,
    ability,
    brought,
    listed,
    names_of,
    open,
    picks::{Pool, beyond, name, on_list, options, spells},
    same,
    skills,
    skills_of,
};
use crate::mcp::{Answer, Mistake, Reply, Seat, Table, acting::Done, tools::short::skill_name};

/// The scores that everybody can use, from the highest.
const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];

/// The points that buy scores.
const POINTS: i32 = 27;

/// The choices for the character. Everything can be left out at first.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Character {
    /// What the character is called.
    name: String,
    /// The race or the kind of it, such as "Hill Dwarf".
    race: Option<String>,
    /// The class of the first level.
    class: Option<String>,
    /// The subclass, if the class chooses it at the first level.
    subclass: Option<String>,
    /// The background.
    background: Option<String>,
    /// The feature of a background that the reference does not know.
    background_feature: String,
    /// All six scores before the race adds to them, such as {"strength": 15,
    /// "dexterity": 14, ...}. They cost points, 27 together: 8 costs nothing, each
    /// one up to 13 costs 1 more, and 14 and 15 cost 2 more each. If you leave
    /// them out, 15, 14, 13, 12, 10 and 8 go where the class needs them.
    scores: BTreeMap<String, i32>,
    /// The abilities that get the free points of the race.
    race_abilities: Vec<String>,
    /// A feat, if the race gives one.
    feat: Option<String>,
    /// Skills of class, race and background in one list.
    skills: Vec<String>,
    /// Skills that count twice, if the class gives that at the first level.
    expertise: Vec<String>,
    /// Options of the class and the race, such as "Defense" or "Red".
    options: Vec<String>,
    /// Spells and cantrips of class and race in one list.
    spells: Vec<String>,
    /// Tools to be proficient with.
    tools: Vec<String>,
    /// Languages besides those that the race gives.
    languages: Vec<String>,
    /// One choice for each line of starting equipment that has several.
    equipment: Vec<Equipment>,
    /// The alignment, such as "neutral good".
    alignment: String,
    /// Personality traits.
    personality: String,
    /// Ideals.
    ideals: String,
    /// Bonds.
    bonds: String,
    /// Flaws.
    flaws: String,
    /// Whether to create the character. Leave it out to see the plan.
    confirm: bool,
    /// Whether to create it although something is open.
    leave_open: bool,
}

/// The choice for one line of starting equipment.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct Equipment {
    /// What gives it: "class" or "background".
    from: Giver,
    /// The number of the line, from 1.
    line: usize,
    /// The number of the option, from 1.
    option: usize,
    /// The items for an option such as "any martial weapon", one name for each.
    #[serde(default)]
    items: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum Giver {
    Class,
    Background,
}

impl From<Giver> for Origin {
    #[inline]
    fn from(giver: Giver) -> Self {
        match giver {
            Giver::Class => Self::Class,
            Giver::Background => Self::Background,
        }
    }
}

#[tool_router(router = create_character_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Creates a new character of level 1 that you play. Call it first without
    /// "confirm", with as much as you know: it creates nothing and tells under
    /// "open" what there is to choose. Call it again with all your choices, and
    /// with "confirm" when nothing is open or wrong. Create one only if you have
    /// none or the DM agrees.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn create_character(
        &self,
        seat: Seat,
        Parameters(asked): Parameters<Character>,
    ) -> Reply<Growth> {
        let mut unknown = Vec::new();
        let mut choices = self.origins(&seat, &asked, &mut unknown).await?;
        let plan = self.draft(&seat, &choices).await?.plan;
        if asked.scores.is_empty() {
            for (ability, score) in plan.score_order.iter().zip(STANDARD_ARRAY) {
                *score_of(&mut choices.scores, *ability) = score;
            }
        }
        let known = self.app.spells(seat.role == Role::Dm).await?;
        let wrong = fill(&mut choices, &asked, &plan, &known, &mut unknown)?;

        let draft = self.draft(&seat, &choices).await?;
        let mut growth = growth(&draft, unknown, wrong);
        if let (Some(level), Some(class)) = (&choices.class, &draft.plan.class) {
            // Race and background decide first what the class can still give.
            let had = draft
                .plan
                .fixed_skills
                .iter()
                .chain(&choices.skills)
                .copied();
            growth
                .wrong
                .extend(beyond(class, level, &had.collect(), &known));
        }
        if seat.role != Role::Dm && cost(&choices.scores).is_none_or(|points| points > POINTS) {
            growth.wrong.push(format!(
                "The scores go from 8 to 15 and cost at most {POINTS} points. If you rolled them, \
                 ask the DM to write them on the sheet."
            ));
        }
        if !growth.go(asked.confirm, asked.leave_open)? {
            return Ok(Answer(growth.with_next()));
        }
        let entity = Box::new(AnyEntity::from(draft.sheet));
        growth.told = self
            .act(&seat, Command::CreateEntity { entity })
            .await?
            .done;
        growth.done = true;
        Ok(Answer(growth))
    }
}

impl Table {
    async fn draft(&self, seat: &Seat, choices: &NewCharacter) -> Result<CharacterDraft, Mistake> {
        let dm = seat.role == Role::Dm;
        Ok(self
            .app
            .draft_character(seat.id, dm, choices.clone())
            .await?)
    }

    /// The choices that need nothing from a plan.
    async fn origins(
        &self,
        seat: &Seat,
        asked: &Character,
        unknown: &mut Vec<String>,
    ) -> Result<NewCharacter, Mistake> {
        let race = asked.race.as_deref();
        let background = asked.background.as_deref();
        let class = asked.class.as_deref();
        let class = self.link(seat, ContentKind::Class, class, unknown).await?;
        let subclass = asked.subclass.as_deref();
        let subclass = self
            .link(seat, ContentKind::Subclass, subclass, unknown)
            .await?;
        let feat = asked.feat.as_deref();
        let race_abilities = asked.race_abilities.iter();
        Ok(NewCharacter {
            name: asked.name.trim().to_owned(),
            scores: scores(&asked.scores)?,
            race: self.link(seat, ContentKind::Race, race, unknown).await?,
            race_abilities: race_abilities
                .map(|name| ability(name))
                .collect::<Result<_, _>>()?,
            feat: self.link(seat, ContentKind::Feat, feat, unknown).await?,
            class: class.map(|class| first_level(class, subclass)),
            background: self
                .link(seat, ContentKind::Background, background, unknown)
                .await?,
            background_feature: asked.background_feature.trim().to_owned(),
            person: Person {
                alignment: asked.alignment.clone(),
                personality: asked.personality.clone(),
                ideals: asked.ideals.clone(),
                bonds: asked.bonds.clone(),
                flaws: asked.flaws.clone(),
            },
            ..NewCharacter::default()
        })
    }
}

const fn first_level(class: RefOrText, subclass: Option<RefOrText>) -> LevelUp {
    LevelUp {
        class: LevelIn::Class {
            class,
            hit_die: None,
        },
        hit_die_roll: None,
        subclass,
        abilities: BTreeMap::new(),
        feat: None,
        skills: BTreeSet::new(),
        expertise: BTreeSet::new(),
        options: Vec::new(),
        spells: Vec::new(),
        forget: None,
        release: BTreeSet::new(),
    }
}

/// Puts the other choices where the plan has room for them, and tells what has
/// none.
fn fill(
    choices: &mut NewCharacter,
    asked: &Character,
    plan: &CreationPlan,
    known: &[SpellSummary],
    unknown: &mut Vec<String>,
) -> Result<Vec<String>, Mistake> {
    let mut wrong = Vec::new();
    if usize::from(plan.race.free_abilities) < choices.race_abilities.len() {
        wrong.push(format!(
            "The race has {} free points for abilities.",
            plan.race.free_abilities
        ));
    }
    if choices.feat.is_some() && plan.race.feats.is_empty() {
        wrong.push("The race gives no feat.".to_owned());
    }
    fill_options(choices, asked, plan)?;
    fill_skills(choices, asked, plan, &mut wrong)?;
    fill_spells(choices, asked, plan, known, unknown, &mut wrong);
    for (kind, names) in [
        (TrainingKind::Tool, &asked.tools),
        (TrainingKind::Language, &asked.languages),
    ] {
        let (picks, without) = training(plan, kind, names);
        wrong.extend(without.into_iter().map(|name| {
            format!("Nothing gives a choice of {name:?}, or there is no room left for it.")
        }));
        match kind {
            TrainingKind::Language => choices.languages = picks,
            TrainingKind::Tool | TrainingKind::ToolOrLanguage => choices.tools = picks,
        }
    }
    let picks = asked.equipment.iter().map(|pick| equipment(plan, pick));
    choices.equipment = StartingEquipment::Items(picks.collect::<Result<_, _>>()?);
    Ok(wrong)
}

/// Options belong to a trait of the race or to a feature of the class.
fn fill_options(
    choices: &mut NewCharacter,
    asked: &Character,
    plan: &CreationPlan,
) -> Result<(), Mistake> {
    let traits = plan.race.options.iter().map(|option| Pool {
        feature: &option.name,
        open: option.from.iter().map(String::as_str).collect(),
    });
    let mut pools = plan.class.as_ref().map(Pool::of_level).unwrap_or_default();
    pools.extend(traits);
    let picks = options(&pools, &asked.options)?;
    let (of_race, of_class) = picks.into_iter().partition(|pick| {
        let mut traits = plan.race.options.iter();
        traits.any(|option| option.name == pick.feature)
    });
    choices.race_options = of_race;
    if let Some(level) = &mut choices.class {
        level.options = of_class;
    }
    Ok(())
}

/// The class takes those of its own list first, and the others take what is
/// left.
fn fill_skills(
    choices: &mut NewCharacter,
    asked: &Character,
    plan: &CreationPlan,
    wrong: &mut Vec<String>,
) -> Result<(), Mistake> {
    let class = plan
        .class
        .as_ref()
        .and_then(|class| class.offers.skills.as_ref());
    let other = plan.skills.as_ref();
    let named: Vec<_> = skills(&asked.skills)?;
    let mut of_class = BTreeSet::new();
    let mut of_others = BTreeSet::new();
    for skill in named {
        if of_class.contains(&skill) || of_others.contains(&skill) {
            continue;
        }
        let fits = |offer: &SkillChoice, taken: usize| {
            !plan.fixed_skills.contains(&skill)
                && taken < usize::from(offer.choose)
                && (offer.from.is_empty() || offer.from.contains(&skill))
        };
        if class.is_some_and(|offer| fits(offer, of_class.len())) {
            of_class.insert(skill);
        } else if other.is_some_and(|offer| fits(offer, of_others.len())) {
            of_others.insert(skill);
        } else {
            let mut offers = Vec::new();
            for (offer, giver) in [(class, "the class"), (other, "race and background")] {
                if let Some(offer) = offer {
                    offers.push(format!(
                        "{} from {giver} ({})",
                        offer.choose,
                        skills_of(Some(offer))
                    ));
                }
            }
            wrong.push(if plan.fixed_skills.contains(&skill) {
                format!("The character has {} already.", skill_name(skill))
            } else {
                format!(
                    "There is no room for {}. Skills to choose: {}.",
                    skill_name(skill),
                    listed(offers)
                )
            });
        }
    }
    choices.skills = of_others;
    if let Some(level) = &mut choices.class {
        level.skills = of_class;
        level.expertise = skills(&asked.expertise)?;
    }
    Ok(())
}

/// The class takes the cantrips of its own list first, and the race takes what
/// is left.
fn fill_spells(
    choices: &mut NewCharacter,
    asked: &Character,
    plan: &CreationPlan,
    known: &[SpellSummary],
    unknown: &mut Vec<String>,
    wrong: &mut Vec<String>,
) {
    let offer = plan.class.as_ref().and_then(|class| class.spells.as_ref());
    let learns = offer.map_or(Learns::Known, |offer| offer.learns);
    let free: Vec<_> = plan
        .race
        .cantrips
        .iter()
        .filter(|it| it.name.is_none())
        .collect();
    let mut of_class = Vec::new();
    let mut of_race = Vec::new();
    for spell in spells(&asked.spells, known, learns, unknown) {
        let entry = known
            .iter()
            .find(|entry| Some(&entry.id) == spell.reference.as_ref());
        let cantrip = spell.level == Some(0);
        let on_class_list = offer
            .zip(entry)
            .is_some_and(|(offer, entry)| on_list(entry, offer));
        let taken = of_class
            .iter()
            .filter(|spell: &&NewSpell| spell.level == Some(0))
            .count();
        let class_full = offer.is_none_or(|offer| cantrip && taken >= offer.cantrips.missing());
        let race_fits = cantrip
            && free.get(of_race.len()).is_some_and(|free| {
                let list = free.class.as_ref().zip(entry);
                list.is_none_or(|(class, entry)| {
                    entry.data.classes.iter().any(|other| same(other, class))
                })
            });
        if race_fits && (class_full || !on_class_list) {
            of_race.push(spell);
        } else if offer.is_some() {
            of_class.push(spell);
        } else {
            wrong.push(format!(
                "Neither class nor race has room for {}.",
                spell.name
            ));
        }
    }
    choices.race_cantrips = of_race;
    if let Some(level) = &mut choices.class {
        level.spells = of_class;
    }
}

/// Gives each tool or language to an offer that has room for it, and returns the
/// names that fit nowhere.
fn training(
    plan: &CreationPlan,
    kind: TrainingKind,
    names: &[String],
) -> (Vec<TrainingPick>, Vec<String>) {
    let mut room: Vec<_> = plan
        .training
        .iter()
        .map(|offer| usize::from(offer.choose))
        .collect();
    let mut picks = Vec::new();
    let mut without = Vec::new();
    for named in names {
        let found = plan.training.iter().enumerate().find_map(|(at, offer)| {
            let fits = offer.kind == kind || offer.kind == TrainingKind::ToolOrLanguage;
            let list = match kind {
                TrainingKind::Language => &offer.languages,
                TrainingKind::Tool | TrainingKind::ToolOrLanguage => &offer.tools,
            };
            let known = list.iter().find(|known| same(known, named))?;
            (fits && room[at] > 0).then_some((at, offer.origin, known))
        });
        match found {
            Some((at, origin, name)) => {
                room[at] -= 1;
                picks.push(TrainingPick {
                    origin,
                    name: name.clone(),
                });
            }
            None => without.push(named.clone()),
        }
    }
    (picks, without)
}

fn equipment(plan: &CreationPlan, pick: &Equipment) -> Result<EquipmentPick, Mistake> {
    let origin = Origin::from(pick.from);
    let giver = giver(origin);
    let line = pick.line.checked_sub(1);
    let mut offers = plan.equipment.iter();
    let offer = offers.find(|offer| offer.origin == origin && Some(offer.line) == line);
    let offer = offer.ok_or_else(|| {
        Mistake(format!(
            "The {giver} has no line {} of equipment.",
            pick.line
        ))
    })?;
    let at = pick.option.checked_sub(1);
    let option = at.and_then(|at| offer.options.get(at).map(|option| (at, option)));
    let (at, option) = option.ok_or_else(|| {
        Mistake(format!(
            "Line {} of the {giver} has the options {}.",
            pick.line,
            lines(&offer.options)
        ))
    })?;
    let groups = option.items.iter().filter(|supply| supply.any);
    let groups: Vec<_> = groups
        .flat_map(|supply| (0..supply.count).map(|_| supply.name.as_str()))
        .collect();
    if pick.items.len() > groups.len() {
        return Err(Mistake(format!(
            "Line {} of the {giver} leaves {} items to name with that option.",
            pick.line,
            groups.len()
        )));
    }
    let items = pick.items.iter().zip(groups).map(|(named, group)| {
        let members = plan
            .groups
            .get(group)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let member = members.iter().find(|member| same(&member.name, named));
        let member = member.ok_or_else(|| {
            Mistake(format!(
                "{named:?} is no {group}. There is: {}.",
                names_of(members)
            ))
        })?;
        Ok(Some(RefOrText::Ref(ContentRef {
            id: member.id.clone(),
            name: member.name.clone(),
        })))
    });
    Ok(EquipmentPick {
        origin,
        line: offer.line,
        option: at,
        items: items.collect::<Result<_, Mistake>>()?,
    })
}

fn growth(draft: &CharacterDraft, unknown: Vec<String>, wrong: Vec<String>) -> Growth {
    let plan = &draft.plan;
    let body = &draft.sheet.body;
    let race = body.identity.race.as_ref().map(name);
    let class = plan
        .class
        .as_ref()
        .map(|class| format!("{} 1", class.class));
    let who: Vec<_> = race.map(str::to_owned).into_iter().chain(class).collect();
    let mut brings = Vec::new();
    brings.push(format!("scores: {}", scores_text(&body.abilities)));
    for (stat, name) in [(KnownStat::Ac, "armor class"), (KnownStat::Speed, "speed")] {
        let value = draft.derived.values.get(&StatKey::Known(stat));
        if let Some(OverrideValue::Int(value)) = value.and_then(|value| value.effective.as_ref()) {
            brings.push(format!("{name} {value}"));
        }
    }
    brings.extend(plan.class.iter().flat_map(brought));
    brings.extend(plan.race.traits.iter().cloned());
    if !plan.background.feature.is_empty() {
        brings.push(plan.background.feature.clone());
    }
    let skills: Vec<_> = body
        .proficiencies
        .skills
        .keys()
        .copied()
        .map(skill_name)
        .collect();
    if !skills.is_empty() {
        brings.push(format!("skills: {}", skills.join(", ")));
    }
    let carried: Vec<_> = body
        .inventory
        .iter()
        .map(|entry| match entry.qty {
            1 => entry.known_name().to_owned(),
            qty => format!("{qty} x {}", entry.known_name()),
        })
        .collect();
    if !carried.is_empty() {
        brings.push(format!("carries: {}", carried.join(", ")));
    }
    let missing = plan.missing.iter().map(|missing| undecided(plan, missing));
    let open = unknown
        .into_iter()
        .chain(missing)
        .chain(plan.class.iter().flat_map(open));
    // Two lines can ask for the same.
    let mut asked = Vec::new();
    for text in open {
        if !asked.contains(&text) {
            asked.push(text);
        }
    }
    Growth {
        done: false,
        becomes: if who.is_empty() {
            "nobody yet".to_owned()
        } else {
            who.join(" ")
        },
        brings,
        open: asked,
        wrong,
        next: None,
        told: Done::default(),
    }
}

/// What is still to choose, with the argument that takes it.
fn undecided(plan: &CreationPlan, missing: &Undecided) -> String {
    match missing {
        Undecided::Name => "name.".to_owned(),
        Undecided::Race => {
            format!(
                "race: {}.",
                listed(plan.races.iter().map(|race| race.entry.name.as_str()))
            )
        }
        Undecided::Subrace(race) => {
            let kinds = plan.races.iter();
            let kinds = kinds.filter(|kind| kind.of.as_ref().is_some_and(|of| same(of, race)));
            let kinds = listed(kinds.map(|kind| kind.entry.name.as_str()));
            format!("race (which kind of {race}): {kinds}.")
        }
        Undecided::Abilities(count) => {
            format!("race_abilities: {count} more abilities that get a point from the race.")
        }
        Undecided::TraitOption(name) => {
            let option = plan.race.options.iter().find(|option| option.name == *name);
            let names = option.iter().flat_map(|option| &option.from);
            format!("options ({name}): one of {}.", listed(names))
        }
        Undecided::RaceCantrips(count) => {
            let lists = plan
                .race
                .cantrips
                .iter()
                .filter(|cantrip| cantrip.name.is_none());
            let lists = listed(lists.filter_map(|cantrip| cantrip.class.as_deref()));
            format!("spells: {count} more cantrips from the race, from the {lists} list.")
        }
        Undecided::Feat => format!("feat: {}.", names_of(&plan.race.feats)),
        Undecided::Class => format!("class: {}.", names_of(&plan.classes)),
        Undecided::Background => format!("background: {}.", names_of(&plan.backgrounds)),
        Undecided::BackgroundFeature => {
            "background_feature: the reference does not know the background.".to_owned()
        }
        Undecided::Skills(count) => format!(
            "skills: {count} more from race and background, of {}.",
            skills_of(plan.skills.as_ref())
        ),
        Undecided::Training {
            origin,
            kind,
            count,
        } => {
            let (argument, tools, languages) = match kind {
                TrainingKind::Tool => ("tools", true, false),
                TrainingKind::Language => ("languages", false, true),
                TrainingKind::ToolOrLanguage => ("tools or languages", true, true),
            };
            let offers = plan.training.iter();
            let offers = offers.filter(|offer| offer.origin == *origin && offer.kind == *kind);
            let names = offers.flat_map(|offer| {
                let tools = offer.tools.iter().filter(move |_| tools);
                tools.chain(offer.languages.iter().filter(move |_| languages))
            });
            let names = listed(names);
            format!(
                "{argument}: {count} more from the {}, of {names}.",
                giver(*origin)
            )
        }
        Undecided::Equipment { origin, line } => {
            let mut offers = plan.equipment.iter();
            let offer = offers.find(|offer| offer.origin == *origin && offer.line == *line);
            let options = offer.map_or_else(String::new, |offer| lines(&offer.options));
            format!(
                "equipment (from the {}, line {}): {options}.",
                giver(*origin),
                line + 1
            )
        }
        Undecided::Item { group, count } => {
            let members = plan
                .groups
                .get(group)
                .map(Vec::as_slice)
                .unwrap_or_default();
            format!(
                "equipment (\"items\" of {}): {count} more of any {group}: {}.",
                lines_with(plan, group).join(" or "),
                names_of(members)
            )
        }
    }
}

/// The lines of equipment whose option leaves an item of `group` open.
fn lines_with(plan: &CreationPlan, group: &str) -> Vec<String> {
    let lines = plan.equipment.iter().filter_map(|offer| {
        let at = offer.chosen?;
        let option = offer.options.get(at)?;
        let asks = option
            .items
            .iter()
            .any(|supply| supply.any && supply.name == group);
        let from = giver(offer.origin);
        asks.then(|| format!("line {} from the {from}, option {}", offer.line + 1, at + 1))
    });
    lines.collect()
}

const fn giver(origin: Origin) -> &'static str {
    match origin {
        Origin::Race => "race",
        Origin::Class => "class",
        Origin::Background => "background",
    }
}

/// Options of equipment with their numbers.
fn lines(options: &[EquipmentOption]) -> String {
    let texts = options.iter().zip(1..).map(|(option, number)| {
        let items: Vec<_> = option.items.iter().map(supply).collect();
        let condition = if option.if_proficient {
            " (if proficient)"
        } else {
            ""
        };
        format!("{number}) {}{condition}", items.join(" and "))
    });
    texts.collect::<Vec<_>>().join("; ")
}

fn supply(supply: &Supply) -> String {
    let any = if supply.any { "any " } else { "" };
    match supply.count {
        1 => format!("{any}{}", supply.name),
        count => format!("{count} x {any}{}", supply.name),
    }
}

/// Reads the six scores; without any they are all 10 for now.
fn scores(named: &BTreeMap<String, i32>) -> Result<Abilities, Mistake> {
    let mut scores = Abilities::all(10);
    let mut seen = BTreeSet::new();
    for (name, score) in named {
        let ability = ability(name)?;
        seen.insert(ability);
        *score_of(&mut scores, ability) = *score;
    }
    if !seen.is_empty() && seen.len() < 6 {
        return Err(Mistake("Name all six scores, or none of them.".to_owned()));
    }
    Ok(scores)
}

const fn score_of(scores: &mut Abilities, ability: Ability) -> &mut i32 {
    match ability {
        Ability::Strength => &mut scores.strength,
        Ability::Dexterity => &mut scores.dexterity,
        Ability::Constitution => &mut scores.constitution,
        Ability::Intelligence => &mut scores.intelligence,
        Ability::Wisdom => &mut scores.wisdom,
        Ability::Charisma => &mut scores.charisma,
    }
}

const fn all_scores(scores: &Abilities) -> [i32; 6] {
    [
        scores.strength,
        scores.dexterity,
        scores.constitution,
        scores.intelligence,
        scores.wisdom,
        scores.charisma,
    ]
}

/// What the scores cost in points; `None` when points cannot buy them.
fn cost(scores: &Abilities) -> Option<i32> {
    let costs = all_scores(scores).map(|score| {
        let bought = (8..=15).contains(&score);
        bought.then(|| score - 8 + (score - 13).max(0))
    });
    costs.into_iter().sum()
}

fn scores_text(scores: &Abilities) -> String {
    let names = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let pairs = names.into_iter().zip(all_scores(scores));
    let pairs: Vec<_> = pairs
        .map(|(name, score)| format!("{name} {score}"))
        .collect();
    pairs.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_cost_points() {
        let mut array = Abilities::all(8);
        for (ability, score) in [
            (Ability::Strength, 15),
            (Ability::Dexterity, 14),
            (Ability::Constitution, 13),
            (Ability::Intelligence, 12),
            (Ability::Wisdom, 10),
        ] {
            *score_of(&mut array, ability) = score;
        }
        assert_eq!(cost(&array), Some(POINTS));
        assert_eq!(cost(&Abilities::all(8)), Some(0));
        assert_eq!(cost(&Abilities::all(15)), Some(54));
        assert_eq!(cost(&Abilities::all(16)), None);
        assert_eq!(cost(&Abilities::all(7)), None);
    }

    #[test]
    fn all_six_scores_or_none_are_named() {
        let named = |names: &[&str]| {
            let named = names.iter().map(|name| ((*name).to_owned(), 12));
            scores(&named.collect())
        };
        assert_eq!(named(&[]).ok(), Some(Abilities::all(10)));
        let six = ["str", "Dexterity", "con", "int", "wis", "cha"];
        assert_eq!(named(&six).ok(), Some(Abilities::all(12)));
        assert!(named(&["str", "dex"]).is_err());
        assert!(named(&["luck"]).is_err());
    }
}
