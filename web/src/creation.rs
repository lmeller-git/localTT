//! The choices for a new character as they are being made, and the plan in words.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    Coins,
    ContentRef,
    KnownStat,
    OverrideValue,
    RefOrText,
    Skill,
    StatKey,
};
use localtt_protocol::{
    CharacterDraftDto,
    CreationPlanDto,
    EquipmentOfferDto,
    EquipmentOptionDto,
    EquipmentPickDto,
    KnownRaceDto,
    LevelUpPlanDto,
    NewCharacterDto,
    NewSpellDto,
    OptionPickDto,
    OriginDto,
    PersonDto,
    RaceOfferDto,
    StartingEquipmentDto,
    SupplyDto,
    TrainingKindDto,
    TrainingOfferDto,
    TrainingPickDto,
    UndecidedDto,
};

use crate::{
    check::ability_name,
    editing::{ABILITIES, score},
    format::{class_line, item_name, ref_text, signed, value_text},
    level_up::{LevelUpDraft, Pick, missing_text},
};

/// The scores that everybody can use without rolling.
const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];

/// The points that buy scores.
const POINTS: i32 = 27;

/// The lowest and the highest score that points can buy.
const BOUGHT: (i32, i32) = (8, 15);

/// The lowest and the highest score that can be typed.
const TYPED: (i32, i32) = (1, 30);

/// How many scores a character has.
pub const SCORES: usize = 6;

/// One page of the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    /// The race and what it leaves to choose.
    #[default]
    Race,
    /// The class and its first level.
    Class,
    /// The ability scores.
    Scores,
    /// The background, and the skills it and the race leave to choose.
    Background,
    /// Starting equipment.
    Equipment,
    /// Alignment and personality.
    Person,
}

impl Page {
    /// Every page, in the order of the rulebook.
    pub const ALL: [Self; 6] = [
        Self::Race,
        Self::Class,
        Self::Scores,
        Self::Background,
        Self::Equipment,
        Self::Person,
    ];

    /// The heading.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Race => "Race",
            Self::Class => "Class",
            Self::Scores => "Scores",
            Self::Background => "Background",
            Self::Equipment => "Equipment",
            Self::Person => "Person",
        }
    }

    /// The page after this one.
    #[must_use]
    pub fn next(self) -> Option<Self> {
        let at = Self::ALL.iter().position(|page| *page == self)?;
        Self::ALL.get(at + 1).copied()
    }

    const fn of_origin(origin: OriginDto) -> Self {
        match origin {
            OriginDto::Race => Self::Race,
            OriginDto::Class => Self::Class,
            OriginDto::Background => Self::Background,
        }
    }
}

/// How the scores are decided.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScoreWay {
    /// Six fixed numbers.
    #[default]
    Array,
    /// Points that buy them.
    Points,
    /// Four dice each, without the lowest.
    Rolled,
    /// Typed in.
    Typed,
}

/// The six scores, without what the race adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreDraft {
    way: ScoreWay,
    scores: Abilities,
    rolls: Vec<i32>,
    /// Whether the player put a number somewhere; from then on none moves by
    /// itself.
    placed: bool,
}

impl Default for ScoreDraft {
    fn default() -> Self {
        let mut draft = Self {
            way: ScoreWay::Array,
            scores: Abilities::all(BOUGHT.0),
            rolls: Vec::new(),
            placed: false,
        };
        draft.suggest(&ABILITIES.map(|(ability, _)| ability));
        draft
    }
}

impl ScoreDraft {
    /// How they are decided.
    #[must_use]
    pub const fn way(&self) -> ScoreWay {
        self.way
    }

    /// The scores.
    #[must_use]
    pub const fn scores(&self) -> Abilities {
        self.scores
    }

    /// One score.
    #[must_use]
    pub fn of(&self, ability: Ability) -> i32 {
        score(&self.scores, ability)
    }

    /// Whether there are numbers to put somewhere.
    #[must_use]
    pub fn has_numbers(&self) -> bool {
        !self.numbers().is_empty()
    }

    /// The numbers to hand out, from the highest.
    fn numbers(&self) -> Vec<i32> {
        let mut numbers = match self.way {
            ScoreWay::Array => STANDARD_ARRAY.to_vec(),
            ScoreWay::Rolled => self.rolls.clone(),
            ScoreWay::Points | ScoreWay::Typed => Vec::new(),
        };
        numbers.sort_unstable_by(|left, right| right.cmp(left));
        numbers
    }

    /// The numbers one score can take, each once and from the highest.
    #[must_use]
    pub fn values(&self) -> Vec<i32> {
        let mut numbers = self.numbers();
        numbers.dedup();
        numbers
    }

    /// Decides the scores in another way. They stay as they are where the new
    /// way allows them.
    pub fn decide(&mut self, way: ScoreWay, order: &[Ability]) {
        self.way = way;
        match way {
            ScoreWay::Array | ScoreWay::Rolled => self.suggest(order),
            ScoreWay::Points if self.bought().is_none() => {
                self.scores = Abilities::all(BOUGHT.0);
            }
            ScoreWay::Points | ScoreWay::Typed => {}
        }
    }

    /// Puts the numbers where the class needs them most.
    pub fn suggest(&mut self, order: &[Ability]) {
        self.placed = false;
        self.follow(order);
    }

    /// Does the same as long as the player has not moved any.
    pub fn follow(&mut self, order: &[Ability]) {
        if self.placed {
            return;
        }
        for (ability, number) in order.iter().zip(self.numbers()) {
            *slot(&mut self.scores, *ability) = number;
        }
    }

    /// Takes six rolls.
    pub fn roll(&mut self, rolls: Vec<i32>, order: &[Ability]) {
        self.rolls = rolls;
        self.suggest(order);
    }

    /// Gives `ability` one of the numbers. The score that had it gets the other
    /// one, so that each is still used once.
    pub fn place(&mut self, ability: Ability, number: i32) {
        let before = self.of(ability);
        let mut others = ABILITIES.iter().map(|(other, _)| *other);
        let other = others.find(|other| *other != ability && self.of(*other) == number);
        if before == number {
            return;
        }
        if let Some(other) = other {
            *slot(&mut self.scores, other) = before;
            *slot(&mut self.scores, ability) = number;
            self.placed = true;
        }
    }

    /// Takes a number as it is typed; anything that is no score changes nothing.
    pub fn write(&mut self, ability: Ability, raw: &str) {
        let number = raw.trim().parse().ok();
        if let Some(number) = number.filter(|number| (TYPED.0..=TYPED.1).contains(number)) {
            *slot(&mut self.scores, ability) = number;
        }
    }

    /// The points that are left; `None` when points cannot buy these scores.
    #[must_use]
    pub fn points_left(&self) -> Option<i32> {
        self.bought().map(|spent| POINTS - spent)
    }

    fn bought(&self) -> Option<i32> {
        let costs = ABILITIES.iter().map(|(ability, _)| cost(self.of(*ability)));
        let spent: i32 = costs.sum::<Option<i32>>()?;
        (spent <= POINTS).then_some(spent)
    }

    /// Whether points can move a score one up, or one down.
    #[must_use]
    pub fn can_buy(&self, ability: Ability, up: bool) -> bool {
        let mut next = self.clone();
        *slot(&mut next.scores, ability) += if up { 1 } else { -1 };
        next.bought().is_some()
    }

    /// Moves a score one up or down, where the points allow it.
    pub fn buy(&mut self, ability: Ability, up: bool) {
        if self.can_buy(ability, up) {
            *slot(&mut self.scores, ability) += if up { 1 } else { -1 };
        }
    }
}

/// What a score costs; the last two cost double.
fn cost(score: i32) -> Option<i32> {
    let (lowest, highest) = BOUGHT;
    (lowest..=highest)
        .contains(&score)
        .then(|| score - lowest + (score - 13).max(0))
}

const fn slot(scores: &mut Abilities, ability: Ability) -> &mut i32 {
    match ability {
        Ability::Strength => &mut scores.strength,
        Ability::Dexterity => &mut scores.dexterity,
        Ability::Constitution => &mut scores.constitution,
        Ability::Intelligence => &mut scores.intelligence,
        Ability::Wisdom => &mut scores.wisdom,
        Ability::Charisma => &mut scores.charisma,
    }
}

/// Which list a tool or a language goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trained {
    /// Tools.
    Tools,
    /// Languages.
    Languages,
}

impl Trained {
    /// The lists that an offer is about.
    #[must_use]
    pub const fn of(kind: TrainingKindDto) -> &'static [Self] {
        match kind {
            TrainingKindDto::Tool => &[Self::Tools],
            TrainingKindDto::Language => &[Self::Languages],
            TrainingKindDto::ToolOrLanguage => &[Self::Tools, Self::Languages],
        }
    }

    /// The names an offer suggests.
    #[must_use]
    pub fn offered(self, offer: &TrainingOfferDto) -> &[String] {
        match self {
            Self::Tools => &offer.tools,
            Self::Languages => &offer.languages,
        }
    }
}

/// Everything but the first level, which is a [`LevelUpDraft`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreationDraft {
    /// The name.
    pub name: String,
    /// The scores.
    pub scores: ScoreDraft,
    /// The race.
    pub race: Pick,
    /// Which kind of it.
    pub subrace: Pick,
    /// Scores that get a point from the race.
    pub race_abilities: BTreeSet<Ability>,
    /// Options of racial traits.
    pub race_options: Vec<OptionPickDto>,
    /// Cantrips from the race.
    pub race_cantrips: Vec<NewSpellDto>,
    /// The feat from the race.
    pub feat: Pick,
    /// The background.
    pub background: Pick,
    /// The feature of a background without data.
    pub background_feature: String,
    /// Skills that race and background leave to choose.
    pub skills: BTreeSet<Skill>,
    /// Tools.
    pub tools: Vec<TrainingPickDto>,
    /// Languages.
    pub languages: Vec<TrainingPickDto>,
    /// The options of the equipment lines.
    pub equipment: Vec<EquipmentPickDto>,
    /// Whether the character buys its equipment.
    pub buys: bool,
    /// The gold pieces it has for that, as entered.
    pub gold: String,
    /// The boxes about the person.
    pub person: PersonDto,
}

impl CreationDraft {
    /// Everything chosen, with the first level in `class`.
    #[must_use]
    pub fn choices(&self, class: &LevelUpDraft) -> NewCharacterDto {
        NewCharacterDto {
            person: self.person.clone(),
            ..self.asked(class)
        }
    }

    /// The choices without the texts that no rule depends on, so that typing
    /// them asks for nothing.
    #[must_use]
    pub fn asked(&self, class: &LevelUpDraft) -> NewCharacterDto {
        let equipment = if self.buys {
            let gp = self.gold.trim().parse().unwrap_or(0).max(0);
            StartingEquipmentDto::Coins {
                coins: Coins {
                    gp,
                    ..Coins::default()
                },
            }
        } else {
            StartingEquipmentDto::Items {
                picks: self.equipment.clone(),
            }
        };
        NewCharacterDto {
            name: self.name.trim().to_owned(),
            scores: self.scores.scores(),
            race: self.subrace.choice().or_else(|| self.race.choice()),
            race_abilities: self.race_abilities.clone(),
            race_options: self.race_options.clone(),
            race_cantrips: self.race_cantrips.clone(),
            feat: self.feat.choice(),
            class: class.choices(),
            background: self.background.choice(),
            background_feature: self.background_feature.trim().to_owned(),
            skills: self.skills.clone(),
            tools: self.tools.clone(),
            languages: self.languages.clone(),
            equipment,
            person: PersonDto::default(),
        }
    }

    /// Takes a race. One that is a kind of another goes below that one.
    pub fn take_race(&mut self, link: Option<ContentRef>, races: &[KnownRaceDto]) {
        self.forget_race();
        self.race = Pick::default();
        self.subrace = Pick::default();
        let Some(link) = link else {
            return;
        };
        let known = races.iter().find(|race| race.entry.id == link.id);
        let parent = known.and_then(|race| parent_of(race, races));
        match parent {
            Some(parent) => {
                self.race.take(link_to(parent));
                self.subrace.take(link);
            }
            None => self.race.take(link),
        }
    }

    /// Takes the name of a race as it is typed.
    pub fn write_race(&mut self, name: &str) {
        if self.race.linked() || self.subrace.linked() {
            self.forget_race();
            self.subrace = Pick::default();
        }
        name.clone_into(&mut self.race.text);
    }

    /// Takes a kind of the race.
    pub fn take_subrace(&mut self, link: Option<ContentRef>) {
        self.forget_race();
        self.subrace = Pick::default();
        if let Some(link) = link {
            self.subrace.take(link);
        }
    }

    /// Drops what belonged to the race of before.
    fn forget_race(&mut self) {
        self.race_abilities.clear();
        self.race_options.clear();
        self.race_cantrips.clear();
        self.feat = Pick::default();
        self.skills.clear();
        self.forget_origin(OriginDto::Race);
    }

    /// Takes a background.
    pub fn take_background(&mut self, link: Option<ContentRef>) {
        self.forget_background();
        self.background = Pick::default();
        if let Some(link) = link {
            self.background.take(link);
        }
    }

    /// Takes the name of a background as it is typed.
    pub fn write_background(&mut self, name: &str) {
        if self.background.linked() {
            self.forget_background();
        }
        name.clone_into(&mut self.background.text);
    }

    fn forget_background(&mut self) {
        self.skills.clear();
        self.forget_origin(OriginDto::Background);
    }

    /// Drops what the class of before gave.
    pub fn class_changed(&mut self) {
        self.forget_origin(OriginDto::Class);
    }

    fn forget_origin(&mut self, origin: OriginDto) {
        self.tools.retain(|pick| pick.origin != origin);
        self.languages.retain(|pick| pick.origin != origin);
        self.equipment.retain(|pick| pick.origin != origin);
    }

    /// Takes a point of the race for a score, or gives it back.
    pub fn toggle_ability(&mut self, ability: Ability) {
        if !self.race_abilities.remove(&ability) {
            self.race_abilities.insert(ability);
        }
    }

    /// The option taken for a trait.
    #[must_use]
    pub fn option_of(&self, feature: &str) -> Option<&str> {
        let mut options = self.race_options.iter();
        let option = options.find(|option| option.feature == feature)?;
        Some(&option.name)
    }

    /// Takes an option of a trait.
    pub fn take_option(&mut self, feature: &str, name: &str) {
        self.race_options.retain(|option| option.feature != feature);
        self.race_options.push(OptionPickDto {
            feature: feature.to_owned(),
            name: name.to_owned(),
        });
    }

    /// Takes one of `room` cantrips from the race, or gives it back. Where there
    /// is room for one, the new one replaces the other.
    pub fn toggle_cantrip(&mut self, spell: NewSpellDto, room: usize) {
        let had = self.has_cantrip(&spell.name);
        self.race_cantrips
            .retain(|other| room != 1 && !other.name.eq_ignore_ascii_case(&spell.name));
        if !had {
            self.race_cantrips.push(spell);
        }
    }

    /// Whether a cantrip is taken from the race.
    #[must_use]
    pub fn has_cantrip(&self, name: &str) -> bool {
        let mut cantrips = self.race_cantrips.iter();
        cantrips.any(|spell| spell.name.eq_ignore_ascii_case(name))
    }

    /// The tools or languages chosen for what `origin` gives.
    pub fn trained(&self, list: Trained, origin: OriginDto) -> impl Iterator<Item = &str> {
        self.training(list)
            .iter()
            .filter(move |pick| pick.origin == origin)
            .map(|pick| pick.name.as_str())
    }

    const fn training(&self, list: Trained) -> &Vec<TrainingPickDto> {
        match list {
            Trained::Tools => &self.tools,
            Trained::Languages => &self.languages,
        }
    }

    const fn training_mut(&mut self, list: Trained) -> &mut Vec<TrainingPickDto> {
        match list {
            Trained::Tools => &mut self.tools,
            Trained::Languages => &mut self.languages,
        }
    }

    /// How much of an offer is chosen.
    #[must_use]
    pub fn chosen_of(&self, offer: &TrainingOfferDto) -> usize {
        let lists = Trained::of(offer.kind).iter();
        lists
            .map(|list| self.trained(*list, offer.origin).count())
            .sum()
    }

    /// Takes a tool or a language, or gives it back. Where there is one to
    /// choose, the new one replaces the other.
    pub fn toggle_training(&mut self, offer: &TrainingOfferDto, list: Trained, name: &str) {
        let name = name.trim();
        let origin = offer.origin;
        let had = self
            .trained(list, origin)
            .any(|had| had.eq_ignore_ascii_case(name));
        for other in Trained::of(offer.kind) {
            self.training_mut(*other).retain(|pick| {
                let same = *other == list && pick.name.eq_ignore_ascii_case(name);
                pick.origin != origin || !(same || offer.choose == 1)
            });
        }
        if !had && !name.is_empty() {
            self.training_mut(list).push(TrainingPickDto {
                origin,
                name: name.to_owned(),
            });
        }
    }

    /// Takes a skill, or gives it back.
    pub fn toggle_skill(&mut self, skill: Skill) {
        if !self.skills.remove(&skill) {
            self.skills.insert(skill);
        }
    }

    fn equipment_of(&self, offer: &EquipmentOfferDto) -> Option<&EquipmentPickDto> {
        let mut picks = self.equipment.iter();
        picks.find(|pick| pick.origin == offer.origin && pick.line == offer.line)
    }

    /// The option taken for a line of equipment. A line with one option has it.
    #[must_use]
    pub fn equipment_option(&self, offer: &EquipmentOfferDto) -> Option<usize> {
        let single = (offer.options.len() == 1).then_some(0);
        single.or_else(|| self.equipment_of(offer).map(|pick| pick.option))
    }

    /// Takes an option of a line of equipment.
    pub fn take_equipment(&mut self, offer: &EquipmentOfferDto, option: usize) {
        self.equipment
            .retain(|pick| pick.origin != offer.origin || pick.line != offer.line);
        self.equipment.push(EquipmentPickDto {
            origin: offer.origin,
            line: offer.line,
            option,
            items: Vec::new(),
        });
    }

    /// The item taken for the open place `slot` of a line.
    #[must_use]
    pub fn item_in(&self, offer: &EquipmentOfferDto, slot: usize) -> Option<&RefOrText> {
        self.equipment_of(offer)?.items.get(slot)?.as_ref()
    }

    /// Takes an item for the open place `slot` of a line.
    pub fn take_item(&mut self, offer: &EquipmentOfferDto, slot: usize, item: Option<ContentRef>) {
        let Some(option) = self.equipment_option(offer) else {
            return;
        };
        if self.equipment_of(offer).is_none() {
            self.take_equipment(offer, option);
        }
        let mut picks = self.equipment.iter_mut();
        let pick = picks.find(|pick| pick.origin == offer.origin && pick.line == offer.line);
        if let Some(pick) = pick {
            if pick.items.len() <= slot {
                pick.items.resize(slot + 1, None);
            }
            pick.items[slot] = item.map(RefOrText::Ref);
        }
    }
}

/// The race that `race` is a kind of, when it is known.
fn parent_of<'a>(race: &KnownRaceDto, races: &'a [KnownRaceDto]) -> Option<&'a KnownRaceDto> {
    let parent = race.of.as_ref()?;
    let mut races = races.iter();
    races.find(|other| other.of.is_none() && other.entry.name.eq_ignore_ascii_case(parent))
}

fn link_to(race: &KnownRaceDto) -> ContentRef {
    ContentRef {
        id: race.entry.id.clone(),
        name: race.entry.name.clone(),
    }
}

/// The races to choose from first: those that are no kind of another known one.
#[must_use]
pub fn main_races(races: &[KnownRaceDto]) -> Vec<KnownRaceDto> {
    let main = races.iter().filter(|race| parent_of(race, races).is_none());
    main.cloned().collect()
}

/// The kinds of the race called `name`.
#[must_use]
pub fn kinds_of(races: &[KnownRaceDto], name: &str) -> Vec<KnownRaceDto> {
    let of = |race: &&KnownRaceDto| {
        let parent = race.of.as_ref();
        parent.is_some_and(|parent| parent.eq_ignore_ascii_case(name.trim()))
    };
    races.iter().filter(of).cloned().collect()
}

/// What a race adds to the scores, such as `+2 Constitution, +1 Wisdom`.
#[must_use]
pub fn race_points_text(race: &RaceOfferDto) -> String {
    let points = race.abilities.iter();
    let points: Vec<_> = points
        .map(|(ability, points)| format!("+{points} {}", ability_name(*ability)))
        .collect();
    points.join(", ")
}

/// What a race adds to one score, with the free points where the player put
/// them.
#[must_use]
pub fn race_points(race: &RaceOfferDto, draft: &CreationDraft, ability: Ability) -> i32 {
    let fixed = race.abilities.get(&ability).copied().unwrap_or(0);
    let free = race.free_abilities > 0 && draft.race_abilities.contains(&ability);
    i32::from(fixed) + i32::from(free)
}

/// What the first level brings without a choice.
#[must_use]
pub fn first_level_lines(plan: &LevelUpPlanDto) -> Vec<String> {
    let mut lines = plan.features.clone();
    if !plan.proficiencies.is_empty() {
        lines.push(format!("Proficient with {}", plan.proficiencies.join(", ")));
    }
    lines
}

/// The heading of a choice of tools or languages.
#[must_use]
pub const fn training_title(kind: TrainingKindDto) -> &'static str {
    match kind {
        TrainingKindDto::Tool => "Tools",
        TrainingKindDto::Language => "Languages",
        TrainingKindDto::ToolOrLanguage => "Tools or languages",
    }
}

const fn origin_text(origin: OriginDto) -> &'static str {
    match origin {
        OriginDto::Race => "race",
        OriginDto::Class => "class",
        OriginDto::Background => "background",
    }
}

/// An option of a line of equipment, such as `Leather armor, Longbow and 20 x
/// Arrow`.
#[must_use]
pub fn option_text(option: &EquipmentOptionDto) -> String {
    let mut parts: Vec<_> = option.items.iter().map(supply_text).collect();
    let last = parts.pop().unwrap_or_default();
    let mut text = if parts.is_empty() {
        last
    } else {
        format!("{} and {last}", parts.join(", "))
    };
    if option.if_proficient {
        text.push_str(" (if you are proficient)");
    }
    capitalized(&text)
}

/// The text with a capital letter in front.
#[must_use]
pub fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn supply_text(supply: &SupplyDto) -> String {
    let name = if supply.any {
        format!("any {}", supply.name)
    } else {
        supply.name.clone()
    };
    if supply.count == 1 {
        name
    } else {
        format!("{} x {name}", supply.count)
    }
}

/// The groups that an option leaves open, one for each item to take.
#[must_use]
pub fn open_items(option: &EquipmentOptionDto) -> Vec<String> {
    let open = option.items.iter().filter(|supply| supply.any);
    let open = open.flat_map(|supply| (0..supply.count).map(|_| supply.name.clone()));
    open.collect()
}

/// Something still open, with the page where it is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Open {
    /// The page; `None` for the name, which every page shows.
    pub page: Option<Page>,
    /// What is missing.
    pub text: String,
}

/// Everything that is still open, page by page. The same thing asked for twice,
/// as two lines of equipment do, is one entry.
#[must_use]
pub fn open_choices(plan: &CreationPlanDto) -> Vec<Open> {
    let class = plan.class.iter().flat_map(|class| &class.missing);
    let mut open: Vec<_> = plan.missing.iter().filter_map(single).collect();
    open.extend(equipment_open(&plan.missing));
    open.extend(class.map(|missing| Open {
        page: Some(Page::Class),
        text: missing_text(missing),
    }));
    let place = |open: &Open| Page::ALL.iter().position(|page| Some(*page) == open.page);
    open.sort_by_key(place);
    open
}

fn some(count: usize, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {one}s")
    }
}

/// The open lines of equipment and the open items, each kind with its number.
fn equipment_open(missing: &[UndecidedDto]) -> Vec<Open> {
    let mut lines = BTreeMap::<OriginDto, usize>::new();
    let mut items = BTreeMap::<&str, usize>::new();
    for missing in missing {
        match missing {
            UndecidedDto::Equipment { origin, .. } => *lines.entry(*origin).or_default() += 1,
            UndecidedDto::Item { group, count } => *items.entry(group).or_default() += count,
            _ => {}
        }
    }
    let lines = lines.into_iter().map(|(origin, count)| {
        let choices = some(count, "choice");
        format!("{choices} of equipment from the {}", origin_text(origin))
    });
    let items = items.into_iter().map(|(group, count)| some(count, group));
    let texts = lines.chain(items);
    let open = texts.map(|text| Open {
        page: Some(Page::Equipment),
        text,
    });
    open.collect()
}

/// What is said by itself: everything but equipment.
fn single(missing: &UndecidedDto) -> Option<Open> {
    let (page, text) = match missing {
        UndecidedDto::Name => (None, "A name".to_owned()),
        UndecidedDto::Race => (Some(Page::Race), "The race".to_owned()),
        UndecidedDto::Subrace { race } => (Some(Page::Race), format!("Which kind of {race}")),
        UndecidedDto::Abilities { count } => (
            Some(Page::Race),
            format!("{} for scores from the race", some(*count, "point")),
        ),
        UndecidedDto::TraitOption { name } => (Some(Page::Race), format!("{name}: choose one")),
        UndecidedDto::RaceCantrips { count } => (
            Some(Page::Race),
            format!("{} from the race", some(*count, "cantrip")),
        ),
        UndecidedDto::Feat => (Some(Page::Race), "The feat from the race".to_owned()),
        UndecidedDto::Class => (Some(Page::Class), "The class".to_owned()),
        UndecidedDto::Background => (Some(Page::Background), "The background".to_owned()),
        UndecidedDto::BackgroundFeature => (
            Some(Page::Background),
            "The feature of the background".to_owned(),
        ),
        UndecidedDto::Skills { count } => (
            Some(Page::Background),
            format!("{} from race and background", some(*count, "skill")),
        ),
        UndecidedDto::Training {
            origin,
            kind,
            count,
        } => {
            let what = match kind {
                TrainingKindDto::Tool => some(*count, "tool"),
                TrainingKindDto::Language => some(*count, "language"),
                TrainingKindDto::ToolOrLanguage if *count == 1 => "1 tool or language".to_owned(),
                TrainingKindDto::ToolOrLanguage => format!("{count} tools or languages"),
            };
            (
                Some(Page::of_origin(*origin)),
                format!("{what} from the {}", origin_text(*origin)),
            )
        }
        UndecidedDto::Equipment { .. } | UndecidedDto::Item { .. } => return None,
    };
    Some(Open { page, text })
}

/// Who the character is so far, such as `Hill Dwarf Cleric 1`.
#[must_use]
pub fn identity(made: &CharacterDraftDto) -> String {
    let body = &made.sheet.body;
    let race = body
        .identity
        .race
        .as_ref()
        .map(ref_text)
        .unwrap_or_default();
    let line = format!("{race} {}", class_line(&body.levels));
    line.trim().to_owned()
}

/// The numbers a player looks for first. One that nothing decides is left out.
#[must_use]
pub fn numbers(made: &CharacterDraftDto) -> Vec<(&'static str, String)> {
    let body = &made.sheet.body;
    let mut numbers = Vec::new();
    if !body.levels.is_empty() {
        numbers.push(("Hit points", body.hp.max.to_string()));
    }
    let shown = [
        ("Armour class", KnownStat::Ac, false),
        ("Initiative", KnownStat::Initiative, true),
        ("Speed", KnownStat::Speed, false),
        ("Proficiency bonus", KnownStat::ProficiencyBonus, true),
        ("Spell save DC", KnownStat::SpellDc, false),
    ];
    for (label, stat, bonus) in shown {
        let value = made.derived.values.get(&StatKey::Known(stat));
        let text = match value.and_then(|value| value.effective.as_ref()) {
            Some(OverrideValue::Int(value)) if bonus => signed(*value),
            Some(value) => value_text(Some(value)),
            None => continue,
        };
        numbers.push((label, text));
    }
    numbers
}

/// What the character carries, such as `20 x Arrow`.
#[must_use]
pub fn carried(made: &CharacterDraftDto) -> Vec<String> {
    let entries = made.sheet.body.inventory.iter();
    entries
        .map(|entry| match entry.qty {
            1 => item_name(&entry.item),
            qty => format!("{qty} x {}", item_name(&entry.item)),
        })
        .collect()
}

/// Adds a suggestion below what is written, once.
pub fn add_suggestion(text: &mut String, line: &str) {
    if text.contains(line) {
        return;
    }
    if !text.trim().is_empty() {
        text.push('\n');
    }
    text.push_str(line);
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            EntityId,
            EntityKind,
            InventoryEntry,
            InventoryEntryId,
            InventoryItem,
            ItemState,
            PlayerId,
            RefId,
        },
    };
    use localtt_protocol::{
        ContentKindDto,
        ContentSummaryDto,
        DerivedSheetDto,
        DerivedValueDto,
        HitPointGainDto,
        MissingDto,
        OffersDto,
        SlotMaximaDto,
    };

    use super::*;

    const ORDER: [Ability; 6] = [
        Ability::Wisdom,
        Ability::Constitution,
        Ability::Strength,
        Ability::Charisma,
        Ability::Dexterity,
        Ability::Intelligence,
    ];

    fn link(kind: &str, name: &str) -> ContentRef {
        let id = format!("srd2014:{kind}/{}", name.to_lowercase().replace(' ', "-"));
        ContentRef {
            id: RefId::parse(&id).expect("a valid id"),
            name: name.to_owned(),
        }
    }

    fn race(name: &str, of: Option<&str>) -> KnownRaceDto {
        KnownRaceDto {
            entry: ContentSummaryDto {
                id: link("race", name).id,
                kind: ContentKindDto::Race,
                name: name.to_owned(),
            },
            of: of.map(str::to_owned),
        }
    }

    fn first_level() -> LevelUpPlanDto {
        LevelUpPlanDto {
            class: "Fighter".to_owned(),
            class_level: 1,
            total_level: 1,
            hit_points: HitPointGainDto {
                die: Some(10),
                first: true,
                constitution: 0,
                traits: 0,
                earlier_levels: 0,
                average: Some(10),
                rolled: Some(10),
                gained: 10,
                maximum: 10,
            },
            numbers: Vec::new(),
            kept: Vec::new(),
            trackers: Vec::new(),
            pact_level: None,
            features: Vec::new(),
            improvements: Vec::new(),
            proficiencies: Vec::new(),
            requirements: Vec::new(),
            offers: OffersDto::default(),
            spells: None,
            missing: Vec::new(),
        }
    }

    fn training(kind: TrainingKindDto, choose: u8) -> TrainingOfferDto {
        TrainingOfferDto {
            origin: OriginDto::Background,
            kind,
            choose,
            tools: vec!["Lute".to_owned()],
            languages: vec!["Orc".to_owned()],
        }
    }

    fn supply(name: &str, count: u16, any: bool) -> SupplyDto {
        SupplyDto {
            name: name.to_owned(),
            count,
            any,
        }
    }

    fn option(items: Vec<SupplyDto>) -> EquipmentOptionDto {
        EquipmentOptionDto {
            items,
            if_proficient: false,
        }
    }

    fn line(options: Vec<EquipmentOptionDto>) -> EquipmentOfferDto {
        EquipmentOfferDto {
            origin: OriginDto::Class,
            line: 1,
            options,
            chosen: None,
        }
    }

    fn all(draft: &ScoreDraft) -> [i32; 6] {
        ORDER.map(|ability| draft.of(ability))
    }

    #[test]
    fn numbers_follow_the_class_until_one_is_moved() {
        let mut draft = ScoreDraft::default();
        assert!(draft.has_numbers());
        draft.follow(&ORDER);
        assert_eq!(all(&draft), STANDARD_ARRAY);

        draft.place(Ability::Charisma, 15);
        assert_eq!(all(&draft), [12, 14, 13, 15, 10, 8]);
        draft.follow(&ORDER);
        assert_eq!(draft.of(Ability::Charisma), 15);
        draft.suggest(&ORDER);
        assert_eq!(all(&draft), STANDARD_ARRAY);
        draft.place(Ability::Wisdom, 99);
        assert_eq!(all(&draft), STANDARD_ARRAY, "no such number");
    }

    #[test]
    fn rolls_are_handed_out_from_the_highest() {
        let mut draft = ScoreDraft::default();
        draft.follow(&ORDER);
        draft.decide(ScoreWay::Rolled, &ORDER);
        assert!(!draft.has_numbers());
        assert_eq!(all(&draft), STANDARD_ARRAY, "nothing is rolled yet");

        draft.roll(vec![9, 14, 14, 7, 16, 11], &ORDER);
        assert_eq!(all(&draft), [16, 14, 14, 11, 9, 7]);
        assert_eq!(draft.values(), [16, 14, 11, 9, 7]);
        draft.place(Ability::Intelligence, 14);
        assert_eq!(all(&draft).iter().sum::<i32>(), 71);
    }

    #[test]
    fn points_buy_scores_up_to_fifteen() {
        let mut draft = ScoreDraft::default();
        draft.decide(ScoreWay::Points, &ORDER);
        assert_eq!(draft.points_left(), Some(0), "the fixed numbers cost all");
        let (strength, charisma) = (Ability::Strength, Ability::Charisma);
        assert!(!draft.can_buy(charisma, true));
        assert!(!draft.can_buy(charisma, false), "8 is the lowest");
        draft.buy(strength, false);
        assert_eq!(draft.points_left(), Some(2));
        draft.buy(charisma, true);
        assert_eq!((draft.of(strength), draft.of(charisma)), (14, 9));

        draft.decide(ScoreWay::Typed, &ORDER);
        draft.write(strength, "18");
        draft.write(strength, "none");
        draft.write(charisma, "31");
        assert_eq!((draft.of(strength), draft.of(charisma)), (18, 9));
        assert_eq!(draft.points_left(), None);
        draft.decide(ScoreWay::Points, &ORDER);
        assert_eq!(draft.points_left(), Some(POINTS));
    }

    #[test]
    fn a_kind_of_a_race_goes_below_it() {
        let races = [
            race("Dwarf", None),
            race("Hill Dwarf", Some("dwarf")),
            race("Moon Elf", Some("Elf")),
        ];
        let names = |races: &[KnownRaceDto]| {
            let names = races.iter().map(|race| race.entry.name.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names(&main_races(&races)), ["Dwarf", "Moon Elf"]);
        assert_eq!(names(&kinds_of(&races, "Dwarf")), ["Hill Dwarf"]);

        let mut draft = CreationDraft::default();
        let class = LevelUpDraft::default();
        draft.take_race(Some(link("race", "Hill Dwarf")), &races);
        assert_eq!(
            (&*draft.race.text, &*draft.subrace.text),
            ("Dwarf", "Hill Dwarf")
        );
        let chosen = draft.choices(&class).race;
        assert_eq!(chosen.as_ref().map(ref_text), Some("Hill Dwarf"));

        draft.take_option("Draconic Ancestry", "Red");
        draft.take_option("Draconic Ancestry", "Blue");
        assert_eq!(draft.option_of("Draconic Ancestry"), Some("Blue"));
        draft.toggle_ability(Ability::Wisdom);
        draft.toggle_skill(Skill::Arcana);
        draft.take_subrace(None);
        assert_eq!(
            draft.choices(&class).race.as_ref().map(ref_text),
            Some("Dwarf")
        );
        assert!(draft.race_options.is_empty() && draft.race_abilities.is_empty());
        assert!(draft.skills.is_empty());

        draft.take_race(Some(link("race", "Moon Elf")), &races);
        assert_eq!((&*draft.race.text, &*draft.subrace.text), ("Moon Elf", ""));
        draft.write_race("Moon Elv");
        assert!(!draft.race.linked());
        draft.toggle_ability(Ability::Wisdom);
        draft.write_race("Moon Elves");
        assert_eq!(
            draft.race_abilities.len(),
            1,
            "a typed name keeps its choices"
        );
        draft.take_race(None, &races);
        assert_eq!(draft.choices(&class).race, None);
    }

    #[test]
    fn one_cantrip_replaces_the_other_where_there_is_room_for_one() {
        let cantrip = |name: &str| NewSpellDto {
            name: name.to_owned(),
            reference: None,
            level: Some(0),
            prepared: true,
        };
        let mut draft = CreationDraft::default();
        draft.toggle_cantrip(cantrip("Light"), 1);
        draft.toggle_cantrip(cantrip("Mage Hand"), 1);
        assert!(draft.has_cantrip("mage hand") && !draft.has_cantrip("Light"));
        draft.toggle_cantrip(cantrip("Light"), 2);
        assert_eq!(draft.race_cantrips.len(), 2);
        draft.toggle_cantrip(cantrip("Light"), 2);
        draft.toggle_cantrip(cantrip("Mage Hand"), 1);
        assert!(draft.race_cantrips.is_empty());
    }

    #[test]
    fn tools_and_languages_count_together_where_either_is_fine() {
        let mut draft = CreationDraft::default();
        let either = training(TrainingKindDto::ToolOrLanguage, 2);
        draft.toggle_training(&either, Trained::Tools, "Lute");
        draft.toggle_training(&either, Trained::Languages, " Orc ");
        draft.toggle_training(&either, Trained::Languages, " ");
        assert_eq!(draft.chosen_of(&either), 2);
        draft.toggle_training(&either, Trained::Tools, "lute");
        assert_eq!(draft.chosen_of(&either), 1);

        let one = training(TrainingKindDto::Language, 1);
        draft.toggle_training(&one, Trained::Languages, "Elvish");
        let languages: Vec<_> = draft
            .trained(Trained::Languages, OriginDto::Background)
            .collect();
        assert_eq!(languages, ["Elvish"]);
        assert_eq!(Trained::Tools.offered(&one), ["Lute"]);
        assert_eq!(Trained::Languages.offered(&one), ["Orc"]);

        draft.take_background(Some(link("background", "Acolyte")));
        assert_eq!(draft.chosen_of(&one), 0);
        draft.toggle_training(&one, Trained::Languages, "Elvish");
        draft.toggle_skill(Skill::Insight);
        draft.write_background("Sage");
        assert_eq!((draft.chosen_of(&one), draft.skills.len()), (0, 0));
        draft.toggle_skill(Skill::Arcana);
        draft.write_background("Sages");
        assert_eq!(draft.skills.len(), 1);
    }

    #[test]
    fn equipment_keeps_the_items_of_the_option_taken() {
        let mut draft = CreationDraft::default();
        let weapons = option(vec![supply("martial weapon", 2, true)]);
        let shield = option(vec![
            supply("martial weapon", 1, true),
            supply("Shield", 1, false),
        ]);
        let choice = line(vec![shield, weapons.clone()]);
        assert_eq!(open_items(&weapons), ["martial weapon", "martial weapon"]);
        assert_eq!(draft.equipment_option(&choice), None);
        draft.take_item(&choice, 0, Some(link("item", "Longsword")));
        assert!(draft.equipment.is_empty(), "no option is taken");

        draft.take_equipment(&choice, 1);
        draft.take_item(&choice, 1, Some(link("item", "Longsword")));
        assert_eq!(draft.item_in(&choice, 0), None);
        assert_eq!(draft.item_in(&choice, 1).map(ref_text), Some("Longsword"));
        draft.take_equipment(&choice, 0);
        assert_eq!(draft.item_in(&choice, 1), None);

        let single = line(vec![weapons]);
        draft.class_changed();
        assert_eq!(draft.equipment_option(&single), Some(0));
        draft.take_item(&single, 0, Some(link("item", "Rapier")));
        draft.take_item(&single, 0, None);
        assert_eq!(draft.equipment.len(), 1);
        assert_eq!(draft.item_in(&single, 0), None);
    }

    #[test]
    fn coins_take_the_place_of_equipment() {
        let mut draft = CreationDraft::default();
        draft.take_equipment(&line(Vec::new()), 0);
        let class = LevelUpDraft::default();
        let items = draft.choices(&class).equipment;
        assert!(matches!(items, StartingEquipmentDto::Items { picks } if picks.len() == 1));
        draft.buys = true;
        draft.gold = " 125 ".to_owned();
        draft.person.bonds = "My sister".to_owned();
        let coins = Coins {
            gp: 125,
            ..Coins::default()
        };
        assert_eq!(
            draft.choices(&class).equipment,
            StartingEquipmentDto::Coins { coins }
        );
        assert_eq!(draft.choices(&class).person.bonds, "My sister");
        assert_eq!(draft.asked(&class).person, PersonDto::default());
    }

    #[test]
    fn options_read_like_the_rulebook() {
        let mut archer = option(vec![
            supply("Leather armor", 1, false),
            supply("Longbow", 1, false),
            supply("Arrow", 20, false),
        ]);
        assert_eq!(
            option_text(&archer),
            "Leather armor, Longbow and 20 x Arrow"
        );
        archer.if_proficient = true;
        archer.items.truncate(1);
        assert_eq!(
            option_text(&archer),
            "Leather armor (if you are proficient)"
        );
        let any = option(vec![supply("simple weapon", 2, true)]);
        assert_eq!(option_text(&any), "2 x any simple weapon");
        let any = option(vec![supply("simple weapon", 1, true)]);
        assert_eq!(option_text(&any), "Any simple weapon");
        assert_eq!(option_text(&option(Vec::new())), "");
    }

    #[test]
    fn a_race_adds_points_where_the_player_puts_them() {
        let race = RaceOfferDto {
            abilities: [(Ability::Charisma, 2), (Ability::Constitution, 1)].into(),
            free_abilities: 2,
            ..RaceOfferDto::default()
        };
        assert_eq!(race_points_text(&race), "+1 Constitution, +2 Charisma");
        let mut draft = CreationDraft::default();
        draft.toggle_ability(Ability::Wisdom);
        let points = |draft: &CreationDraft, ability| race_points(&race, draft, ability);
        assert_eq!(points(&draft, Ability::Wisdom), 1);
        assert_eq!(points(&draft, Ability::Charisma), 2);
        draft.toggle_ability(Ability::Wisdom);
        assert_eq!(points(&draft, Ability::Wisdom), 0);
    }

    #[test]
    fn open_choices_are_sorted_by_page() {
        let training = |kind, count| UndecidedDto::Training {
            origin: OriginDto::Background,
            kind,
            count,
        };
        let plan = CreationPlanDto {
            class: Some(LevelUpPlanDto {
                missing: vec![MissingDto::Skills { count: 2 }],
                ..first_level()
            }),
            missing: vec![
                UndecidedDto::Item {
                    group: "martial weapon".to_owned(),
                    count: 2,
                },
                UndecidedDto::Equipment {
                    origin: OriginDto::Class,
                    line: 0,
                },
                UndecidedDto::Equipment {
                    origin: OriginDto::Class,
                    line: 2,
                },
                UndecidedDto::Item {
                    group: "martial weapon".to_owned(),
                    count: 1,
                },
                training(TrainingKindDto::ToolOrLanguage, 1),
                training(TrainingKindDto::ToolOrLanguage, 2),
                training(TrainingKindDto::Tool, 1),
                training(TrainingKindDto::Language, 2),
                UndecidedDto::Skills { count: 1 },
                UndecidedDto::BackgroundFeature,
                UndecidedDto::Background,
                UndecidedDto::Class,
                UndecidedDto::Feat,
                UndecidedDto::RaceCantrips { count: 1 },
                UndecidedDto::TraitOption {
                    name: "Draconic Ancestry".to_owned(),
                },
                UndecidedDto::Abilities { count: 2 },
                UndecidedDto::Subrace {
                    race: "Dwarf".to_owned(),
                },
                UndecidedDto::Race,
                UndecidedDto::Name,
            ],
            ..CreationPlanDto::default()
        };
        let open = open_choices(&plan);
        let texts: Vec<_> = open.iter().map(|open| open.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "A name",
                "The feat from the race",
                "1 cantrip from the race",
                "Draconic Ancestry: choose one",
                "2 points for scores from the race",
                "Which kind of Dwarf",
                "The race",
                "The class",
                "2 skills",
                "1 tool or language from the background",
                "2 tools or languages from the background",
                "1 tool from the background",
                "2 languages from the background",
                "1 skill from race and background",
                "The feature of the background",
                "The background",
                "2 choices of equipment from the class",
                "3 martial weapons",
            ]
        );
        assert_eq!(open[0].page, None);
        assert_eq!(open[7].page, Some(Page::Class));
    }

    #[test]
    fn pages_follow_each_other() {
        assert_eq!(Page::default().next(), Some(Page::Class));
        assert_eq!(Page::Person.next(), None);
        assert_eq!(Page::ALL.map(Page::label)[2], "Scores");
        assert_eq!(training_title(TrainingKindDto::Tool), "Tools");
        assert_eq!(training_title(TrainingKindDto::Language), "Languages");
        let either = training_title(TrainingKindDto::ToolOrLanguage);
        assert_eq!(either, "Tools or languages");
        for (origin, page) in [
            (OriginDto::Race, Page::Race),
            (OriginDto::Class, Page::Class),
            (OriginDto::Background, Page::Background),
        ] {
            assert_eq!(Page::of_origin(origin), page);
            assert_eq!(origin_text(origin), page.label().to_lowercase());
        }
    }

    #[test]
    fn a_first_level_lists_what_comes_with_it() {
        let plan = LevelUpPlanDto {
            features: vec!["Second Wind".to_owned()],
            proficiencies: vec!["Shields".to_owned(), "Simple weapons".to_owned()],
            ..first_level()
        };
        assert_eq!(
            first_level_lines(&plan),
            ["Second Wind", "Proficient with Shields, Simple weapons"]
        );
        assert!(first_level_lines(&first_level()).is_empty());
    }

    #[test]
    fn the_summary_names_who_it_is_and_what_they_carry() {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(11, 11);
        builder.class_level(RefOrText::Text("Cleric".to_owned()), 1, None);
        let sheet = builder.build_entity(EntityKind::Pc, EntityId::new(), "Mira", PlayerId::new());
        let mut sheet = sheet.expect("abilities and hp are set");
        sheet.body.identity.race = Some(RefOrText::Text("Hill Dwarf".to_owned()));
        for (name, qty) in [("Mace", 1), ("Torch", 10)] {
            sheet.body.inventory.push(InventoryEntry {
                id: InventoryEntryId::new(),
                item: InventoryItem::Ref(link("item", name)),
                qty,
                state: ItemState::Carried,
                attuned: false,
                notes: String::new(),
                unidentified: None,
                shot: 0,
            });
        }
        let value = |number: Option<i32>| DerivedValueDto {
            computed: number,
            override_value: None,
            effective: number.map(OverrideValue::Int),
            breakdown: Vec::new(),
            hint: None,
        };
        let mut made = CharacterDraftDto {
            sheet: Box::new(sheet),
            derived: DerivedSheetDto {
                values: [
                    (StatKey::Known(KnownStat::Ac), value(Some(18))),
                    (StatKey::Known(KnownStat::Initiative), value(Some(2))),
                    (StatKey::Known(KnownStat::SpellDc), value(None)),
                ]
                .into(),
                resources: BTreeMap::new(),
                slots: SlotMaximaDto {
                    spell: BTreeMap::new(),
                    pact: None,
                },
                hit_dice: BTreeMap::new(),
                warnings: Vec::new(),
                attacks: Vec::new(),
                defences: Vec::new(),
            },
            plan: CreationPlanDto::default(),
        };

        assert_eq!(identity(&made), "Hill Dwarf Cleric 1");
        assert_eq!(carried(&made), ["Mace", "10 x Torch"]);
        assert_eq!(
            numbers(&made),
            [
                ("Hit points", "11".to_owned()),
                ("Armour class", "18".to_owned()),
                ("Initiative", "+2".to_owned()),
            ]
        );
        made.sheet.body.levels.clear();
        assert_eq!(
            numbers(&made)[0].0,
            "Armour class",
            "hit points need a class"
        );
    }

    #[test]
    fn a_suggestion_is_added_once() {
        let mut text = String::new();
        add_suggestion(&mut text, "I quote sacred texts.");
        add_suggestion(&mut text, "I trust nobody.");
        add_suggestion(&mut text, "I quote sacred texts.");
        assert_eq!(text, "I quote sacred texts.\nI trust nobody.");
    }
}
