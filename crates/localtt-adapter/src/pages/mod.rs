//! The pages of a character: a sheet of our own to read and to print.
//!
//! They show the values that count, so an override instead of the computed one.
//! The first page has a narrow column with abilities and skills beside what a
//! fight needs. Everything after that flows through the columns.

mod canvas;
mod flow;
mod labels;

use std::collections::{BTreeMap, BTreeSet};

use canvas::{Area, Fonts, Ink, Mark, PAGE, Style, draw};
use flow::{
    ASIDE,
    BODY,
    BOTTOM,
    Cell,
    Flow,
    GUTTER,
    HEADING,
    LABEL,
    MARGIN,
    STRONG,
    Text,
    fitted,
    line_height,
};
use krilla::{
    Document,
    embed::{AssociationKind, EmbeddedFile, MimeType},
    metadata::{DateTime, Metadata},
};
use localtt_core::types::{
    AttackKind,
    Biography,
    DefenceKind,
    FeatureCategory,
    Formula,
    Hp,
    InventoryEntry,
    InventoryItem,
    KnownStat,
    OverrideValue,
    RefId,
    Resource,
    ResourceKind,
    Skill,
    SkillProficiency,
    SpellEntry,
    StatKey,
    StatblockBody,
    StatblockEntity,
    UnixTime,
};
use localtt_engine::{
    content::{ContentData, ContentFault, ReferenceSource, SpellData},
    rules::{DerivedAttack, DerivedDefence, DerivedSheet, RollHint, WeaponProficiency},
};

/// The width of the column with abilities and skills.
const SIDE_WIDTH: f32 = 164.0;
/// The most boxes to tick that one tracker gets.
const MAX_BOXES: i32 = 20;

/// What the pages show.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Printed<'a> {
    /// The character.
    pub(crate) character: &'a StatblockEntity,
    /// Its values.
    pub(crate) sheet: &'a DerivedSheet,
    /// What is known about its spells.
    pub(crate) spells: &'a BTreeMap<RefId, SpellData>,
    /// When the file was written.
    pub(crate) saved_at: UnixTime,
}

/// A file inside the PDF.
#[derive(Clone, Debug)]
pub(crate) struct Attachment {
    /// Its name.
    pub(crate) name: &'static str,
    /// JSON.
    pub(crate) data: Vec<u8>,
}

/// Looks up the spells of `character`. Spells without an entry are missing.
pub(crate) fn known_spells(
    character: &StatblockEntity,
    reference: &dyn ReferenceSource,
) -> Result<BTreeMap<RefId, SpellData>, ContentFault> {
    let blocks = character.body.spellcasting.iter();
    let ids: BTreeSet<&RefId> = blocks
        .flat_map(|block| &block.spells)
        .filter_map(|spell| spell.reference.as_ref())
        .collect();
    let mut spells = BTreeMap::new();
    for id in ids {
        if let Some(entry) = reference.get(id)?
            && let ContentData::Spell(spell) = entry.data
        {
            spells.insert(id.clone(), spell);
        }
    }
    Ok(spells)
}

/// Writes the pages as a PDF with `attachment` inside.
pub(crate) fn write(printed: &Printed<'_>, attachment: Attachment) -> Vec<u8> {
    let name = &printed.character.name;
    let fonts = Fonts::load();
    let mut document = Document::new();
    let mut metadata = Metadata::new()
        .title(name.clone())
        .language("en".to_owned())
        .producer("localtt".to_owned());
    let (year, month, day) = labels::date(printed.saved_at);
    if let Ok(year) = u16::try_from(year) {
        metadata = metadata.creation_date(DateTime::new(year).month(month).day(day));
    }
    document.set_metadata(metadata);
    draw(&mut document, &fonts, &lay_out(printed, &fonts));
    document
        .embed_file(EmbeddedFile {
            path: attachment.name.to_owned(),
            mime_type: MimeType::new("application/json"),
            description: Some("The character, to open it in localtt again".to_owned()),
            association_kind: AssociationKind::Source,
            data: attachment.data.into(),
            modification_date: None,
            compress: Some(true),
            location: None,
        })
        .expect("no other file has this name");
    document
        .finish()
        .expect("nothing on the pages is limited by a PDF standard")
}

/// Places everything on pages.
fn lay_out(printed: &Printed<'_>, fonts: &Fonts) -> Vec<Vec<Mark>> {
    let mut first_page = Vec::new();
    let top = header(printed.character, fonts, &mut first_page) + 8.0;
    let side = Area {
        left: MARGIN,
        top,
        width: SIDE_WIDTH,
        height: BOTTOM - top,
    };
    let main = Area {
        left: side.right() + GUTTER,
        width: PAGE.0 - 2.0 * MARGIN - SIDE_WIDTH - GUTTER,
        ..side
    };
    let mut flow = Flow::new(fonts, first_page, [side, main]);
    abilities(&mut flow, printed);
    skills(&mut flow, printed);
    let training = training(printed);
    let beside = flow.fits(training_height(&flow, &training));
    if beside {
        lines(&mut flow, TRAINING, &training);
    }
    flow.next_column();
    vitals(&mut flow, printed);
    attacks(&mut flow, printed);
    statuses(&mut flow, printed);
    resources(&mut flow, printed);
    if !beside {
        lines(&mut flow, TRAINING, &training);
    }
    features(&mut flow, printed);
    equipment(&mut flow, printed);
    spells(&mut flow, printed);
    story(&mut flow, printed);
    let mut pages = flow.into_pages();
    footers(printed, fonts, &mut pages);
    pages
}

/// The name and origins across the page. Gives where they end.
fn header(character: &StatblockEntity, fonts: &Fonts, marks: &mut Vec<Mark>) -> f32 {
    let width = PAGE.0 - 2.0 * MARGIN;
    let sizes = [28.0, 24.0, 20.0, 16.0];
    let style = |size| Style { size, ..HEADING };
    let size = sizes
        .into_iter()
        .find(|size| fonts.width(style(*size), &character.name) <= width)
        .unwrap_or(16.0);
    let mut y = MARGIN - 6.0;
    fitted(fonts, style(size), &character.name, width).write((MARGIN, y), marks);
    y += line_height(style(size));
    marks.push(Mark::Rule {
        from: (MARGIN, y),
        width,
        ink: Ink::Gold,
    });
    y += 5.0;

    // The class takes two of the four places in a row.
    let place = width / 4.0;
    let mut used = 0.0;
    for (index, (label, text)) in origins(&character.body).into_iter().enumerate() {
        let wide = if index == 0 { 2.0 } else { 1.0 };
        if used + wide > 4.0 {
            used = 0.0;
            y += line_height(BODY) + line_height(LABEL) + 3.0;
        }
        let left = MARGIN + used * place;
        let room = wide * place - 8.0;
        fitted(fonts, STRONG, &text, room).write((left, y), marks);
        let below = y + line_height(STRONG) - 1.0;
        fitted(fonts, LABEL, label, room).write((left, below), marks);
        used += wide;
    }
    y + line_height(BODY) + line_height(LABEL)
}

/// The boxes at the top of a sheet that say what somebody is.
fn origins(body: &StatblockBody) -> Vec<(&'static str, String)> {
    let identity = &body.identity;
    let named = |origin: &Option<_>| origin.as_ref().map(labels::name_of).map(str::to_owned);
    let mut origins = vec![("Class and level", labels::classes(&body.levels))];
    origins.extend(filled([
        ("Race", named(&identity.race)),
        ("Background", named(&identity.background)),
        ("Alignment", Some(identity.alignment.clone())),
        (
            "Experience",
            identity.experience.map(|points| points.to_string()),
        ),
        ("Size", Some(labels::size(body.size).to_owned())),
    ]));
    origins
}

/// The entries that have a text.
fn filled<const N: usize>(
    entries: [(&'static str, Option<String>); N],
) -> impl Iterator<Item = (&'static str, String)> {
    entries.into_iter().filter_map(|(label, text)| {
        let text = text?;
        let text = text.trim();
        (!text.is_empty()).then(|| (label, text.to_owned()))
    })
}

/// The value that counts for a stat, as written on a sheet.
fn value(sheet: &DerivedSheet, stat: KnownStat) -> String {
    let value = sheet.values.get(&StatKey::Known(stat));
    match value.and_then(|value| value.effective.as_ref()) {
        Some(OverrideValue::Int(value)) => value.to_string(),
        Some(OverrideValue::Bool(true)) => "yes".to_owned(),
        Some(OverrideValue::Bool(false)) => "no".to_owned(),
        Some(OverrideValue::Text(text)) => text.clone(),
        None => "-".to_owned(),
    }
}

/// The same for a stat that is added to a roll.
fn bonus(sheet: &DerivedSheet, stat: KnownStat) -> String {
    let text = value(sheet, stat);
    text.parse::<i32>().map_or(text, labels::signed)
}

/// What is left of the hit points, with the written maximum where another one
/// counts at the moment.
fn hit_points(hp: Hp, sheet: &DerivedSheet) -> String {
    let written = hp.max.to_string();
    let maximum = value(sheet, KnownStat::HpMax);
    if maximum == written {
        format!("{} / {written}", hp.current)
    } else {
        format!("{} / {maximum} ({written})", hp.current)
    }
}

/// Advantage or disadvantage on a stat.
fn hint(sheet: &DerivedSheet, stat: KnownStat) -> Option<RollHint> {
    sheet.values.get(&StatKey::Known(stat))?.hint
}

fn abilities(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    const ROW: f32 = 27.0;
    /// Where the columns end, seen from the right.
    const SCORE: f32 = 74.0;
    const MODIFIER: f32 = 42.0;

    flow.heading("Abilities");
    let aside = |text: &'static str, left: f32| (LABEL, text.to_owned(), left);
    flow.custom(line_height(LABEL), |fonts, area, marks| {
        for (style, text, left) in [
            aside("Score", SCORE),
            aside("Check", MODIFIER),
            aside("Save", 0.0),
        ] {
            right_aligned(fonts, style, &text, (area.right() - left, area.top), marks);
        }
    });
    let sheet = printed.sheet;
    let saves = &printed.character.body.proficiencies.saves;
    for ability in labels::ABILITIES {
        let score = value(sheet, KnownStat::AbilityScore(ability));
        let modifier = bonus(sheet, KnownStat::AbilityModifier(ability));
        let save = bonus(sheet, KnownStat::Save(ability));
        let proficient = saves.contains(&ability);
        let hint = labels::hint(hint(sheet, KnownStat::Save(ability)));
        flow.custom(ROW, |fonts, area, marks| {
            let large = Style {
                size: 14.0,
                ..STRONG
            };
            let name = Style {
                size: 11.0,
                ..HEADING
            };
            let middle = area.top + 4.0;
            fitted(fonts, name, labels::ability(ability), 80.0)
                .write((area.left, middle + 2.0), marks);
            let right = area.right();
            for (style, text, left, down) in [
                (BODY, &score, SCORE, 3.5),
                (large, &modifier, MODIFIER, 0.0),
                (BODY, &save, 0.0, 3.5),
            ] {
                right_aligned(fonts, style, text, (right - left, middle + down), marks);
            }
            if let Some(hint) = hint {
                right_aligned(fonts, LABEL, hint, (right, middle + 14.0), marks);
            }
            marks.push(Mark::Dot {
                center: (right - 24.0, middle + 9.8),
                radius: 2.4,
                filled: proficient,
            });
        });
    }
}

fn skills(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    flow.heading("Skills");
    let sheet = printed.sheet;
    let trained = &printed.character.body.proficiencies.skills;
    for (skill, name, ability) in labels::SKILLS {
        let bonus = bonus(sheet, KnownStat::Skill(skill));
        let hint = labels::hint(hint(sheet, KnownStat::Skill(skill)));
        let training = trained.get(&skill);
        flow.custom(line_height(BODY) + 1.2, |fonts, area, marks| {
            let center = (area.left + 5.0, area.top + BODY.size * 0.68);
            marks.push(Mark::Dot {
                center,
                radius: 2.4,
                filled: training.is_some(),
            });
            if training == Some(&SkillProficiency::Expertise) {
                marks.push(Mark::Dot {
                    center,
                    radius: 4.2,
                    filled: false,
                });
            }
            let left = area.left + 13.0;
            // Small text shares the baseline of the name.
            let small = area.top + BODY.size - LABEL.size;
            fitted(fonts, BODY, name, area.width).write((left, area.top), marks);
            let left = left + fonts.width(BODY, name) + 4.0;
            fitted(fonts, LABEL, ability, area.width).write((left, small), marks);
            right_aligned(fonts, STRONG, &bonus, (area.right(), area.top), marks);
            if let Some(hint) = hint {
                right_aligned(fonts, LABEL, hint, (area.right() - 20.0, small), marks);
            }
        });
    }
}

/// Writes one line that ends at `at`.
fn right_aligned(fonts: &Fonts, style: Style, text: &str, at: (f32, f32), marks: &mut Vec<Mark>) {
    let left = at.0 - fonts.width(style, text);
    fitted(fonts, style, text, f32::INFINITY).write((left, at.1), marks);
}

const TRAINING: &str = "Proficiencies";

fn training(printed: &Printed<'_>) -> Vec<(&'static str, String)> {
    let body = &printed.character.body;
    let training = &body.proficiencies;
    let mut lines: Vec<_> = filled([
        ("Armor", Some(training.armor.clone())),
        ("Weapons", Some(training.weapons.clone())),
        ("Tools", Some(training.tools.clone())),
        ("Languages", Some(training.languages.clone())),
        ("Senses", Some(body.senses.clone())),
        ("Other speeds", Some(labels::other_speeds(&body.speed))),
    ])
    .collect();
    let defences = &printed.sheet.defences;
    lines.extend(filled(
        DefenceKind::EVERY.map(|kind| (kind.label(), Some(defence_texts(defences, kind)))),
    ));
    lines
}

/// What the sheet has of one kind, with where it comes from.
fn defence_texts(defences: &[DerivedDefence], kind: DefenceKind) -> String {
    let lines = defences.iter().filter(|line| line.kind == kind);
    let texts = lines.map(|line| match &line.label {
        Some(label) => format!("{} ({label})", line.text),
        None => line.text.clone(),
    });
    texts.collect::<Vec<_>>().join("; ")
}

fn training_height(flow: &Flow<'_>, training: &[(&'static str, String)]) -> f32 {
    let heading = 2.0 * line_height(HEADING);
    let texts = training.iter();
    heading
        + texts
            .map(|(label, text)| flow.height(&labelled(label, text)) + 2.0)
            .sum::<f32>()
}

fn labelled(label: &str, text: &str) -> Text {
    Text::new()
        .with(STRONG, format!("{label}: "))
        .with(BODY, text)
}

/// A section of labels and texts, which is left out when it is empty.
fn lines(flow: &mut Flow<'_>, title: &str, lines: &[(&'static str, String)]) {
    if lines.is_empty() {
        return;
    }
    flow.heading(title);
    for (label, text) in lines {
        flow.paragraph(&labelled(label, text));
        flow.gap(2.0);
    }
}

fn vitals(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    const LARGE: f32 = 17.0;
    let sheet = printed.sheet;
    let body = &printed.character.body;
    let speed = value(sheet, KnownStat::Speed);
    let speed = speed
        .parse::<i32>()
        .map_or(speed, |feet| format!("{feet} ft"));
    flow.cells(
        &[
            Cell::value("Armor class", value(sheet, KnownStat::Ac)),
            Cell::value("Initiative", bonus(sheet, KnownStat::Initiative)),
            Cell::value("Speed", speed),
            Cell::value(
                "Proficiency bonus",
                bonus(sheet, KnownStat::ProficiencyBonus),
            ),
        ],
        LARGE,
    );
    let perception = KnownStat::PassiveScore(Skill::Perception);
    flow.cells(
        &[
            Cell::value("Hit points", hit_points(body.hp, sheet)),
            Cell::value("Temporary hit points", body.hp.temp.to_string()),
            Cell::value("Passive perception", value(sheet, perception)),
            Cell::value("Exhaustion", body.exhaustion.to_string()),
        ],
        LARGE,
    );
    flow.cells(
        &[
            Cell::dots("Death saves passed", body.death_saves.successes, 3),
            Cell::dots("Death saves failed", body.death_saves.failures, 3),
            Cell::dots("Inspiration", u8::from(body.inspiration), 1),
        ],
        LARGE * 0.8,
    );
    let dice = sheet.hit_dice.iter().map(|(sides, count)| {
        let sides = i32::from(*sides);
        (sides, ResourceKind::HitDie { sides }, *count)
    });
    for (rank, tracker) in trackers(printed, dice.collect(), |kind| match kind {
        ResourceKind::HitDie { sides } => Some(sides),
        _ => None,
    }) {
        tracker.write(flow, &format!("Hit dice, d{rank}"));
    }
}

/// How much of something was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tracker {
    left: i32,
    maximum: Option<i32>,
}

impl Tracker {
    fn of(resource: &Resource, sheet: &DerivedSheet) -> Self {
        let derived = sheet.resources.get(&resource.id);
        let maximum = derived
            .and_then(|derived| derived.max)
            .or(match &resource.max {
                Formula::Const(maximum) => Some(*maximum),
                Formula::Expr(_) => None,
            });
        Self {
            left: resource.current,
            maximum,
        }
    }

    /// One box for each use, or numbers when there are too many.
    fn write(self, flow: &mut Flow<'_>, name: &str) {
        match self.maximum {
            Some(maximum) if (1..=MAX_BOXES).contains(&maximum) => {
                let spent: Vec<bool> = (0..maximum).map(|index| index >= self.left).collect();
                flow.tracker(name, &spent);
            }
            Some(maximum) => flow.row(BODY, name, &format!("{} / {maximum}", self.left)),
            None => flow.row(BODY, name, &self.left.to_string()),
        }
    }
}

/// The stored trackers that have a `rank`, in its order, and a full one for
/// everything the class `granted` that nobody has used yet.
fn trackers(
    printed: &Printed<'_>,
    granted: Vec<(i32, ResourceKind, i32)>,
    rank: impl Fn(ResourceKind) -> Option<i32>,
) -> Vec<(i32, Tracker)> {
    let stored = &printed.character.body.resources;
    let mut trackers: Vec<(i32, Tracker)> = stored
        .iter()
        .filter_map(|resource| {
            let tracker = Tracker::of(resource, printed.sheet);
            Some((rank(resource.kind)?, tracker))
        })
        .collect();
    for (rank, kind, count) in granted {
        if !stored.iter().any(|resource| resource.kind == kind) {
            trackers.push((
                rank,
                Tracker {
                    left: count,
                    maximum: Some(count),
                },
            ));
        }
    }
    trackers.sort_by_key(|(rank, _)| *rank);
    trackers
}

fn attacks(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let written = &printed.character.body.attacks;
    if printed.sheet.attacks.is_empty() && written.is_empty() {
        return;
    }
    flow.heading("Attacks");
    for attack in &printed.sheet.attacks {
        flow.row(STRONG, &attack.name, &labels::signed(attack.attack_bonus));
        flow.paragraph(&Text::new().with(ASIDE, attack_details(attack)));
        flow.gap(2.0);
    }
    for attack in written {
        let bonus = attack.bonus.map(labels::signed).unwrap_or_default();
        flow.row(STRONG, &attack.name, &bonus);
        flow.paragraph(&Text::new().with(ASIDE, attack.damage_text.trim()));
        flow.gap(2.0);
    }
}

/// What a hit does, and what else to know about the attack.
fn attack_details(attack: &DerivedAttack) -> String {
    let damage = |dice| match attack.damage_bonus {
        0 => labels::dice(dice),
        bonus => format!("{}{}", labels::dice(dice), labels::signed(bonus)),
    };
    let kind = attack.damage_type.map_or("", labels::damage);
    let mut details = vec![
        format!("{} {kind}", damage(&attack.damage))
            .trim()
            .to_owned(),
    ];
    if let Some(dice) = &attack.versatile_damage {
        details.push(format!("{} with two hands", damage(dice)));
    }
    if let Some((normal, long)) = attack.range_ft {
        details.push(format!("range {normal}/{long} ft"));
    }
    match attack.proficiency {
        WeaponProficiency::Missing => details.push("not proficient".to_owned()),
        WeaponProficiency::Assumed | WeaponProficiency::Proficient => {}
    }
    details.extend(labels::hint(Some(attack.hint)).map(str::to_owned));
    details.join(", ")
}

fn statuses(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let statuses = &printed.character.body.statuses;
    if statuses.is_empty() {
        return;
    }
    flow.heading("Conditions and effects");
    for status in statuses {
        flow.paragraph(&explained(&status.name, status.text.as_deref()));
        flow.gap(2.0);
    }
}

/// A name, and its text if it has one.
fn explained(name: &str, text: Option<&str>) -> Text {
    let start = Text::new().with(STRONG, name);
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => start.with(STRONG, ". ").with(BODY, text),
        None => start,
    }
}

fn resources(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let resources = printed.character.body.resources.iter();
    let mut others = resources
        .filter(|resource| match resource.kind {
            ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => true,
            ResourceKind::SpellSlot { .. }
            | ResourceKind::PactSlot
            | ResourceKind::HitDie { .. } => false,
        })
        .peekable();
    if others.peek().is_none() {
        return;
    }
    flow.heading("Limited uses");
    for resource in others {
        Tracker::of(resource, printed.sheet).write(flow, &resource.name);
    }
}

fn features(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let features = &printed.character.body.features;
    if features.is_empty() {
        return;
    }
    flow.heading("Features and traits");
    let categories: BTreeSet<FeatureCategory> =
        features.iter().map(|feature| feature.category).collect();
    for category in categories {
        flow.subheading(labels::features(category));
        for feature in features {
            if feature.category == category {
                flow.paragraph(&explained(&feature.name, feature.text.as_deref()));
                flow.gap(1.5);
            }
        }
    }
}

fn equipment(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let body = &printed.character.body;
    flow.heading("Equipment");
    let coins = &body.coins;
    let coins = [
        ("Copper", coins.cp),
        ("Silver", coins.sp),
        ("Electrum", coins.ep),
        ("Gold", coins.gp),
        ("Platinum", coins.pp),
    ];
    flow.cells(
        &coins.map(|(label, count)| Cell::value(label, count.to_string())),
        11.0,
    );
    for entry in &body.inventory {
        flow.paragraph(&item(entry));
        flow.gap(1.5);
    }
}

fn item(entry: &InventoryEntry) -> Text {
    let count = match entry.qty {
        1 => String::new(),
        count => format!("{count} x "),
    };
    let mut text = Text::new()
        .with(BODY, count)
        .with(STRONG, entry.known_name());
    let state = labels::item_state(entry.state);
    let state: Vec<&str> = state
        .into_iter()
        .chain(entry.attuned.then_some("attuned"))
        .collect();
    if !state.is_empty() {
        text = text.with(ASIDE, format!(" ({})", state.join(", ")));
    }
    let look = match (&entry.unidentified, &entry.item) {
        (Some(look), _) => &look.text,
        (None, InventoryItem::Inline(item)) => &item.description,
        (None, InventoryItem::Ref(_)) => "",
    };
    for (style, more) in [(BODY, entry.notes.as_str()), (ASIDE, look)] {
        let more = more.trim();
        if !more.is_empty() {
            text = text.with(style, format!(" {more}"));
        }
    }
    text
}

fn spells(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let slots = &printed.sheet.slots;
    let granted = slots.spell.iter().map(|(level, count)| {
        let level = i32::from(*level);
        (level, ResourceKind::SpellSlot { level }, *count)
    });
    let pact = slots
        .pact
        .map(|pact| (i32::MAX, ResourceKind::PactSlot, pact.count));
    let slots = trackers(printed, granted.chain(pact).collect(), |kind| match kind {
        ResourceKind::SpellSlot { level } => Some(level),
        ResourceKind::PactSlot => Some(i32::MAX),
        _ => None,
    });
    let blocks = &printed.character.body.spellcasting;
    if blocks.is_empty() && slots.is_empty() {
        return;
    }
    flow.next_part();
    flow.heading("Spells");
    if let Some(block) = blocks.first() {
        flow.cells(
            &[
                Cell::value("Spellcasting ability", labels::ability(block.ability)),
                Cell::value("Spell save DC", value(printed.sheet, KnownStat::SpellDc)),
                Cell::value(
                    "Spell attack",
                    bonus(printed.sheet, KnownStat::Attack(AttackKind::Spell)),
                ),
            ],
            13.0,
        );
    }
    for (rank, tracker) in slots {
        let name = match (rank, printed.sheet.slots.pact) {
            (i32::MAX, Some(pact)) => format!("Pact slots, level {}", pact.level),
            (i32::MAX, None) => "Pact slots".to_owned(),
            (level, _) => format!("Slots, level {level}"),
        };
        tracker.write(flow, &name);
    }
    let listed = blocks.iter().any(|block| !block.spells.is_empty());
    if listed {
        flow.gap(3.0);
        let legend = "A filled circle is a prepared spell. C needs concentration, R is a ritual.";
        flow.paragraph(&Text::new().with(LABEL, legend));
    }
    for block in blocks {
        if let [_, _, ..] = blocks.as_slice() {
            let source = labels::name_of(&block.source);
            let ability = labels::ability(block.ability);
            flow.heading(&format!("{source} ({ability})"));
        }
        let mut levels: Vec<Option<u8>> = block.spells.iter().map(|spell| spell.level).collect();
        // Spells without a level come last.
        levels.sort_unstable_by_key(|level| level.unwrap_or(u8::MAX));
        levels.dedup();
        for level in levels {
            flow.subheading(&labels::spell_level(level));
            for spell in block.spells.iter().filter(|spell| spell.level == level) {
                write_spell(flow, printed, spell);
            }
        }
    }
}

fn write_spell(flow: &mut Flow<'_>, printed: &Printed<'_>, spell: &SpellEntry) {
    let known = spell
        .reference
        .as_ref()
        .and_then(|id| printed.spells.get(id));
    let marks: Vec<&str> = known.map_or_else(Vec::new, |known| {
        let concentration = known.concentration.then_some("C");
        let ritual = known.ritual.then_some("R");
        concentration.into_iter().chain(ritual).collect()
    });
    let mut text = Text::new().with(BODY, spell.name.trim());
    if !marks.is_empty() {
        text = text.with(ASIDE, format!("  {}", marks.join(", ")));
    }
    // A cantrip needs no preparation.
    if spell.level == Some(0) {
        flow.indented(12.0, &text);
    } else {
        flow.dotted(spell.prepared, &text);
    }
}

fn story(flow: &mut Flow<'_>, printed: &Printed<'_>) {
    let body = &printed.character.body;
    let Biography {
        personality,
        ideals,
        bonds,
        flaws,
        age,
        height,
        weight,
        eyes,
        skin,
        hair,
        appearance,
        backstory,
        allies,
        faction,
        treasure,
    } = body.biography.clone();
    let looks: Vec<String> = filled([
        ("Age", Some(age)),
        ("Height", Some(height)),
        ("Weight", Some(weight)),
        ("Eyes", Some(eyes)),
        ("Skin", Some(skin)),
        ("Hair", Some(hair)),
    ])
    .map(|(label, text)| format!("{label} {text}"))
    .collect();
    let about: Vec<(&'static str, String)> = filled([
        ("Personality traits", Some(personality)),
        ("Ideals", Some(ideals)),
        ("Bonds", Some(bonds)),
        ("Flaws", Some(flaws)),
        ("Looks", Some(looks.join(", "))),
        ("Appearance", Some(appearance)),
        ("Backstory", Some(backstory)),
        ("Allies and organizations", Some(allies)),
        ("Faction", Some(faction)),
        ("Treasure", Some(treasure)),
    ])
    .collect();
    lines(flow, "Character", &about);
    let notes = body.notes.trim();
    if !notes.is_empty() {
        flow.heading("Notes");
        flow.paragraph(&Text::new().with(BODY, notes));
    }
}

/// The name, the date and the number at the bottom of every page.
fn footers(printed: &Printed<'_>, fonts: &Fonts, pages: &mut [Vec<Mark>]) {
    const KEEP: &str = "This file holds the whole character for localtt. Keep the original: \
                        a printed or converted copy has only the pages.";
    let (year, month, day) = labels::date(printed.saved_at);
    let name = &printed.character.name;
    let saved = format!("{name}, saved on {year:04}-{month:02}-{day:02}");
    let count = pages.len();
    let width = PAGE.0 - 2.0 * MARGIN;
    let top = BOTTOM + 8.0;
    for (index, marks) in pages.iter_mut().enumerate() {
        let number = format!("{} / {count}", index + 1);
        fitted(fonts, LABEL, &saved, width - 60.0).write((MARGIN, top), marks);
        right_aligned(fonts, LABEL, &number, (MARGIN + width, top), marks);
        if index == 0 {
            let below = top + line_height(LABEL);
            fitted(fonts, LABEL, KEEP, width).write((MARGIN, below), marks);
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            Abilities,
            Ability,
            AttackEntry,
            AttackEntryId,
            CampaignTime,
            ClassLevel,
            ClassLevelId,
            Coins,
            DamageType,
            DiceExpr,
            EntityId,
            EntityKind,
            Ext,
            FeatureEntry,
            FeatureEntryId,
            InlineItem,
            InventoryEntryId,
            ItemKind,
            ItemLook,
            ItemProperties,
            ItemState,
            PlayerId,
            Recharge,
            RefOrText,
            ResourceId,
            SpellEntryId,
            SpellcastingBlock,
            SpellcastingBlockId,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
            WeaponProperties,
        },
    };
    use localtt_engine::{content::EmptyReference, services::detached_sheet};

    use super::*;

    fn aria() -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(14)).hp(38, 31);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn item(name: &str, description: &str, properties: Option<ItemProperties>) -> InventoryItem {
        InventoryItem::Inline(InlineItem {
            name: name.to_owned(),
            description: description.to_owned(),
            kind: ItemKind::Gear,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::default(),
        })
    }

    fn entry(item: InventoryItem, qty: i32, state: ItemState) -> InventoryEntry {
        InventoryEntry {
            id: InventoryEntryId::new(),
            item,
            qty,
            state,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    fn resource(name: &str, kind: ResourceKind, max: i32, current: i32) -> Resource {
        Resource {
            id: ResourceId::new(),
            name: name.to_owned(),
            kind,
            max: Formula::Const(max),
            current,
            recharge: Recharge::Long,
        }
    }

    fn spell(name: &str, level: Option<u8>, prepared: bool) -> SpellEntry {
        SpellEntry {
            id: SpellEntryId::new(),
            name: name.to_owned(),
            reference: RefId::parse(&format!("srd2014:spell/{}", name.to_lowercase())).ok(),
            level,
            prepared,
        }
    }

    fn block(source: &str, ability: Ability, spells: Vec<SpellEntry>) -> SpellcastingBlock {
        SpellcastingBlock {
            id: SpellcastingBlockId::new(),
            source: RefOrText::Text(source.to_owned()),
            ability,
            spells,
        }
    }

    fn pages(character: &StatblockEntity) -> Vec<Vec<Mark>> {
        let sheet = detached_sheet(character, &EmptyReference, CampaignTime::from_seconds(0));
        let bless = SpellData {
            level: 1,
            school: "Enchantment".to_owned(),
            concentration: true,
            ritual: false,
            classes: Vec::new(),
            components: None,
            ..SpellData::default()
        };
        let id = RefId::parse("srd2014:spell/bless").expect("the id is well-formed");
        let printed = Printed {
            character,
            sheet: &sheet.expect("no reference cannot fail"),
            spells: &BTreeMap::from([(id, bless)]),
            saved_at: UnixTime::from_seconds(1_750_000_000),
        };
        lay_out(&printed, &Fonts::load())
    }

    /// Everything written on the pages, one piece of a line after another.
    fn written(pages: &[Vec<Mark>]) -> String {
        let texts = pages.iter().flatten().filter_map(|mark| match mark {
            Mark::Text { text, .. } => Some(text.as_str()),
            Mark::Frame { .. } | Mark::Rule { .. } | Mark::Square { .. } | Mark::Dot { .. } => None,
        });
        texts.collect::<Vec<_>>().join("\n")
    }

    fn assert_written(pages: &[Vec<Mark>], texts: &[&str]) {
        let written = written(pages);
        for text in texts {
            assert!(written.contains(text), "{text:?} is missing in:\n{written}");
        }
    }

    /// The boxes to tick, `true` for a ticked one.
    fn ticked(pages: &[Vec<Mark>]) -> Vec<bool> {
        let squares = pages.iter().flatten().filter_map(|mark| match mark {
            Mark::Square { ticked, .. } => Some(*ticked),
            _ => None,
        });
        squares.collect()
    }

    /// A character with something in every box, most of it long.
    fn veteran() -> StatblockEntity {
        let mut character = aria();
        character.name = "Aria Zoë Þorláksdóttir von und zu Greifenklau-Hohenstein".to_owned();
        let body = &mut character.body;
        let level = |class: &str, subclass: &str, level| ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text(class.to_owned()),
            level,
            subclass: Some(RefOrText::Text(subclass.to_owned())),
            hit_die: Some(8),
            caster: None,
        };
        body.levels = vec![
            level("Cleric", "Life Domain", 5),
            level("Warlock", "The Fiend", 3),
        ];
        body.identity.race = Some(RefOrText::Text("Half-Elf".to_owned()));
        body.identity.background = Some(RefOrText::Text("Acolyte".to_owned()));
        body.identity.alignment = "Neutral Good".to_owned();
        body.identity.experience = Some(34_500);
        body.speed.fly_ft = Some(60);
        body.proficiencies.languages = "Common, Elvish, Celestial".to_owned();
        body.proficiencies.armor = "Light armor, medium armor, shields".to_owned();
        for (skill, _, _) in labels::SKILLS.iter().step_by(4) {
            let skills = &mut body.proficiencies.skills;
            skills.insert(*skill, SkillProficiency::Expertise);
        }
        body.coins = Coins {
            gp: 1_250,
            ..Coins::default()
        };
        let longsword = ItemProperties::Weapon(WeaponProperties {
            category: None,
            damage: Some(DiceExpr::Roll {
                count: 1,
                sides: 8,
                keep: None,
            }),
            damage_type: Some(DamageType::Slashing),
            range_ft: None,
            versatile_damage: Some(DiceExpr::Roll {
                count: 1,
                sides: 10,
                keep: None,
            }),
            tags: Vec::new(),
            bonus: 1,
        });
        let sword = item("Longsword +1", "Hums near undead.", Some(longsword));
        body.inventory = vec![entry(sword, 1, ItemState::Equipped)];
        for number in 1..=30 {
            let name = format!("Curiosity {number}");
            body.inventory
                .push(entry(item(&name, "", None), number, ItemState::Stowed));
        }
        body.attacks = vec![AttackEntry {
            id: AttackEntryId::new(),
            name: "Eldritch Blast".to_owned(),
            bonus: Some(5),
            damage_text: "2 x 1d10 force".to_owned(),
            from_inventory: None,
        }];
        let text = "Heals everybody in reach a little, which takes an action. ".repeat(4);
        for (category, name) in [
            (FeatureCategory::Feat, "War Caster"),
            (FeatureCategory::Class, "Channel Divinity"),
            (FeatureCategory::Class, "Disciple of Life"),
            (FeatureCategory::Race, "Fey Ancestry"),
        ] {
            body.features.push(FeatureEntry {
                id: FeatureEntryId::new(),
                category,
                name: name.to_owned(),
                reference: None,
                text: Some(text.clone()),
                resource_id: None,
                modifiers: Vec::new(),
                ext: Ext::default(),
            });
        }
        body.statuses = vec![Status {
            id: StatusId::new(),
            kind: StatusKind::Condition,
            name: "Poisoned".to_owned(),
            reference: None,
            text: Some("Until somebody finds the antidote.".to_owned()),
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        }];
        let mut raging = body.statuses[0].clone();
        raging.id = StatusId::new();
        raging.name = "Raging".to_owned();
        body.statuses.push(raging);
        body.defences.vulnerabilities = "thunder; cold".to_owned();
        body.resources = vec![
            resource("Channel Divinity", ResourceKind::Feature, 1, 0),
            resource("Healing pool", ResourceKind::Feature, 40, 25),
            resource("Level 1", ResourceKind::SpellSlot { level: 1 }, 4, 3),
            resource("Pact slots", ResourceKind::PactSlot, 2, 2),
        ];
        body.spellcasting = vec![
            block(
                "Cleric",
                Ability::Wisdom,
                vec![
                    spell("Homemade", None, false),
                    spell("Bless", Some(1), true),
                    spell("Light", Some(0), false),
                ],
            ),
            block(
                "Warlock",
                Ability::Charisma,
                vec![spell("Hex", Some(1), true)],
            ),
        ];
        body.biography.age = "29".to_owned();
        body.biography.eyes = "Green".to_owned();
        body.biography.backstory = "She left the temple on a rainy night.\r\n".repeat(150);
        body.notes = "Owes 龍 a favour.".to_owned();
        character
    }

    #[test]
    fn every_box_of_the_sheet_is_printed() {
        let pages = pages(&veteran());

        assert_written(
            &pages,
            &[
                "Cleric (Life Domain) 5 / Warlock (The Fiend) 3",
                "Half-Elf",
                "Acolyte",
                "Neutral Good",
                "34500",
                "31 / 38",
                "Common, Elvish, Celestial",
                "Damage vulnerabilities",
                "thunder; cold",
                "(Raging)",
                "fly 60 ft",
                "Hit dice, d8",
                "Longsword +1",
                "two hands",
                "Eldritch Blast",
                "2 x 1d10 force",
                "Poisoned",
                "Healing pool",
                "25 / 40",
                "Disciple of Life",
                "1250",
                "Hums near undead.",
                "30 x",
                "Spell save DC",
                "Slots, level 1",
                "Cleric (Wisdom)",
                "Warlock (Charisma)",
                "Cantrips",
                "Homemade",
                "Age 29, Eyes Green",
                "Owes ? a favour.",
                "saved on 2025-06-15",
            ],
        );
        let night = written(&pages).matches("rainy night").count();
        assert_eq!(night, 150);
    }

    #[test]
    fn nothing_leaves_the_page_or_the_footer_out() {
        let pages = pages(&veteran());
        let fonts = Fonts::load();
        let count = pages.len();
        for (index, page) in pages.iter().enumerate() {
            assert_written(
                std::slice::from_ref(page),
                &[&format!("{} / {count}", index + 1)],
            );
            for mark in page {
                if let Mark::Text { at, style, text } = mark {
                    let right = at.0 + fonts.width(*style, text);
                    assert!(at.0 >= MARGIN - 0.1 && at.1 < PAGE.1 - 10.0, "{mark:?}");
                    assert!(right <= PAGE.0 - MARGIN + 0.5, "{mark:?}");
                }
            }
        }
    }

    #[test]
    fn a_new_character_has_one_page() {
        assert_eq!(pages(&aria()).len(), 1);
    }

    #[test]
    fn an_override_is_printed_instead_of_the_computed_value() {
        let mut character = aria();
        assert_written(&pages(&character), &["12\nArmor class", "+2\nInitiative"]);
        for (stat, value) in [(KnownStat::Ac, 19), (KnownStat::Initiative, 7)] {
            let overrides = &mut character.body.overrides;
            overrides.insert(StatKey::Known(stat), OverrideValue::Int(value));
        }

        let pages = pages(&character);

        assert_written(&pages, &["19\nArmor class", "+7\nInitiative"]);
        assert!(!written(&pages).contains("12\nArmor class"));
    }

    #[test]
    fn a_halved_maximum_is_printed_with_the_written_one() {
        let mut character = aria();
        character.body.hp.max = 28;
        character.body.hp.current = 10;
        assert_written(&pages(&character), &["10 / 28\nHit points"]);

        character.body.exhaustion = 4;

        let pages = pages(&character);
        assert_written(&pages, &["10 / 14 (28)\nHit points"]);
    }

    #[test]
    fn what_is_spent_is_ticked() {
        let mut character = aria();
        let slots = ResourceKind::SpellSlot { level: 2 };
        character.body.resources = vec![resource("Level 2", slots, 3, 1)];
        assert_eq!(ticked(&pages(&character)), [false, true, true]);
    }

    #[test]
    fn an_unidentified_item_shows_only_its_look() {
        let mut character = aria();
        let mut ring = entry(item("Ring of Doom", "Cursed.", None), 1, ItemState::Carried);
        ring.unidentified = Some(ItemLook {
            name: "Plain ring".to_owned(),
            text: "It is cold.".to_owned(),
        });
        character.body.inventory = vec![ring];

        let pages = pages(&character);

        assert_written(&pages, &["Plain ring", "It is cold."]);
        let written = written(&pages);
        assert!(!written.contains("Doom") && !written.contains("Cursed"));
    }

    #[test]
    fn concentration_and_preparation_are_marked() {
        let mut character = aria();
        let spells = vec![
            spell("Bless", Some(1), true),
            spell("Bane", Some(1), false),
            spell("Light", Some(0), false),
        ];
        character.body.spellcasting = vec![block("Cleric", Ability::Wisdom, spells)];

        let pages = pages(&character);

        let page = pages.last().expect("there is a page");
        assert_written(&pages, &["Cantrips\nLight\nLevel 1\nBless\nC\nBane"]);
        let circles = page.iter().filter_map(|mark| match mark {
            Mark::Dot { filled, .. } => Some(*filled),
            _ => None,
        });
        assert_eq!(circles.collect::<Vec<_>>(), [true, false]);
    }
}
