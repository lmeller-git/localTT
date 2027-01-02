//! Display formatting shared by the browser components.

use std::collections::BTreeMap;

use localtt_core::types::{
    AttackKind,
    Biography,
    CampaignTime,
    ClassLevel,
    DefenceKind,
    DiceExpr,
    EntityKind,
    FeatureCategory,
    FeedPayload,
    Hp,
    InventoryEntryId,
    InventoryItem,
    ItemState,
    Keep,
    KnownStat,
    OverrideValue,
    PlayerId,
    RefId,
    RefOrText,
    Roll,
    RollId,
    Size,
    Speed,
    SpellEntry,
    StatKey,
    TermResult,
};
use localtt_protocol::{
    AmmunitionDto,
    ContributionDto,
    ContributionOpDto,
    DerivedDefenceDto,
    DerivedSheetDto,
    DerivedValueDto,
    ElementRefDto,
    EntityViewDto,
    FeedEntryViewDto,
    PROTOCOL_VERSION,
    RollHintDto,
    RosterEntryViewDto,
    SheetViewDto,
    StatblockViewDto,
    ToolCallDto,
    WarningCodeDto,
};

use crate::{combat::natural, editing::SKILLS};

/// A human-readable entity kind.
#[must_use]
pub fn kind_label(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Pc => "Player character",
        EntityKind::Companion => "Companion",
        EntityKind::Summon => "Summon",
        EntityKind::Familiar => "Familiar",
        EntityKind::Npc => "NPC",
        EntityKind::Monster => "Monster",
        EntityKind::Chest => "Party chest",
        EntityKind::Note => "Note",
        EntityKind::Handout => "Handout",
    }
}

/// The campaign clock as a day and time.
#[must_use]
pub fn clock(value: CampaignTime) -> String {
    format!("Day {} {}", value.days_since_start(), value.time_of_day())
}

/// How many hours it stays light after dawn.
const DAYLIGHT_HOURS: u8 = 14;

/// Whether the sun is up, for a campaign whose day breaks at `dawn_hour`.
#[must_use]
pub const fn is_day(now: CampaignTime, dawn_hour: u8) -> bool {
    (now.time_of_day().hour + 24 - dawn_hour % 24) % 24 < DAYLIGHT_HOURS
}

/// The visible name of an entity view.
#[must_use]
pub fn entity_name(view: &EntityViewDto) -> String {
    view.name.clone().unwrap_or_else(|| "Unnamed".to_owned())
}

/// A player's display name, or their id when the roster does not know them.
#[must_use]
pub fn player_name(id: PlayerId, roster: &[RosterEntryViewDto]) -> String {
    roster
        .iter()
        .find(|entry| entry.id == id)
        .map(seat_name)
        .unwrap_or_else(|| id.to_string())
}

/// The name of a seat, which says when an agent plays it.
#[must_use]
pub fn seat_name(seat: &RosterEntryViewDto) -> String {
    seat_name_with(seat, &[])
}

/// [`seat_name`] with more to know about the seat in the same brackets.
#[must_use]
pub fn seat_name_with(seat: &RosterEntryViewDto, more: &[String]) -> String {
    let agent = seat.agent.then(|| "agent".to_owned());
    let notes: Vec<_> = agent.into_iter().chain(more.iter().cloned()).collect();
    if notes.is_empty() {
        seat.display_name.clone()
    } else {
        format!("{} ({})", seat.display_name, notes.join(", "))
    }
}

/// One tool call of an agent for the debug panel: who asked for what.
#[must_use]
pub fn tool_call(call: &ToolCallDto, roster: &[RosterEntryViewDto]) -> String {
    let who = player_name(call.player, roster);
    let failed = if call.failed { ", refused" } else { "" };
    let ToolCallDto {
        tool,
        arguments,
        took_ms,
        ..
    } = call;
    format!("{who}: {tool} {arguments} ({took_ms} ms{failed})")
}

/// Formats an override or derived value.
#[must_use]
pub fn value_text(value: Option<&OverrideValue>) -> String {
    match value {
        Some(OverrideValue::Int(value)) => value.to_string(),
        Some(OverrideValue::Bool(value)) => {
            if *value {
                "yes".to_owned()
            } else {
                "no".to_owned()
            }
        }
        Some(OverrideValue::Text(value)) => value.clone(),
        None => "-".to_owned(),
    }
}

/// Reads one effective derived value from a sheet.
#[must_use]
pub fn stat_value(sheet: &SheetViewDto, key: &str) -> String {
    let Ok(key) = StatKey::parse(key) else {
        return "-".to_owned();
    };
    sheet
        .sheet
        .values
        .get(&key)
        .map(|value| value_text(value.effective.as_ref()))
        .unwrap_or_else(|| "-".to_owned())
}

/// The displayed text of a derived bonus, such as a modifier: `+2`, `-1`.
#[must_use]
#[inline]
pub fn stat_bonus(sheet: &SheetViewDto, key: &str) -> String {
    let text = stat_value(sheet, key);
    text.parse::<i32>().map_or(text, signed)
}

/// Advantage or disadvantage on the rolls of a stat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatHint {
    /// The abbreviation.
    pub text: &'static str,
    /// Where it comes from.
    pub reason: String,
}

impl StatHint {
    /// The hint of a derived value, if its rolls have one.
    #[must_use]
    pub fn of(value: &DerivedValueDto) -> Option<Self> {
        let (text, op) = match value.hint? {
            RollHintDto::Advantage => ("adv.", ContributionOpDto::Advantage),
            RollHintDto::Disadvantage => ("dis.", ContributionOpDto::Disadvantage),
            RollHintDto::Normal => return None,
        };
        let reasons: Vec<_> = value
            .breakdown
            .iter()
            .filter(|contribution| contribution.op == op)
            .map(contribution_text)
            .collect();
        Some(Self {
            text,
            reason: reasons.join(", "),
        })
    }
}

/// The hint of one stat of a sheet.
#[must_use]
pub fn stat_hint(sheet: &SheetViewDto, key: &str) -> Option<StatHint> {
    let key = StatKey::parse(key).ok()?;
    StatHint::of(sheet.sheet.values.get(&key)?)
}

/// The hit points of a creature with the maximum that counts at the moment.
#[must_use]
pub fn hit_points(stats: &StatblockViewDto) -> Option<Hp> {
    let hp = stats.hp?;
    Some(Hp {
        max: stats.hp_maximum.unwrap_or(hp.max),
        ..hp
    })
}

/// Why another hit point maximum counts than the written one, such as
/// `Maximum 14 instead of 28: Exhaustion`.
#[must_use]
pub fn changed_maximum(stats: &StatblockViewDto, sheet: Option<&SheetViewDto>) -> Option<String> {
    let maximum = stats.hp_maximum?;
    let written = stats.hp?.max;
    let text = format!("Maximum {maximum} instead of {written}");
    let value = sheet.and_then(|sheet| {
        let values = &sheet.sheet.values;
        values.get(&StatKey::Known(KnownStat::HpMax))
    });
    let reasons = value.map_or_else(Vec::new, |value| {
        if value.override_value.is_some() {
            return vec!["set by hand".to_owned()];
        }
        let parts = value.breakdown.iter();
        parts
            .filter(|part| part.op != ContributionOpDto::Set || part.value != Some(written))
            .map(|part| part.label.clone())
            .collect()
    });
    Some(if reasons.is_empty() {
        text
    } else {
        format!("{text}: {}", reasons.join(", "))
    })
}

/// What a level of exhaustion does; `None` without one.
#[must_use]
pub fn exhaustion_text(level: u8) -> Option<&'static str> {
    Some(match level {
        0 => return None,
        1 => "Disadvantage on checks",
        2 => "Disadvantage on checks, half the speed",
        3 => "Disadvantage on checks, attacks and saves, half the speed",
        4 => {
            "Disadvantage on checks, attacks and saves, half the speed, half the hit point maximum"
        }
        5 => "Disadvantage on checks, attacks and saves, no speed, half the hit point maximum",
        6.. => "The sixth level is death",
    })
}

/// The display text of a reference or free text.
#[must_use]
#[inline]
pub fn ref_text(value: &RefOrText) -> &str {
    match value {
        RefOrText::Text(text) => text,
        RefOrText::Ref(reference) => &reference.name,
    }
}

/// A stat as a person says it, such as `Stealth` or `DEX save`.
#[must_use]
pub fn stat_label(stat: &StatKey) -> String {
    let StatKey::Known(known) = stat else {
        let key = stat.to_string();
        return match key.strip_prefix("damage.") {
            Some("roll") => "damage".to_owned(),
            Some(kind) => format!("{kind} damage"),
            None => amount_label(&key).map_or(key, str::to_owned),
        };
    };
    match known {
        KnownStat::Save(ability) => format!("{} save", ability.to_string().to_uppercase()),
        KnownStat::AbilityModifier(ability) => {
            format!("{} check", ability.to_string().to_uppercase())
        }
        KnownStat::Skill(skill) => SKILLS
            .iter()
            .find(|(known, _)| known == skill)
            .map_or_else(|| stat.to_string(), |(_, label)| (*label).to_owned()),
        KnownStat::Attack(kind) => match kind {
            AttackKind::Melee => "melee attack".to_owned(),
            AttackKind::Ranged => "ranged attack".to_owned(),
            AttackKind::Spell => "spell attack".to_owned(),
        },
        KnownStat::HpMax => "hit point maximum".to_owned(),
        KnownStat::Ac
        | KnownStat::Initiative
        | KnownStat::Speed
        | KnownStat::ProficiencyBonus
        | KnownStat::AbilityScore(_)
        | KnownStat::PassiveScore(_)
        | KnownStat::SpellDc
        | KnownStat::PerTurn(_)
        | KnownStat::Group(_) => stat.to_string(),
    }
}

/// What a roll that is no damage counts, by its key; `None` for any other key.
#[must_use]
pub fn amount_label(key: &str) -> Option<&'static str> {
    match key {
        "healing" => Some("healing"),
        "temp_hp" => Some("temporary hit points"),
        "affected_hp" => Some("hit points of creatures"),
        _ => None,
    }
}

/// The last roll as the slip on the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollSlipText {
    /// The roll, so that two equal results are still two slips.
    pub id: RollId,
    /// What was rolled.
    pub label: String,
    /// The total.
    pub total: i32,
    /// The dice behind the total.
    pub detail: String,
}

/// Describes a roll: its total, every die and a natural 20 or 1 on an attack.
#[must_use]
pub fn roll_slip(label: String, roll: &Roll) -> RollSlipText {
    let mut detail = roll
        .result
        .terms
        .iter()
        .map(term_text)
        .collect::<Vec<_>>()
        .join(" ");
    match natural(roll) {
        Some(20) => detail.push_str(", natural 20"),
        Some(1) => detail.push_str(", natural 1"),
        _ => {}
    }
    RollSlipText {
        id: roll.id,
        label,
        total: roll.result.total,
        detail,
    }
}

/// One term: its dice with the dropped ones in brackets, or its flat value.
fn term_text(term: &TermResult) -> String {
    let source = term
        .source
        .as_ref()
        .map_or_else(String::new, |source| format!(" {source}"));
    if term.dice.is_empty() {
        return format!("{}{source}", signed(term.total));
    }
    let dice = term
        .dice
        .iter()
        .map(|die| {
            if die.kept {
                format!("[{}]", die.value)
            } else {
                format!("({} dropped)", die.value)
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let flat = term.total
        - term
            .dice
            .iter()
            .filter(|die| die.kept)
            .map(|die| die.value)
            .sum::<i32>();
    if flat == 0 {
        format!("{dice}{source}")
    } else {
        format!("{dice} {}{source}", signed(flat))
    }
}

/// A save or skill bonus as the sheet writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckValue {
    /// The value to use, signed.
    pub effective: String,
    /// The computed value behind an override, to be shown struck through.
    pub computed: Option<String>,
    /// Advantage or disadvantage.
    pub hint: Option<StatHint>,
}

impl From<&DerivedValueDto> for CheckValue {
    fn from(value: &DerivedValueDto) -> Self {
        let effective = match &value.effective {
            Some(OverrideValue::Int(bonus)) => signed(*bonus),
            other => value_text(other.as_ref()),
        };
        Self {
            effective,
            computed: value
                .override_value
                .as_ref()
                .map(|_| value.computed.map_or_else(|| "-".to_owned(), signed)),
            hint: StatHint::of(value),
        }
    }
}

/// The class lines as one text, such as `Wizard (Evocation) 5 / Fighter 2`.
#[must_use]
pub fn class_line(levels: &[ClassLevel]) -> String {
    levels
        .iter()
        .map(|line| {
            let class = ref_text(&line.class);
            match &line.subclass {
                Some(subclass) => format!("{class} ({}) {}", ref_text(subclass), line.level),
                None => format!("{class} {}", line.level),
            }
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

/// One labelled box of the paper sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaperLine {
    /// The label.
    pub label: &'static str,
    /// What is written in it.
    pub text: String,
    /// The reference entry behind the text.
    pub link: Option<RefId>,
}

/// The reference entry behind a value.
fn ref_link(value: &RefOrText) -> Option<RefId> {
    match value {
        RefOrText::Ref(reference) => Some(reference.id.clone()),
        RefOrText::Text(_) => None,
    }
}

/// The identity boxes at the head of a sheet, without the empty ones. Race,
/// background and a single class link to their reference entries.
#[must_use]
pub fn identity_lines(stats: &StatblockViewDto) -> Vec<PaperLine> {
    let identity = stats.identity.as_ref();
    let race = identity.and_then(|identity| identity.race.as_ref());
    let background = identity.and_then(|identity| identity.background.as_ref());
    let class = match stats.levels.as_deref() {
        Some([line]) => Some(&line.class),
        _ => None,
    };
    let origin = |value: Option<&RefOrText>| value.map(|value| ref_text(value).to_owned());
    let mut lines = filled([
        ("Class and level", stats.levels.as_deref().map(class_line)),
        ("Race", origin(race)),
        ("Background", origin(background)),
        (
            "Alignment",
            identity.map(|identity| identity.alignment.clone()),
        ),
        (
            "Experience",
            identity
                .and_then(|identity| identity.experience)
                .map(|points| points.to_string()),
        ),
        ("Type", stats.creature_type.clone()),
        ("Size", stats.size.map(|size| size_label(size).to_owned())),
        ("Challenge", stats.cr.map(|cr| cr.to_string())),
    ]);
    for line in &mut lines {
        line.link = match line.label {
            "Class and level" => class,
            "Race" => race,
            "Background" => background,
            _ => None,
        }
        .and_then(ref_link);
    }
    lines
}

/// Personality, appearance and story, without the empty boxes.
#[must_use]
pub fn story_lines(biography: &Biography) -> Vec<PaperLine> {
    filled(
        [
            ("Personality traits", &biography.personality),
            ("Ideals", &biography.ideals),
            ("Bonds", &biography.bonds),
            ("Flaws", &biography.flaws),
            ("Age", &biography.age),
            ("Height", &biography.height),
            ("Weight", &biography.weight),
            ("Eyes", &biography.eyes),
            ("Skin", &biography.skin),
            ("Hair", &biography.hair),
            ("Appearance", &biography.appearance),
            ("Backstory", &biography.backstory),
            ("Allies and organizations", &biography.allies),
            ("Faction", &biography.faction),
            ("Treasure", &biography.treasure),
        ]
        .map(|(label, text)| (label, Some(text.clone()))),
    )
}

/// Proficiencies, languages, senses and special movement, without the empty ones.
#[must_use]
pub fn trait_lines(stats: &StatblockViewDto) -> Vec<PaperLine> {
    let proficiencies = stats.proficiencies.as_ref();
    filled([
        (
            "Armor",
            proficiencies.and_then(|proficiencies| proficiencies.armor.clone()),
        ),
        (
            "Weapons",
            proficiencies.and_then(|proficiencies| proficiencies.weapons.clone()),
        ),
        (
            "Tools",
            proficiencies.and_then(|proficiencies| proficiencies.tools.clone()),
        ),
        (
            "Languages",
            proficiencies.and_then(|proficiencies| proficiencies.languages.clone()),
        ),
        ("Senses", stats.senses.clone()),
        ("Other speeds", stats.speed.as_ref().map(other_speeds)),
    ])
}

/// What protects a creature, one line for each kind.
///
/// The derived `sheet` also knows what its features, items and statuses add.
/// Without one the boxes of the stat block have to do.
#[must_use]
pub fn defence_lines(stats: &StatblockViewDto, sheet: Option<&DerivedSheetDto>) -> Vec<PaperLine> {
    let text = |kind| match sheet {
        Some(sheet) => {
            let lines = sheet.defences.iter().filter(|line| line.kind == kind);
            let texts: Vec<_> = lines.map(defence_text).collect();
            Some(texts.join("; "))
        }
        None => stats
            .defences
            .as_ref()
            .map(|defences| defences.text(kind).to_owned()),
    };
    filled(DefenceKind::EVERY.map(|kind| (kind.label(), text(kind))))
}

/// A defence and where it comes from, such as `cold (Ring of Warmth)`.
fn defence_text(line: &DerivedDefenceDto) -> String {
    match &line.label {
        Some(label) => format!("{} ({label})", line.text),
        None => line.text.clone(),
    }
}

fn filled<const N: usize>(lines: [(&'static str, Option<String>); N]) -> Vec<PaperLine> {
    lines
        .into_iter()
        .filter_map(|(label, text)| {
            text.filter(|text| !text.trim().is_empty())
                .map(|text| PaperLine {
                    label,
                    text,
                    link: None,
                })
        })
        .collect()
}

/// Every speed but walking, such as `fly 60 ft (hover), swim 30 ft`.
#[must_use]
pub fn other_speeds(speed: &Speed) -> String {
    let fly = if speed.hover { " (hover)" } else { "" };
    [
        ("fly", speed.fly_ft, fly),
        ("swim", speed.swim_ft, ""),
        ("climb", speed.climb_ft, ""),
        ("burrow", speed.burrow_ft, ""),
    ]
    .into_iter()
    .filter_map(|(name, feet, suffix)| feet.map(|feet| format!("{name} {feet} ft{suffix}")))
    .collect::<Vec<_>>()
    .join(", ")
}

/// The printed name of a size.
#[must_use]
pub fn size_label(size: Size) -> &'static str {
    match size {
        Size::Tiny => "Tiny",
        Size::Small => "Small",
        Size::Medium => "Medium",
        Size::Large => "Large",
        Size::Huge => "Huge",
        Size::Gargantuan => "Gargantuan",
    }
}

/// The printed name of a feature category.
#[must_use]
pub fn feature_category_label(category: FeatureCategory) -> &'static str {
    match category {
        FeatureCategory::Class => "Class",
        FeatureCategory::Race => "Race",
        FeatureCategory::Feat => "Feat",
        FeatureCategory::Trait => "Trait",
        FeatureCategory::Action => "Action",
        FeatureCategory::Reaction => "Reaction",
        FeatureCategory::Legendary => "Legendary action",
        FeatureCategory::Other => "Other",
    }
}

/// Formats one contribution in a derived-value breakdown.
#[must_use]
pub fn contribution_text(contribution: &ContributionDto) -> String {
    let op = match contribution.op {
        ContributionOpDto::Set => "set",
        ContributionOpDto::Add => "add",
        ContributionOpDto::Min => "min",
        ContributionOpDto::Max => "max",
        ContributionOpDto::Advantage => "advantage",
        ContributionOpDto::Disadvantage => "disadvantage",
    };
    match contribution.value {
        Some(value) => format!("{op} {value} ({})", contribution.label),
        None => format!("{op} ({})", contribution.label),
    }
}

/// What a weapon shoots and how many are left.
#[must_use]
pub fn ammunition(found: &AmmunitionDto) -> String {
    let AmmunitionDto { name, left, .. } = found;
    if *left < 1 {
        format!("{name}: none left")
    } else {
        format!("{name}: {left} left")
    }
}

/// What the rules hold against an item in use, in a few words.
#[must_use]
pub fn item_problems(sheet: &SheetViewDto, entry: InventoryEntryId) -> Vec<&'static str> {
    let about = Some(ElementRefDto::Item { id: entry });
    let warnings = sheet.sheet.warnings.iter();
    warnings
        .filter(|warning| warning.element == about)
        .filter_map(|warning| match warning.code {
            WarningCodeDto::ArmorProficiency => Some("not proficient"),
            WarningCodeDto::NotAttuned => Some("not attuned"),
            WarningCodeDto::StrengthRequirement => Some("not strong enough"),
            _ => None,
        })
        .collect()
}

/// The name of an inventory entry's item.
#[must_use]
pub fn item_name(item: &InventoryItem) -> String {
    match item {
        InventoryItem::Ref(reference) => reference.name.clone(),
        InventoryItem::Inline(inline) => inline.name.clone(),
    }
}

/// The name of a search hit, with the pack it comes from; the shipped rules need
/// no label.
#[must_use]
pub fn hit_label(name: &str, id: &RefId) -> String {
    if id.namespace().starts_with("pack.") {
        format!("{name} ({})", id.namespace())
    } else {
        name.to_owned()
    }
}

/// Where an entry comes from, with whom to thank or the licence when that is known.
#[must_use]
pub fn credit(source: &str, thanks: &str) -> String {
    if thanks.is_empty() {
        source.to_owned()
    } else {
        format!("{source} / {thanks}")
    }
}

/// What is written about an item that has no page of its own.
#[must_use]
pub fn item_text(item: &InventoryItem) -> Option<String> {
    match item {
        InventoryItem::Inline(inline) if !inline.description.is_empty() => {
            Some(inline.description.clone())
        }
        InventoryItem::Inline(_) | InventoryItem::Ref(_) => None,
    }
}

/// The content reference of an inventory item, when it is a reference.
#[must_use]
pub fn item_reference(item: &InventoryItem) -> Option<RefId> {
    match item {
        InventoryItem::Ref(reference) => Some(reference.id.clone()),
        InventoryItem::Inline(_) => None,
    }
}

/// The banner text when the server speaks a different protocol version than
/// this build, `None` when they match.
///
/// Version `0` is a server that predates the field. The check only warns: the
/// session stays usable, since a mismatch may well be harmless.
#[must_use]
pub fn protocol_notice(server_version: u32) -> Option<String> {
    if server_version == PROTOCOL_VERSION {
        return None;
    }
    let server = if server_version == 0 {
        "an unknown protocol version".to_owned()
    } else {
        format!("protocol version {server_version}")
    };
    Some(format!(
        "this page speaks protocol version {PROTOCOL_VERSION} but the server reports {server}; \
         rebuild web/dist or reload if something looks wrong"
    ))
}

/// A signed bonus the way a paper sheet writes it: `+6`, `+0`, `-1`.
#[must_use]
pub fn signed(value: i32) -> String {
    format!("{value:+}")
}

/// One dice expression in the parser's notation, nested terms parenthesized
/// where precedence needs them.
#[must_use]
pub fn dice_expr(expr: &DiceExpr) -> String {
    match expr {
        DiceExpr::Const { value } => value.to_string(),
        DiceExpr::Roll { count, sides, keep } => match keep {
            None => format!("{count}d{sides}"),
            Some(Keep::Highest { count: keep }) => format!("{count}d{sides}kh{keep}"),
            Some(Keep::Lowest { count: keep }) => format!("{count}d{sides}kl{keep}"),
        },
        DiceExpr::Advantage { inner } => format!("adv({})", dice_expr(inner)),
        DiceExpr::Disadvantage { inner } => format!("dis({})", dice_expr(inner)),
        DiceExpr::Add { lhs, rhs } => format!(
            "{}+{}",
            dice_operand(lhs, PRECEDENCE_ADD),
            dice_operand(rhs, PRECEDENCE_MUL)
        ),
        DiceExpr::Sub { lhs, rhs } => format!(
            "{}-{}",
            dice_operand(lhs, PRECEDENCE_ADD),
            dice_operand(rhs, PRECEDENCE_MUL)
        ),
        DiceExpr::Mul { lhs, rhs } => format!(
            "{}*{}",
            dice_operand(lhs, PRECEDENCE_MUL),
            dice_operand(rhs, PRECEDENCE_MUL)
        ),
    }
}

/// The binding strength of a top-level operator; constants, pools and
/// advantage wrappers are atomic.
const PRECEDENCE_ADD: u8 = 0;
const PRECEDENCE_MUL: u8 = 1;
const PRECEDENCE_ATOM: u8 = 2;

fn dice_precedence(expr: &DiceExpr) -> u8 {
    match expr {
        DiceExpr::Add { .. } | DiceExpr::Sub { .. } => PRECEDENCE_ADD,
        DiceExpr::Mul { .. } => PRECEDENCE_MUL,
        DiceExpr::Const { .. }
        | DiceExpr::Roll { .. }
        | DiceExpr::Advantage { .. }
        | DiceExpr::Disadvantage { .. } => PRECEDENCE_ATOM,
    }
}

fn dice_operand(expr: &DiceExpr, minimum: u8) -> String {
    let rendered = dice_expr(expr);
    if dice_precedence(expr) < minimum {
        format!("({rendered})")
    } else {
        rendered
    }
}

/// A human-readable inventory state.
#[must_use]
pub const fn item_state_label(state: ItemState) -> &'static str {
    match state {
        ItemState::Carried => "carried",
        ItemState::Equipped => "equipped",
        ItemState::BothHands => "both hands",
        ItemState::Stowed => "stowed",
    }
}

/// One readable feed line; `subject` names the entity the entry is about.
#[must_use]
pub fn feed_line(
    entry: &FeedEntryViewDto,
    roster: &[RosterEntryViewDto],
    subject: Option<&str>,
) -> String {
    let time = clock(entry.clock_s);
    let text = match &entry.payload {
        FeedPayload::Roll { roll } => {
            let who = player_name(roll.roller, roster);
            let what = roll
                .context
                .as_ref()
                .map(|context| {
                    context
                        .stat
                        .as_ref()
                        .map(stat_label)
                        .unwrap_or_else(|| format!("{:?}", context.kind).to_lowercase())
                })
                .unwrap_or_else(|| "roll".to_owned());
            let dc = roll
                .context
                .as_ref()
                .and_then(|context| context.target_dc)
                .map_or_else(String::new, |dc| format!(", DC {dc}"));
            let whom = subject.map_or_else(String::new, |name| format!(" for {name}"));
            format!("{who} rolled {}{whom} ({what}{dc})", roll.result.total)
        }
        FeedPayload::StatusExpired { name, .. } => {
            let who = subject.map(str::to_owned).unwrap_or_else(|| {
                entry
                    .actor
                    .map(|actor| player_name(actor, roster))
                    .unwrap_or_else(|| "A status".to_owned())
            });
            format!("{who}: {name} expired")
        }
        FeedPayload::ConcentrationEnded { name } => match subject {
            Some(subject) => format!("{subject} no longer concentrates on {name}"),
            None => format!("Concentration ended: {name}"),
        },
        FeedPayload::Hint { text } => format!("Hint: {text}"),
    };
    format!("{time}  {text}")
}

/// The sort rank that keeps unknown-level spells after the leveled ones.
const UNLEVELED_RANK: u16 = 1000;

/// A spell level as the paper sheet labels it: `0` is "Cantrips", `None` is
/// "Unleveled", and leveled spells use an ordinal.
#[must_use]
pub fn spell_level_label(level: Option<u8>) -> String {
    match level {
        None => "Unleveled".to_owned(),
        Some(0) => "Cantrips".to_owned(),
        Some(level) => format!("{level}{}", ordinal_suffix(level)),
    }
}

/// One level group of a spell list: its sort rank, its label and its spells.
///
/// Cantrips come first, then levels 1 to 9 in order, then unknown levels.
#[must_use]
pub fn spell_groups(spells: &[SpellEntry]) -> Vec<(u16, String, Vec<SpellEntry>)> {
    let mut groups: BTreeMap<u16, Vec<SpellEntry>> = BTreeMap::new();
    for spell in spells {
        let rank = spell.level.map_or(UNLEVELED_RANK, u16::from);
        groups.entry(rank).or_default().push(spell.clone());
    }
    groups
        .into_iter()
        .map(|(rank, spells)| {
            let label = if rank == UNLEVELED_RANK {
                spell_level_label(None)
            } else {
                spell_level_label(u8::try_from(rank).ok())
            };
            (rank, label, spells)
        })
        .collect()
}

fn ordinal_suffix(value: u8) -> &'static str {
    match (value % 10, value % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        ContentRef,
        EntityId,
        Ext,
        FeedEntryId,
        InlineItem,
        ItemKind,
        Keep,
        Role,
        UnixTime,
    };
    use localtt_protocol::{DerivedSheetDto, SlotMaximaDto};

    use super::*;

    fn written(lines: Vec<PaperLine>) -> Vec<(&'static str, String)> {
        lines
            .into_iter()
            .map(|line| (line.label, line.text))
            .collect()
    }

    #[test]
    fn a_tool_call_says_who_asked_for_what() {
        let house = PlayerId::new();
        let roster = [RosterEntryViewDto {
            id: house,
            display_name: "The house".to_owned(),
            role: Role::Player,
            agent: true,
        }];
        let mut call = ToolCallDto {
            at: UnixTime::from_seconds(0),
            player: house,
            tool: "say".to_owned(),
            arguments: r#"{"text":"Hm"}"#.to_owned(),
            answer: String::new(),
            failed: false,
            took_ms: 12,
        };

        let fine = tool_call(&call, &roster);
        call.failed = true;
        let refused = tool_call(&call, &roster);

        assert_eq!(fine, r#"The house (agent): say {"text":"Hm"} (12 ms)"#);
        assert!(refused.ends_with("(12 ms, refused)"), "{refused}");
    }

    #[test]
    fn picked_origins_and_a_single_class_link_to_the_reference() {
        let link = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name });
        let level = |class: serde_json::Value| serde_json::json!({ "id": EntityId::new(), "class": class, "level": 1 });
        let wizard = level(link("srd2014:class/wizard", "Wizard"));
        let stats = |levels: Vec<serde_json::Value>| {
            serde_json::from_value::<StatblockViewDto>(serde_json::json!({
                "levels": levels,
                "identity": {
                    "race": link("srd2014:race/elf", "Elf"),
                    "background": "Sailor",
                    "alignment": "",
                },
                "exhaustion": 0,
                "inspiration": false,
            }))
            .expect("the statblock parses")
        };
        let links = |stats: &StatblockViewDto| {
            identity_lines(stats)
                .into_iter()
                .map(|line| (line.label, line.link.map(|link| link.to_string())))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            links(&stats(vec![wizard.clone()])),
            [
                ("Class and level", Some("srd2014:class/wizard".to_owned())),
                ("Race", Some("srd2014:race/elf".to_owned())),
                ("Background", None),
            ]
        );
        assert_eq!(
            links(&stats(vec![wizard.clone(), wizard]))[0],
            ("Class and level", None),
            "two classes share one line, which cannot link to both"
        );
    }

    #[test]
    fn day_breaks_at_dawn_and_lasts_fourteen_hours() {
        let at = |hour: i64| CampaignTime::from_seconds(hour * 3_600);
        for (hour, dawn, day) in [
            (0, 6, false),
            (5, 6, false),
            (6, 6, true),
            (19, 6, true),
            (20, 6, false),
            (30, 6, true),
            (-1, 6, false),
            (1, 14, true),
            (4, 14, false),
        ] {
            assert_eq!(is_day(at(hour), dawn), day, "hour {hour}, dawn at {dawn}");
        }
    }

    #[test]
    fn the_clock_is_readable_and_handles_the_origin() {
        assert_eq!(clock(CampaignTime::from_seconds(0)), "Day 0 00:00:00");
        assert_eq!(clock(CampaignTime::from_seconds(90_061)), "Day 1 01:01:01");
    }

    #[test]
    fn values_cover_each_override_shape() {
        assert_eq!(value_text(Some(&OverrideValue::Int(3))), "3");
        assert_eq!(value_text(Some(&OverrideValue::Bool(true))), "yes");
        assert_eq!(
            value_text(Some(&OverrideValue::Text("blessed".to_owned()))),
            "blessed"
        );
        assert_eq!(value_text(None), "-");
    }

    #[test]
    fn hint_feed_lines_carry_the_clock_and_text() {
        let entry = FeedEntryViewDto {
            id: FeedEntryId::new(1),
            ts: UnixTime::from_seconds(0),
            clock_s: CampaignTime::from_seconds(3_600),
            actor: None,
            entity: Some(EntityId::new()),
            payload: FeedPayload::Hint {
                text: "remember concentration".to_owned(),
            },
        };
        assert_eq!(
            feed_line(&entry, &[], None),
            "Day 0 01:00:00  Hint: remember concentration"
        );
    }

    #[test]
    fn every_entity_kind_has_a_label() {
        for kind in [
            EntityKind::Pc,
            EntityKind::Companion,
            EntityKind::Summon,
            EntityKind::Familiar,
            EntityKind::Npc,
            EntityKind::Monster,
            EntityKind::Note,
            EntityKind::Handout,
        ] {
            assert!(!kind_label(kind).is_empty());
        }
    }

    #[test]
    fn inventory_states_have_form_labels() {
        assert_eq!(item_state_label(ItemState::Carried), "carried");
        assert_eq!(item_state_label(ItemState::Equipped), "equipped");
        assert_eq!(item_state_label(ItemState::BothHands), "both hands");
        assert_eq!(item_state_label(ItemState::Stowed), "stowed");
    }

    #[test]
    fn derived_bonuses_are_signed_and_unknown_ones_stay_blank() {
        let key = StatKey::parse("ability_mod.dex").expect("the key parses");
        let value = DerivedValueDto {
            computed: Some(2),
            override_value: None,
            effective: Some(OverrideValue::Int(2)),
            breakdown: Vec::new(),
            hint: None,
        };
        let sheet = SheetViewDto {
            entity: EntityId::new(),
            rev: 1,
            sheet: DerivedSheetDto {
                values: BTreeMap::from([(key, value)]),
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
        };

        assert_eq!(stat_bonus(&sheet, "ability_mod.dex"), "+2");
        assert_eq!(stat_bonus(&sheet, "ability_mod.str"), "-");
        assert_eq!(stat_hint(&sheet, "ability_mod.dex"), None);
    }

    #[test]
    fn signed_bonuses_keep_their_sign_including_zero() {
        assert_eq!(signed(6), "+6");
        assert_eq!(signed(0), "+0");
        assert_eq!(signed(-1), "-1");
    }

    fn roll(count: i32, sides: i32) -> DiceExpr {
        DiceExpr::Roll {
            count,
            sides,
            keep: None,
        }
    }

    fn constant(value: i32) -> DiceExpr {
        DiceExpr::Const { value }
    }

    fn add(lhs: DiceExpr, rhs: DiceExpr) -> DiceExpr {
        DiceExpr::Add {
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        }
    }

    fn sub(lhs: DiceExpr, rhs: DiceExpr) -> DiceExpr {
        DiceExpr::Sub {
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        }
    }

    fn mul(lhs: DiceExpr, rhs: DiceExpr) -> DiceExpr {
        DiceExpr::Mul {
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        }
    }

    #[test]
    fn dice_expr_covers_constants_pools_and_keep_rules() {
        assert_eq!(dice_expr(&constant(3)), "3");
        assert_eq!(dice_expr(&constant(-1)), "-1");
        assert_eq!(dice_expr(&roll(1, 8)), "1d8");
        assert_eq!(
            dice_expr(&DiceExpr::Roll {
                count: 4,
                sides: 6,
                keep: Some(Keep::Highest { count: 3 }),
            }),
            "4d6kh3"
        );
        assert_eq!(
            dice_expr(&DiceExpr::Roll {
                count: 2,
                sides: 20,
                keep: Some(Keep::Lowest { count: 1 }),
            }),
            "2d20kl1"
        );
    }

    #[test]
    fn dice_expr_covers_arithmetic_and_parenthesizes_nested_terms() {
        assert_eq!(dice_expr(&add(roll(1, 8), constant(3))), "1d8+3");
        assert_eq!(dice_expr(&sub(roll(1, 8), constant(1))), "1d8-1");
        assert_eq!(dice_expr(&mul(constant(2), roll(1, 4))), "2*1d4");
        assert_eq!(
            dice_expr(&add(mul(constant(2), roll(1, 4)), constant(3))),
            "2*1d4+3"
        );
        assert_eq!(
            dice_expr(&mul(constant(3), sub(constant(2), constant(1)))),
            "3*(2-1)"
        );
        assert_eq!(
            dice_expr(&sub(roll(1, 20), add(constant(1), constant(2)))),
            "1d20-(1+2)"
        );
        assert_eq!(
            dice_expr(&add(sub(constant(4), constant(2)), constant(1))),
            "4-2+1"
        );
    }

    #[test]
    fn a_changed_maximum_counts_and_says_why() {
        let mut stats: StatblockViewDto = serde_json::from_value(serde_json::json!({
            "hp": { "max": 28, "current": 10, "temp": 0 },
            "exhaustion": 4,
            "inspiration": false,
        }))
        .expect("the view parses");
        assert_eq!(hit_points(&stats).map(|hp| hp.max), Some(28));
        assert_eq!(changed_maximum(&stats, None), None);

        stats.hp_maximum = Some(14);
        let sheet: SheetViewDto = serde_json::from_value(serde_json::json!({
            "entity": EntityId::new(),
            "rev": 1,
            "sheet": {
                "values": { "hp.max": {
                    "computed": 14,
                    "effective": 14,
                    "breakdown": [
                        { "source": { "type": "base" }, "label": "Base", "op": "set", "value": 28 },
                        { "source": { "type": "base" }, "label": "Exhaustion", "op": "add", "value": -14 },
                    ],
                } },
                "resources": {},
                "slots": { "spell": {} },
                "hit_dice": {},
                "warnings": [],
                "attacks": [],
            },
        }))
        .expect("the sheet parses");

        assert_eq!(hit_points(&stats).map(|hp| hp.max), Some(14));
        assert_eq!(
            changed_maximum(&stats, Some(&sheet)).as_deref(),
            Some("Maximum 14 instead of 28: Exhaustion")
        );
        assert_eq!(
            changed_maximum(&stats, None).as_deref(),
            Some("Maximum 14 instead of 28")
        );
    }

    #[test]
    fn every_level_of_exhaustion_says_what_it_does() {
        assert_eq!(exhaustion_text(0), None);
        assert_eq!(exhaustion_text(1), Some("Disadvantage on checks"));
        let texts: Vec<_> = (1..=6).filter_map(exhaustion_text).collect();
        assert!(texts.windows(2).all(|pair| pair[0] != pair[1]));
        assert_eq!(texts.len(), 6);
    }

    #[test]
    fn dice_expr_wraps_advantage_and_disadvantage() {
        assert_eq!(
            dice_expr(&DiceExpr::Advantage {
                inner: Box::new(roll(1, 20)),
            }),
            "adv(1d20)"
        );
        assert_eq!(
            dice_expr(&DiceExpr::Disadvantage {
                inner: Box::new(add(roll(1, 20), constant(5))),
            }),
            "dis(1d20+5)"
        );
        assert_eq!(
            dice_expr(&add(
                DiceExpr::Advantage {
                    inner: Box::new(roll(1, 20)),
                },
                constant(2),
            )),
            "adv(1d20)+2"
        );
    }

    #[test]
    fn only_references_expose_a_content_id() {
        let id = RefId::parse("srd2014:item/longsword").expect("a literal reference");
        let reference = InventoryItem::Ref(ContentRef {
            id: id.clone(),
            name: "Longsword".to_owned(),
        });
        let inline = InventoryItem::Inline(InlineItem {
            name: "Rope".to_owned(),
            description: String::new(),
            kind: ItemKind::Gear,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::default(),
        });

        assert_eq!(item_reference(&reference), Some(id));
        assert_eq!(item_reference(&inline), None);
    }

    fn spell(name: &str, level: Option<u8>) -> SpellEntry {
        SpellEntry {
            id: localtt_core::types::SpellEntryId::new(),
            name: name.to_owned(),
            reference: None,
            level,
            prepared: true,
        }
    }

    #[test]
    fn spell_levels_use_cantrips_and_ordinals() {
        assert_eq!(spell_level_label(None), "Unleveled");
        assert_eq!(spell_level_label(Some(0)), "Cantrips");
        assert_eq!(spell_level_label(Some(1)), "1st");
        assert_eq!(spell_level_label(Some(2)), "2nd");
        assert_eq!(spell_level_label(Some(3)), "3rd");
        assert_eq!(spell_level_label(Some(4)), "4th");
        assert_eq!(spell_level_label(Some(11)), "11th");
        assert_eq!(spell_level_label(Some(12)), "12th");
        assert_eq!(spell_level_label(Some(13)), "13th");
        assert_eq!(spell_level_label(Some(21)), "21st");
        assert_eq!(spell_level_label(Some(22)), "22nd");
        assert_eq!(spell_level_label(Some(23)), "23rd");
    }

    #[test]
    fn spell_groups_order_cantrips_levels_then_unleveled() {
        let spells = vec![
            spell("Unknown", None),
            spell("Fireball", Some(3)),
            spell("Spark", Some(0)),
            spell("Shield", Some(1)),
        ];

        let groups = spell_groups(&spells);

        let labels: Vec<&str> = groups.iter().map(|(_, label, _)| label.as_str()).collect();
        assert_eq!(labels, ["Cantrips", "1st", "3rd", "Unleveled"]);
        assert_eq!(groups[2].2[0].name, "Fireball");
        assert_eq!(groups[0].2[0].name, "Spark");
    }

    #[test]
    fn protocol_notice_warns_only_on_a_mismatch() {
        assert_eq!(protocol_notice(PROTOCOL_VERSION), None);
        assert!(
            protocol_notice(PROTOCOL_VERSION + 1)
                .expect("a newer server warns")
                .contains("protocol version 2")
        );
        assert!(
            protocol_notice(0)
                .expect("a server without the field warns")
                .contains("unknown protocol version")
        );
    }

    #[test]
    fn the_sheet_head_names_what_is_filled_in() {
        let stats: StatblockViewDto = serde_json::from_value(serde_json::json!({
            "levels": [
                { "id": EntityId::new(), "class": "Wizard", "level": 5, "subclass": "Evocation" },
                { "id": EntityId::new(), "class": "Fighter", "level": 2 },
            ],
            "identity": { "race": "High Elf", "alignment": " " },
            "size": "medium",
            "cr": "1/4",
            "proficiencies": { "tools": "", "languages": "Common, Elvish" },
            "speed": { "walk_ft": 30, "fly_ft": 60, "swim_ft": 20, "hover": true },
            "exhaustion": 0,
            "inspiration": false,
        }))
        .expect("the statblock parses");

        assert_eq!(
            written(identity_lines(&stats)),
            [
                (
                    "Class and level",
                    "Wizard (Evocation) 5 / Fighter 2".to_owned()
                ),
                ("Race", "High Elf".to_owned()),
                ("Size", "Medium".to_owned()),
                ("Challenge", "1/4".to_owned()),
            ]
        );
        assert_eq!(
            written(trait_lines(&stats)),
            [
                ("Languages", "Common, Elvish".to_owned()),
                ("Other speeds", "fly 60 ft (hover), swim 20 ft".to_owned()),
            ]
        );
    }

    #[test]
    fn the_sheet_says_what_protects_and_where_it_comes_from() {
        let stats: StatblockViewDto = serde_json::from_value(serde_json::json!({
            "defences": { "resistances": "fire", "conditions": "poisoned" },
            "exhaustion": 0,
            "inspiration": false,
        }))
        .expect("the statblock parses");
        let line = |kind, text: &str, label: Option<&str>| DerivedDefenceDto {
            kind,
            text: text.to_owned(),
            label: label.map(str::to_owned),
        };
        let mut sheet: DerivedSheetDto = serde_json::from_value(serde_json::json!({
            "values": {},
            "resources": {},
            "slots": { "spell": {}, "pact": null },
            "hit_dice": {},
            "warnings": [],
        }))
        .expect("the sheet parses");
        sheet.defences = vec![
            line(DefenceKind::Resistance, "fire", None),
            line(DefenceKind::Resistance, "cold", Some("Ring of Warmth")),
        ];

        assert_eq!(
            written(defence_lines(&stats, None)),
            [
                ("Damage resistances", "fire".to_owned()),
                ("Condition immunities", "poisoned".to_owned()),
            ]
        );
        assert_eq!(
            written(defence_lines(&stats, Some(&sheet))),
            [(
                "Damage resistances",
                "fire; cold (Ring of Warmth)".to_owned()
            )]
        );
    }

    #[test]
    fn the_story_leaves_out_empty_boxes() {
        let biography = Biography {
            bonds: "The library".to_owned(),
            eyes: "Green".to_owned(),
            ..Biography::default()
        };
        assert_eq!(
            written(story_lines(&biography)),
            [
                ("Bonds", "The library".to_owned()),
                ("Eyes", "Green".to_owned()),
            ]
        );
    }

    #[test]
    fn stats_read_like_the_sheet() {
        let label = |key: &str| stat_label(&StatKey::parse(key).expect("the key parses"));
        assert_eq!(label("save.dex"), "DEX save");
        assert_eq!(label("ability_mod.str"), "STR check");
        assert_eq!(label("skill.sleight_of_hand"), "Sleight of Hand");
        assert_eq!(label("attack.melee"), "melee attack");
        assert_eq!(label("damage.slashing"), "slashing damage");
        assert_eq!(label("damage.roll"), "damage");
        assert_eq!(label("healing"), "healing");
        assert_eq!(label("temp_hp"), "temporary hit points");
        assert_eq!(label("affected_hp"), "hit points of creatures");
        assert_eq!(label("initiative"), "initiative");
    }

    #[test]
    fn a_roll_slip_shows_every_die() {
        let die = |value, kept| serde_json::json!({ "value": value, "kept": kept });
        let roll: Roll = serde_json::from_value(serde_json::json!({
            "id": EntityId::new(),
            "roller": EntityId::new(),
            "ts": 0,
            "expr": { "type": "const", "value": 0 },
            "result": {
                "terms": [
                    { "dice": [die(20, true), die(7, false)], "total": 20 },
                    { "dice": [], "total": 5 },
                    { "dice": [die(3, true)], "total": 3, "source": "Bless" },
                ],
                "total": 28,
            },
            "context": { "kind": "attack", "stat": "attack.melee" },
            "audience": "public",
        }))
        .expect("the roll parses");

        let slip = roll_slip("Longsword".to_owned(), &roll);

        assert_eq!(slip.total, 28);
        assert_eq!(slip.detail, "[20] (7 dropped) +5 [3] Bless, natural 20");
    }

    #[test]
    fn an_overridden_check_keeps_its_computed_value() {
        let mut value = DerivedValueDto {
            computed: Some(2),
            override_value: None,
            effective: Some(OverrideValue::Int(2)),
            breakdown: serde_json::from_value(serde_json::json!([
                { "source": { "type": "base" }, "label": "Base", "op": "set", "value": 2 },
                {
                    "source": { "type": "base" },
                    "label": "Plate (noisy)",
                    "op": "disadvantage",
                    "value": null,
                },
            ]))
            .expect("the contributions parse"),
            hint: Some(RollHintDto::Disadvantage),
        };
        assert_eq!(
            CheckValue::from(&value),
            CheckValue {
                effective: "+2".to_owned(),
                computed: None,
                hint: Some(StatHint {
                    text: "dis.",
                    reason: "disadvantage (Plate (noisy))".to_owned(),
                }),
            }
        );

        value.override_value = Some(OverrideValue::Int(-1));
        value.effective = Some(OverrideValue::Int(-1));
        let shown = CheckValue::from(&value);
        assert_eq!(
            (shown.effective.as_str(), shown.computed.as_deref()),
            ("-1", Some("+2"))
        );
    }

    #[test]
    fn an_item_says_what_the_rules_hold_against_it() {
        let (mail, ring) = (InventoryEntryId::new(), InventoryEntryId::new());
        let warning = |code: &str, id: InventoryEntryId| {
            serde_json::json!({
                "code": code,
                "message": "",
                "entity": null,
                "element": { "type": "item", "id": id },
            })
        };
        let sheet: SheetViewDto = serde_json::from_value(serde_json::json!({
            "entity": EntityId::new(),
            "rev": 1,
            "sheet": {
                "values": {},
                "resources": {},
                "slots": { "spell": {}, "pact": null },
                "hit_dice": {},
                "warnings": [
                    warning("armor_proficiency", mail),
                    warning("strength_requirement", mail),
                    warning("not_attuned", ring),
                    warning("zero_quantity", ring),
                ],
                "attacks": [],
            },
        }))
        .expect("the sheet parses");

        assert_eq!(
            item_problems(&sheet, mail),
            ["not proficient", "not strong enough"]
        );
        assert_eq!(item_problems(&sheet, ring), ["not attuned"]);
        assert!(item_problems(&sheet, InventoryEntryId::new()).is_empty());
    }

    #[test]
    fn a_credit_leaves_out_what_is_not_known() {
        assert_eq!(credit("House rules", ""), "House rules");
        assert_eq!(credit("SRD", "CC-BY-4.0"), "SRD / CC-BY-4.0");
    }

    #[test]
    fn only_hits_from_a_pack_name_their_source() {
        let id = |raw| RefId::parse(raw).expect("a literal id");

        assert_eq!(hit_label("Ring", &id("srd2014:item/ring")), "Ring");
        assert_eq!(
            hit_label("Ring", &id("pack.home:item/ring")),
            "Ring (pack.home)"
        );
    }
}
