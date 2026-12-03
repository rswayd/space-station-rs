//! tg `healthscan` and `woundscan` (`code/game/objects/items/devices/scanners/
//! health_analyzer.dm`) as chat messages: one message per scan, one line per row of tg's
//! output, worded as BandaStation's translation.
// shortcut: tg's tables become lines ("Ушибы / Ожоги / Токсины / Удушье"); no organ table
// (organs are not modelled, and tg lists only damaged or missing ones), no quirks, stamina,
// husk sources or alcohol lines, no tooltips (compatible blood types, treatments).

use bevy::prelude::*;
use ss13_mapload::DmName;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};

use crate::breath::{BODYTEMP_COLD_DAMAGE_LIMIT, BODYTEMP_HEAT_DAMAGE_LIMIT, Respiration};
use crate::health::{Health, Stat};
use crate::round::Ticker;
use crate::zone::BodyZone;

/// `T0C`.
const T0C: f64 = 273.15;

/// Lines of one message; each line is a list of segments.
#[derive(Default)]
struct Lines(Vec<Vec<ChatSegment>>);

impl Lines {
    fn line(&mut self, segments: Vec<ChatSegment>) {
        self.0.push(segments);
    }

    fn text(&mut self, span: Span, text: impl Into<String>) {
        self.line(vec![ChatSegment::new(span, text)]);
    }

    fn into_message(self) -> ChatMessage {
        let mut segments = Vec::new();
        for (i, line) in self.0.into_iter().enumerate() {
            for (j, mut segment) in line.into_iter().enumerate() {
                if i > 0 && j == 0 {
                    segment.text.insert(0, '\n');
                }
                segments.push(segment);
            }
        }
        ChatMessage {
            channel: ChatChannel::Info,
            segments,
        }
    }
}

/// A number as DM prints it after `round(x, 0.1)`: no trailing `.0`.
fn dm_tenths(x: f64) -> String {
    let rounded = (x * 10.0 + 0.5).floor() / 10.0;
    let text = format!("{rounded:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_owned()
}

/// DM `ceil` of a damage value, as tg's tables print it.
fn ceil(x: f32) -> i64 {
    x.ceil() as i64
}

/// tg `round(health / maxHealth, 0.01) * 100`.
pub fn health_percent(health: f32, max: f32) -> i64 {
    if max <= 0.0 {
        return 0;
    }
    (f64::from(health / max) * 100.0 + 0.5).floor() as i64
}

/// tg `round_timestamp()`: the round's time as `hh:mm:ss`.
fn timestamp(world: &World) -> String {
    timestamp_at(world, world.resource::<Time>().elapsed_secs_f64())
}

/// tg `round_timestamp(wtime)`: the round's time at `now` (`Time::elapsed_secs_f64`).
fn timestamp_at(world: &World, now: f64) -> String {
    let secs = world
        .get_resource::<Ticker>()
        .map_or(0.0, |t| t.round_duration(now))
        .max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

fn name_of(world: &World, e: Entity) -> String {
    world
        .get::<Name>(e)
        .map(|n| n.as_str().to_owned())
        .or_else(|| world.get::<DmName>(e).map(|n| n.name.clone()))
        .unwrap_or_default()
}

/// A temperature line with tg's ☼/❄ marks past the damage limits.
fn temperature(lines: &mut Lines, label: &str, kelvin: f64) {
    let text = format!(
        "{label}: {} °C ({} °F)",
        dm_tenths(kelvin - T0C),
        dm_tenths(kelvin * 1.8 - 459.67)
    );
    if kelvin >= BODYTEMP_HEAT_DAMAGE_LIMIT {
        lines.text(Span::Warning, format!("☼ {text} ☼"));
    } else if kelvin <= BODYTEMP_COLD_DAMAGE_LIMIT {
        lines.text(Span::Warning, format!("❄ {text} ❄"));
    } else {
        lines.text(Span::Info, text);
    }
}

/// tg `healthscan(user, target, SCANNER_VERBOSE, SCANPOWER_BASIC)` of a human.
pub fn healthscan(world: &World, target: Entity) -> Option<ChatMessage> {
    let health = world.get::<Health>(target)?;
    let dead = world.get::<Stat>(target) == Some(&Stat::Dead);
    let mut lines = Lines::default();
    lines.line(vec![
        ChatSegment::new(Span::Info, "Анализ результатов для "),
        ChatSegment::new(Span::Bold, name_of(world, target)),
        ChatSegment::new(Span::Info, format!(" ({}):", timestamp(world))),
    ]);
    let status = if dead {
        ChatSegment::new(Span::BoldWarning, "Мёртв")
    } else {
        ChatSegment::new(
            Span::Bold,
            format!("{}% здоровья", health_percent(health.health(), health.max)),
        )
    };
    lines.line(vec![
        ChatSegment::new(Span::Info, "Общее состояние: "),
        status,
    ]);
    // `COMSIG_LIVING_HEALTHSCAN` of the irradiated component.
    if let Some(text) = crate::radiation::scan_line(world, target) {
        lines.text(Span::Warning, text);
    }
    // Husk detection (`SCANPOWER_BASIC`).
    if world.get::<crate::human::Husk>(target).is_some() {
        lines.text(Span::Warning, "Субъект был превращён в хаска.");
    }
    let (brute, burn, tox, oxy) = (health.brute, health.burn, health.tox, health.oxy);
    let limbs = world.get::<crate::medical::wounds::Limbs>(target);
    let wounded = limbs.is_some_and(crate::medical::wounds::Limbs::any_wounds);
    if brute > 0.0 || burn > 0.0 || tox > 0.0 || oxy > 0.0 || wounded {
        lines.text(Span::Info, "Состояние тела:");
        lines.text(Span::Danger, "Урон: Ушибы / Ожоги / Токсины / Удушье");
        lines.text(
            Span::Danger,
            format!(
                "Общий: {} / {} / {} / {}",
                ceil(brute),
                ceil(burn),
                ceil(tox),
                ceil(oxy)
            ),
        );
        for zone in BodyZone::SCAN_ORDER {
            let part = health.part(zone);
            let chest = zone == BodyZone::Chest;
            let wounds = limbs
                .map(|l| l.limb(zone).wounds.clone())
                .unwrap_or_default();
            if part.damage() <= 0.0 && !(chest && (tox > 0.0 || oxy > 0.0)) && wounds.is_empty() {
                continue;
            }
            let mut row = format!(
                "{}: {} / {}",
                capitalize(zone.ru().0),
                ceil(part.brute),
                ceil(part.burn)
            );
            // tg keeps toxin and oxygen damage on the chest's row.
            if chest {
                row.push_str(&format!(" / {} / {}", ceil(tox), ceil(oxy)));
            }
            lines.text(Span::Warning, row);
            for wound in wounds {
                let def = wound.def();
                lines.text(
                    Span::Warning,
                    format!(
                        "↳ Физическая травма: {} ({})",
                        def.name,
                        crate::medical::wounds::severity_text(def.severity)
                    ),
                );
            }
        }
    }
    // The brain's row of tg's organ table: its `get_status_appendix`.
    if let Some(traumas) = crate::medical::traumas::scan_line(world, target) {
        lines.text(Span::Warning, format!("Мозг: ↳ {traumas}"));
    }
    // tg prints the species `name` (upstream's untranslated, BandaStation's in Russian).
    lines.text(
        Span::Info,
        format!("Вид: {}", crate::species::def_of(world, target).name),
    );
    if let Some(blood) = world.get::<crate::medical::blood::Blood>(target) {
        use crate::medical::blood::{BLOOD_VOLUME_NORMAL, BLOOD_VOLUME_OKAY, BLOOD_VOLUME_SAFE};
        let volume = blood.volume;
        let percent = (volume / BLOOD_VOLUME_NORMAL * 100.0).round();
        let shown = dm_tenths(f64::from(volume));
        let level = if volume <= BLOOD_VOLUME_SAFE && volume > BLOOD_VOLUME_OKAY {
            format!("НИЗКИЙ {percent}%, {shown} сл")
        } else if volume <= BLOOD_VOLUME_OKAY {
            format!("КРИТИЧЕСКИЙ {percent}%, {shown} сл")
        } else {
            format!("{percent}%, {shown} сл")
        };
        let span = if volume < BLOOD_VOLUME_SAFE {
            Span::Warning
        } else {
            Span::Info
        };
        lines.line(vec![
            ChatSegment::new(span, format!("Уровень Кровь: {level},")),
            ChatSegment::new(
                Span::Info,
                format!(" группа крови: {}", blood.blood_type.name()),
            ),
        ]);
    }
    if let Some(body) = world.get::<Respiration>(target) {
        temperature(
            &mut lines,
            "Внутренняя температура тела",
            body.coretemperature,
        );
        temperature(&mut lines, "Температура тела", body.bodytemperature);
    }
    for (span, text) in crate::medical::diseases::scan_lines(world, target) {
        lines.text(span, text);
    }
    // Time of death (`IS_DEAD_OR_FAKING`: fake death keeps `Stat::Dead` here).
    if dead && let Some(died) = world.get::<crate::death::TimeOfDeath>(target) {
        let now = world.resource::<Time>().elapsed_secs_f64();
        lines.text(
            Span::Info,
            format!("Время смерти: {}", timestamp_at(world, died.0)),
        );
        lines.text(
            Span::BoldWarning,
            format!(
                "Субъект умер {} назад.",
                crate::jobs::display_time_text(now - died.0)
            ),
        );
    }
    Some(lines.into_message())
}

/// `REAGENT_INVISIBLE`: hidden from scanners.
const REAGENT_INVISIBLE: u32 = 1 << 1;

/// A volume as DM prints `round(x, 0.001)`.
fn dm_thousandths(x: f32) -> String {
    let text = format!("{:.3}", (f64::from(x) * 1000.0).round() / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// tg `chemscan(user, target)`: the visible reagents in `target`'s blood and stomach (the
/// stomach's own lining left out), its active addictions and Extreme Medicine Allergy. `None`:
/// it has no reagents (tg `target.reagents`).
// shortcut: no eigenstasium line (`/datum/status_effect/eigenstasium` is not ported); add it
// with the status effect.
pub fn chemscan(world: &World, target: Entity) -> Option<ChatMessage> {
    use crate::medical::organs::{Slot, lacks};
    use crate::medical::stomach::{STOMACH_LINING, STOMACH_LINING_UNITS};
    let reagents = world.get::<crate::chem::MobReagents>(target)?;
    let chem = &world.get_resource::<crate::chem::Chem>()?.0;
    let row = |name: &str, volume: f32, overdosed: bool| {
        let amount = format!("{} юнитов {name}", dm_thousandths(volume));
        if overdosed {
            vec![
                ChatSegment::new(Span::Notice, amount),
                ChatSegment::new(Span::Plain, " - "),
                ChatSegment::new(Span::BoldWarning, "ПЕРЕДОЗИРОВКА"),
            ]
        } else {
            vec![ChatSegment::new(Span::Notice, format!("{amount}."))]
        }
    };
    let mut lines = Lines::default();
    let blood: Vec<_> = reagents
        .blood
        .reagents
        .iter()
        .filter(|r| chem.def(r.id).chemical_flags & REAGENT_INVISIBLE == 0)
        .map(|r| row(&chem.def(r.id).name, r.volume, r.overdosed))
        .collect();
    if blood.is_empty() {
        lines.text(Span::Notice, "Субъект не содержит реагенты в кровотоке.");
    } else {
        lines.text(
            Span::Notice,
            "Субъект содержит следующие реагенты в кровотоке:",
        );
        blood.into_iter().for_each(|r| lines.line(r));
    }
    if !lacks(world, target, Slot::Stomach) {
        let stomach: Vec<_> = reagents
            .stomach
            .reagents
            .iter()
            .filter(|r| chem.def(r.id).chemical_flags & REAGENT_INVISIBLE == 0)
            .filter_map(|r| {
                let def = chem.def(r.id);
                // `belly.food_reagents`: only what is beyond the stomach's own.
                let volume = if def.path == STOMACH_LINING {
                    r.volume - STOMACH_LINING_UNITS
                } else {
                    r.volume
                };
                (volume > 0.0).then(|| row(&def.name, volume, r.overdosed))
            })
            .collect();
        if stomach.is_empty() {
            lines.text(Span::Notice, "Субъект не содержит реагенты в желудке.");
        } else {
            lines.text(
                Span::Notice,
                "Субъект содержит следующие реагенты в желудке:",
            );
            stomach.into_iter().for_each(|r| lines.line(r));
        }
    }
    if let Some(addictions) = world
        .get::<crate::addictions::Addictions>(target)
        .filter(|a| !a.active.is_empty())
    {
        lines.text(
            Span::BoldAnnounce,
            "Субъект зависим от следующих видов наркотиков:",
        );
        for (addiction, _) in &addictions.active {
            lines.text(Span::Warning, addiction.name());
        }
    }
    // `istype(quirk, /datum/quirk/item_quirk/allergic)`: Extreme Medicine Allergy only.
    let allergic = world
        .get::<crate::quirks::Quirks>(target)
        .is_some_and(|q| q.has(crate::quirks::Quirk::MedicineAllergy));
    if allergic {
        lines.text(
            Span::Warning,
            "У субъекта сильная аллергия на следующие химические вещества:",
        );
        lines.text(
            Span::Warning,
            crate::quirks::allergy_string(world, target, crate::quirks::Quirk::MedicineAllergy),
        );
    }
    Some(lines.into_message())
}

/// tg `/obj/item/autopsy_scanner/scan_cadaver`: the autopsy report's text (Markdown), like
/// `healthscan` with every limb, wound sources left out, the chemicals with their descriptions
/// and the diseases.
// shortcut: no embedded objects, organ table, cybernetics, genetic stability or husk cause
// lines (organs and those sources are not modelled here); BandaStation leaves the report in
// English, it is printed in the Russian of the health analyzer's lines.
pub fn autopsy_report(world: &World, coroner: &str, target: Entity) -> String {
    let mut out = format!(
        "## Отчёт о вскрытии\n**Время вскрытия:** {}\n\n---\n\nКоронер — {coroner}\n\n",
        timestamp(world)
    );
    out.push_str(&format!(
        "Анализ результатов для **{}**:\n\n",
        name_of(world, target)
    ));
    if let Some(died) = world.get::<crate::death::TimeOfDeath>(target) {
        let now = world.resource::<Time>().elapsed_secs_f64();
        out.push_str(&format!(
            "Время смерти — **{}**\n\nСубъект мёртв уже **{}**.\n\n",
            timestamp_at(world, died.0),
            crate::jobs::display_time_text(now - died.0)
        ));
    }
    out.push_str("---\n\n**Данные тела:** Ушибы / Ожоги / Токсины / Удушье\n\n");
    let health = world.get::<Health>(target);
    let limbs = world.get::<crate::medical::wounds::Limbs>(target);
    let (tox, oxy) = health.map_or((0.0, 0.0), |h| (h.tox, h.oxy));
    for zone in BodyZone::SCAN_ORDER {
        let name = capitalize(zone.ru().0);
        if limbs.is_some_and(|l| l.limb(zone).missing) {
            out.push_str(&format!(
                "- **{name}:** -\n  - ↳ Физическая травма: __Расчленение__\n"
            ));
            continue;
        }
        let part = health.map(|h| h.part(zone)).unwrap_or_default();
        let mut row = format!("- **{name}:** {} / {}", ceil(part.brute), ceil(part.burn));
        // tg keeps toxin and oxygen damage on the chest's row.
        if zone == BodyZone::Chest {
            row.push_str(&format!(" / {} / {}", ceil(tox), ceil(oxy)));
        }
        out.push_str(&row);
        out.push('\n');
        for wound in limbs
            .map(|l| l.limb(zone).wounds.clone())
            .unwrap_or_default()
        {
            let def = wound.def();
            out.push_str(&format!(
                "  - ↳ Физическая травма: {} ({})\n",
                def.name,
                crate::medical::wounds::severity_text(def.severity)
            ));
        }
    }
    if let Some(h) = health {
        out.push_str(&format!(
            "- **Общий:** {} / {} / {} / {}\n",
            ceil(h.brute),
            ceil(h.burn),
            ceil(h.tox),
            ceil(h.oxy)
        ));
    }
    out.push_str("\n---\n\n");
    if world.get::<crate::species::Species>(target).is_some() {
        out.push_str(&format!(
            "**Вид:** {}\n\n",
            crate::species::def_of(world, target).name
        ));
    }
    if let Some(body) = world.get::<Respiration>(target) {
        let line = |label: &str, kelvin: f64| {
            format!(
                "**{label}:** {} °C ({} °F)\n\n",
                dm_tenths(kelvin - T0C),
                dm_tenths(kelvin * 1.8 - 459.67)
            )
        };
        out.push_str(&line("Внутренняя температура тела", body.coretemperature));
        out.push_str(&line("Температура тела", body.bodytemperature));
    }
    if world.get::<crate::human::Husk>(target).is_some() {
        out.push_str("Субъект превращён в хаска.\n\n");
    }
    if let Some(blood) = world.get::<crate::medical::blood::Blood>(target) {
        use crate::medical::blood::{BLOOD_VOLUME_NORMAL, BLOOD_VOLUME_OKAY, BLOOD_VOLUME_SAFE};
        let volume = blood.volume;
        let percent = (volume / BLOOD_VOLUME_NORMAL * 100.0).round();
        let shown = dm_tenths(f64::from(volume));
        let level = if volume <= BLOOD_VOLUME_SAFE && volume > BLOOD_VOLUME_OKAY {
            format!("НИЗКИЙ {percent}%, {shown} сл")
        } else if volume <= BLOOD_VOLUME_OKAY {
            format!("__КРИТИЧЕСКИЙ {percent}%__, {shown} сл")
        } else {
            format!("{percent}%, {shown} сл")
        };
        out.push_str(&format!(
            "**Уровень крови:** {level}, группа: {}\n\n",
            blood.blood_type.name()
        ));
    }
    out.push_str("---\n\n__Химические данные:__\n\n");
    if let (Some(reagents), Some(chem)) = (
        world.get::<crate::chem::MobReagents>(target),
        world.get_resource::<crate::chem::Chem>(),
    ) {
        for r in &reagents.blood.reagents {
            let def = chem.0.def(r.id);
            // `REAGENT_INVISIBLE`.
            if def.chemical_flags & (1 << 1) != 0 {
                continue;
            }
            out.push_str(&format!(
                "**{}:** {} ед. в крови.\n\n_↳ {}_\n\n",
                def.name,
                dm_tenths(f64::from(r.volume)),
                def.description
            ));
        }
    }
    out.push_str("---\n\n__Данные о болезнях:__\n\n");
    for (_, text) in crate::medical::diseases::scan_lines(world, target) {
        out.push_str(&text);
        out.push_str("\n\n");
    }
    out.push_str("---\n\n**Заметки коронера:**\n");
    out
}

/// tg `woundscan`: every wound by bodypart (`simple_scan`: the wound analyzer's wording), or
/// the analyzer's happy face when there are none.
pub fn woundscan(
    world: &World,
    scanner: Option<Entity>,
    target: Entity,
    simple: bool,
) -> Option<ChatMessage> {
    world.get::<Health>(target)?;
    let mut lines = Lines::default();
    let limbs = world.get::<crate::medical::wounds::Limbs>(target);
    let mut any = false;
    for zone in BodyZone::SCAN_ORDER {
        let Some(limb) = limbs.map(|l| l.limb(zone)).filter(|l| !l.wounds.is_empty()) else {
            continue;
        };
        any = true;
        let plural = if limb.wounds.len() > 1 {
            "ие травмы обнаружены"
        } else {
            "ая травма обнаружена"
        };
        lines.text(
            Span::BoldWarning,
            format!(
                "ВНИМАНИЕ: Физическ{plural} в {}",
                crate::medical::wounds::zone_prepositional(zone)
            ),
        );
        for wound in &limb.wounds {
            let def = wound.def();
            let severity = crate::medical::wounds::severity_text(def.severity);
            if simple {
                let marks = "!".repeat(usize::from(def.severity));
                lines.text(Span::Warning, format!("Рана обнаружена: {}!", def.name));
                lines.text(Span::Warning, format!("Тяжесть: {severity}{marks}"));
                lines.text(Span::Warning, format!("Описание: {}", def.desc));
            } else {
                lines.text(Span::Warning, format!("Тип: {}", def.name));
                lines.text(Span::Warning, format!("Тяжесть: {severity}"));
                lines.text(Span::Warning, format!("Описание: {}", def.desc));
                lines.text(
                    Span::Warning,
                    format!("Рекомендуемое лечение: {}", def.treat_text_short),
                );
            }
        }
    }
    if !any {
        let scanner = scanner.map(|s| name_of(world, s)).unwrap_or_default();
        lines.text(
            Span::Notice,
            format!(
                "{} радостно пикает и на короткое время показывает смайлик с несколькими \
                 восклицательными знаками! Он рад сообщить, что {} не имеет ран!",
                capitalize(&scanner),
                name_of(world, target)
            ),
        );
        lines.text(Span::Notice, "У субъекта не обнаружено ранений.");
    }
    Some(lines.into_message())
}

use ss13_chat::capitalize;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_dm() {
        assert_eq!(dm_tenths(310.15 - T0C), "37");
        assert_eq!(dm_tenths(310.15 * 1.8 - 459.67), "98.6");
        assert_eq!(dm_tenths(-12.345), "-12.3");
        assert_eq!(health_percent(100.0, 100.0), 100);
        assert_eq!(health_percent(83.6, 100.0), 84);
        assert_eq!(health_percent(-35.5, 100.0), -35);
        assert_eq!(capitalize("левая рука"), "Левая рука");
    }

    #[test]
    fn scan_lists_damaged_zones_and_temperatures() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let mut health = Health::default();
        health.damage_zone(BodyZone::Chest, crate::health::DamageType::Brute, 12.3);
        health.damage_zone(BodyZone::LArm, crate::health::DamageType::Burn, 5.0);
        health.adjust(crate::health::DamageType::Oxy, 4.0);
        let mob = world
            .spawn((
                health,
                Stat::Conscious,
                Name::new("Боб"),
                Respiration::default(),
            ))
            .id();
        let text = healthscan(&world, mob).unwrap().plain_text();
        let expected = [
            "Анализ результатов для Боб (00:00:00):",
            "Общее состояние: 79% здоровья",
            "Состояние тела:",
            "Урон: Ушибы / Ожоги / Токсины / Удушье",
            "Общий: 13 / 5 / 0 / 4",
            "Грудь: 13 / 0 / 0 / 4",
            "Левая рука: 0 / 5",
            "Вид: Human",
            "Внутренняя температура тела: 37 °C (98.6 °F)",
            "Температура тела: 37 °C (98.6 °F)",
        ];
        assert_eq!(text, expected.join("\n"));
        world.entity_mut(mob).insert(Stat::Dead);
        let dead = healthscan(&world, mob).unwrap().plain_text();
        assert!(dead.contains("Общее состояние: Мёртв"), "{dead}");
        assert!(!dead.contains("Время смерти"), "{dead}");
        // A husk that died 61 s before the scan (no round started: the stamp is 00:00:00).
        world
            .entity_mut(mob)
            .insert((crate::human::Husk, crate::death::TimeOfDeath(-61.0)));
        let dead = healthscan(&world, mob).unwrap().plain_text();
        assert!(dead.contains("Субъект был превращён в хаска."), "{dead}");
        assert!(dead.contains("Время смерти: 00:00:00"), "{dead}");
        assert!(
            dead.contains("Субъект умер 1 минута и 1 секунда назад."),
            "{dead}"
        );
    }

    /// `chemscan`: visible blood reagents with the overdose mark, the stomach without its own
    /// lining, the active addictions.
    #[test]
    fn chemscan_lists_blood_stomach_and_addictions() {
        use std::sync::Arc;

        use ss13_reagents::{ChemData, Chemistry, ReagentDef};

        let def = |path: &str, name: &str, flags: u32| ReagentDef {
            path: path.into(),
            name: name.into(),
            description: String::new(),
            color: "#000000".into(),
            taste_description: String::new(),
            taste_mult: 1.0,
            metabolization_rate: 0.2,
            overdose_threshold: 0.0,
            ph: 7.0,
            specific_heat: 200.0,
            chemical_flags: flags,
            purity: 1.0,
            creation_purity: 1.0,
            inverse_chem: None,
            inverse_chem_val: 0.25,
            purge_multiplier: 1.0,
            toxpwr: 0.0,
            health_required: 0.0,
            liver_tolerance_multiplier: 1.0,
            liver_damage_multiplier: 1.0,
            silent_toxin: false,
            boozepwr: 0.0,
            brute_heal: 0.0,
            nutriment_factor: 0.0,
            penetrates_skin: 0,
            default_container: String::new(),
            addiction_types: Vec::new(),
        };
        let chem = Chemistry::new(ChemData {
            reagents: vec![
                def("/datum/reagent/medicine/c2/libital", "Либитал", 0),
                def("/datum/reagent/hidden", "Скрытое", REAGENT_INVISIBLE),
                def(crate::medical::stomach::STOMACH_LINING, "Ткань", 0),
            ],
            ..Default::default()
        });
        let mut world = World::new();
        world.insert_resource(crate::chem::Chem(Arc::new(chem.clone())));
        let mut blood = crate::chem::mob_holder();
        blood.add_reagent(&chem, 0, 2.5, 310.0, None, None, true, false);
        blood.add_reagent(&chem, 1, 1.0, 310.0, None, None, true, false);
        blood.reagents[0].overdosed = true;
        let mut stomach = crate::chem::mob_holder();
        stomach.add_reagent(&chem, 2, 5.0, 310.0, None, None, true, false);
        let mob = world
            .spawn((
                crate::chem::MobReagents {
                    blood,
                    stomach,
                    drunk: 0.0,
                },
                crate::addictions::Addictions {
                    points: Vec::new(),
                    active: vec![(crate::addictions::Addiction::Opioids, 1.0)],
                },
            ))
            .id();
        let text = chemscan(&world, mob).unwrap().plain_text();
        let expected = [
            "Субъект содержит следующие реагенты в кровотоке:",
            "2.5 юнитов Либитал - ПЕРЕДОЗИРОВКА",
            "Субъект не содержит реагенты в желудке.",
            "Субъект зависим от следующих видов наркотиков:",
            "opioid",
        ];
        assert_eq!(text, expected.join("\n"));
        assert_eq!(dm_thousandths(1.23456), "1.235");
        assert_eq!(dm_thousandths(5.0), "5");
        let empty = world.spawn_empty().id();
        assert!(chemscan(&world, empty).is_none(), "no reagents");
    }
}
