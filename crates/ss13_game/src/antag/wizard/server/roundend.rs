//! The round end report.

use super::*;

/// `/datum/antagonist/wizard/roundend_report` of every wizard on its own and
/// `/datum/team/wizard/roundend_report` of every wizard with apprentices or minions: the master's
/// report, then its team listed.
pub fn roundend_report(world: &mut World, end: RoundEnd) -> Vec<ChatMessage> {
    let mut query = world.query::<(Entity, &Wizard)>();
    let mut wizards: Vec<(Entity, Wizard)> =
        query.iter(world).map(|(e, w)| (e, w.clone())).collect();
    if wizards.is_empty() {
        return Vec::new();
    }
    wizards.sort_by_key(|(e, w)| (w.master.is_some(), *e));
    let mut minions = world.query::<(Entity, &WizardMinion)>();
    let mut minions: Vec<(Entity, WizardMinion)> =
        minions.iter(world).map(|(e, m)| (e, m.clone())).collect();
    minions.sort_by_key(|(e, _)| *e);
    let masters: Vec<Entity> = wizards
        .iter()
        .filter(|(_, w)| w.master.is_none())
        .map(|(e, _)| *e)
        .collect();
    let line = |segments: Vec<ChatSegment>| ChatMessage {
        channel: ChatChannel::System,
        segments,
    };
    let mut out = vec![line(vec![ChatSegment::new(
        Span::Bold,
        format!("{ROUNDEND_CATEGORY} были:"),
    )])];
    for (mob, wizard) in &wizards {
        // A team member is listed under its master.
        if wizard.master.is_some_and(|m| masters.contains(&m)) {
            continue;
        }
        let team: Vec<(Entity, String)> = wizards
            .iter()
            .filter(|(_, w)| w.master == Some(*mob))
            .map(|(e, w)| (*e, w.key.clone()))
            .chain(
                minions
                    .iter()
                    .filter(|(_, m)| m.master == *mob)
                    .map(|(e, m)| (*e, m.key.clone())),
            )
            .collect();
        let name = name_of(world, *mob);
        if !team.is_empty() {
            out.push(line(vec![ChatSegment::new(
                Span::Bold,
                format!("Волшебниками/ведьмами из команды {name} были:"),
            )]));
        }
        report(world, &mut out, *mob, wizard, end);
        if !team.is_empty() {
            out.push(line(vec![ChatSegment::new(
                Span::Bold,
                format!("Учениками и помощниками {name} были:"),
            )]));
            for (member, key) in team {
                out.push(crate::antag::traitor::print_player(world, member, &key));
            }
        }
    }
    out
}

/// `/datum/antagonist/wizard/roundend_report` of one wizard.
fn report(
    world: &mut World,
    out: &mut Vec<ChatMessage>,
    mob: Entity,
    wizard: &Wizard,
    end: RoundEnd,
) {
    let line = |segments: Vec<ChatSegment>| ChatMessage {
        channel: ChatChannel::System,
        segments,
    };
    out.push(crate::antag::traitor::print_player(world, mob, &wizard.key));
    let mut won = true;
    for (i, objective) in wizard.objectives.iter().enumerate() {
        let done = objective.check_completion(world, mob, end);
        won &= done;
        out.push(line(vec![
            ChatSegment::new(Span::Bold, format!("{OBJECTIVE_NAME} #{}", i + 1)),
            ChatSegment::new(Span::Plain, format!(": {} ", objective.explanation())),
            if done {
                ChatSegment::new(Span::GreenText, "Успех!")
            } else {
                ChatSegment::new(Span::RedText, "Неудача.")
            },
        ]));
    }
    if wizard.master.is_some() {
        return;
    }
    out.push(line(vec![if won {
        ChatSegment::new(Span::GreenText, "Волшебник был успешен!")
    } else {
        ChatSegment::new(Span::RedText, "Волшебник провалился!")
    }]));
    let name = name_of(world, mob);
    if let Some(ritual) = world.get::<ritual::GrandRitual>(mob)
        && ritual.times_completed > 0
    {
        out.push(ChatMessage {
            channel: ChatChannel::System,
            segments: vec![ChatSegment::new(
                Span::Bold,
                format!("Завершенно Великих ритуалов: {}", ritual.times_completed),
            )],
        });
    }
    if wizard.purchases.is_empty() {
        out.push(line(vec![ChatSegment::new(
            Span::Bold,
            format!("{name} не покупал никаких заклинаний!"),
        )]));
    } else {
        let bought: Vec<String> = wizard
            .purchases
            .iter()
            .map(|(n, k)| {
                if *k > 1 {
                    format!("{k}x {n}")
                } else {
                    (*n).to_owned()
                }
            })
            .collect();
        out.push(line(vec![ChatSegment::new(
            Span::Bold,
            format!("{name} использовал следующие заклинания:"),
        )]));
        out.push(line(vec![ChatSegment::new(Span::Plain, bought.join(", "))]));
    }
}
