# Цели антагонистов
Общие цели (`/datum/objective`) из `code/game/gamemodes/objective.dm` и предметы для кражи. Цели, специфичные для одного антагониста (жертвоприношение культа, поглощение генокрада...), описаны в файлах этих антагонистов.

### Базовая цель и подбор цели
`/datum/objective`: владелец(ы), текст, подбор цели-разума с чёрным списком, проверка выполнения в конце раунда, отображение в окне антага.

- **Код:** [`/datum/objective`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L3), [`/datum/objective/proc/find_target()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L143), [`/datum/objective/proc/check_completion()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L96)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`Objective`, `find_target`/`find_target_excluding`: живой член экипажа, не владелец, не цель такой же задачи, не в чёрном списке, не на шаттле прибытия; проверка в `RoundEnd`); не перенесены проверка AFK для целей на убийство (`considered_afk`: нет учёта AFK клиентов) и предпочтение опоздавших целей для опоздавших владельцев

### Убийство (assassinate)
Цель должна быть мертва (или не на станции/без мозга) к концу раунда.

- **Код:** [`/datum/objective/assassinate`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L220)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`assassinate`)

### Изоляция (maroon)
Цель не должна улететь живой со станции.

- **Код:** [`/datum/objective/maroon`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L287)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`maroon`)

### Кража (steal)
Украсть ценный предмет (лазер капитана, ранец, диск ядерной аутентификации, гипоспрей CMO, чертежи, чёрный ящик, осколок суперматерии, ИИ и др.; 70+ вариантов с ограничениями по профессиям).

- **Код:** [`/datum/objective/steal`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L610), [`/datum/objective_item`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective_items.dm#L54), [`/datum/objective_item/steal`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective_items.dm#L118)
- **BandaStation:** [`objective_items.dm#L374`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective_items.dm#L374) — оружие ГСБ через маяк выбора
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/antag/objectives.rs` (`find_steal_target`, `has_steal_target`, `special_completion`, `give_special_equipment`), `crates/ss13_mapload/src/antag.rs`: особые цели перенесены — функционирующий ИИ (живой ИИ в интеллКарте или МОД-блоке управления), диск ядерной аутентификации (не `fake`), чертежи, плутониевое ядро и жёсткий диск РнД (в рюкзак выдаётся `special_equipment`: `syndie_kit/nuke`, инструкция `hdd_extraction`). Нет: осколка суперматерии (нет скальпеля для извлечения и флага главного двигателя), фото чертежей не засчитывается (фото не хранит, что снято), нет кнопки вызова капсулы снабжения, если снаряжение не влезло (кладётся в руки/под ноги); `TRAIT_ITEM_OBJECTIVE_BLOCKED` не учитывается

### Побег и выживание
Escape — улететь живым на шаттле/капсуле, не в бриге; escape_with_identity — с личностью цели (генокрад); survive — просто выжить; exile — не возвращаться на станцию.

- **Код:** [`/datum/objective/escape`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L488), [`/datum/objective/escape/escape_with_identity`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L502), [`/datum/objective/survive`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L547), [`/datum/objective/exile`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L571)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`considered_escaped`: жив и на ЦК после эвакуации, не в бриге шаттла `/area/shuttle/escape/brig`; при принудительном конце раунда или взорванной станции — любой живой; `ObjectiveKind::Escape`, `Exile` — у шпиона), escape_with_identity у генокрада (`crates/ss13_game/src/antag/changeling/server/`, `LingObjective::EscapeIdentity`: имя и ID цели), survive у вампира и выживальщиков (`crates/ss13_game/src/antag/survivalist.rs`). `considered_exiled` в tg всегда ложно (ошибка приоритета в `istype`) — не переносится; `force_escaped` ставит только админский манипулятор шаттлов («Into the sunset») — группа админ-инструментов

### Мученичество (martyr)
Умереть героически до конца раунда.

- **Код:** [`/datum/objective/martyr`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L584)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs`

### Угон шаттла (hijack) и устранение
Hijack — улететь на шаттле, где нет лояльного экипажа; elimination — остаться единственным живым на шаттле (Highlander).

- **Код:** [`/datum/objective/hijack`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L407), [`/datum/objective/elimination`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L425), [`/datum/objective/elimination/highlander`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L440)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`ObjectiveKind::Hijack`): выдаётся с шансом `HIJACK_PROB` при 30+ игроках (предатель, 10% у братьев, 3% у шпиона), выполнен, когда шаттл угнан (`crate::shuttle::hijacked`) и все владельцы живы на нём у ЦК. Elimination используется только хайлендером — перенесена в `misc-antags.md` («Хайлендер и выживальщики»)

### Цели малфа ИИ: блок органиков и армия роботов
Block — ни одна органическая форма жизни не должна улететь на шаттле (или станция уничтожена); robot_army — иметь армию киборгов.

- **Код:** [`/datum/objective/block`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L453), [`/datum/objective/robot_army`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L471)
- **BandaStation:** [`objective.dm#L452`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L452) — переработка целей малфа
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/silicon/malf.rs` (`MalfObjective::Block`, `RobotArmy`, `forge_objectives`, `MalfObjective::check_completion`, `roundend_lines`): одна из двух особых целей (50/50, как в BandaStation); block выполнена, если станция взорвана, шаттл не долетел до ЦК или на нём нет живых органических игроков с разумом; robot_army — 8 живых киборгов в `connected_robots`; «выживание» малфа — ядро живо; ИИ в отчёте конца раунда в разделе «Предатели» с проверкой задач и звуком провала. Биотипов у простых мобов нет (данные группы мобов): органическими считаются все, кроме ботов и дронов

### Защита, удержание и прочие цели на цель
Protect/protect_object — сохранить человека/объект; debrain — украсть мозг цели; jailbreak/detain — освободить или посадить цель; capture — поймать живых существ; destroy — уничтожить ИИ; mutiny — убить глав (революция).

- **Код:** [`/datum/objective/protect`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L343), [`/datum/objective/debrain`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L312), [`/datum/objective/jailbreak`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L374), [`/datum/objective/capture`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L694), [`/datum/objective/destroy`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L854), [`/datum/objective/mutiny`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L243)
- **BandaStation:** [`objective.dm#L859`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L859) — исправление чёрного списка для destroy
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs`: protect (`ObjectiveKind::Protect`, у шпиона и вампира — `VampireObjective::Protect`), jailbreak/detain (`ObjectiveKind::Jailbreak`/`Detain`: сбежал живым и не в заключении / доставлен на ЦК живым в бриге; выдаются шпиону с `no_failure`, `crates/ss13_game/src/antag/spy/mod.rs`), debrain (`ObjectiveKind::Debrain`: разум цели в мозге, мозг или процессор с ним — у живого владельца), capture (`ObjectiveKind::Capture`, `captured_amount`: люди 1/0.5 мёртвые/0.1 мартышки, личинки 1/0.5, взрослые ксеноморфы 2/1, королева 3/1.5 в `/area/centcom/central_command_areas/holding`), destroy (`ObjectiveKind::Destroy`, `find_ai_target`) у генокрада, предателя и братьев (`forge_single`: при живом ИИ с шансом `100 / число игроков` внутри ветки убийства); protect_object — у пеплоходцев (`crates/ss13_game/src/antag/ashwalker.rs`); mutiny у революции (`crates/ss13_game/src/antag/revolution/server.rs`). Цели debrain и capture в tg выдают только админы через выбор типа цели — в админ-панели разума сейчас только своя цель текстом (контракт `ss13_shared::admin`, группа админ-инструментов). Проверка tg `z > 6` у destroy не переносится (другая нумерация уровней)

### Кража N предметов типа
Steal_n_of_type: набрать N предметов (оружие при Summon Guns, магия при Summon Magic, органы для абдукторов-подобных).

- **Код:** [`/datum/objective/steal_n_of_type`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L891), [`/datum/objective/steal_n_of_type/summon_guns`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L919), [`/datum/objective/steal_n_of_type/organs`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L955)
- **Статус в ss13-rs:** ✅ реализовано — `summon_guns` и `summon_magic` (`crates/ss13_game/src/antag/survivalist.rs`: 5 настоящих стволов без `NOT_A_REAL_GUN`; 5 артефактов из `GLOB.summoned_magic_objectives` или книг заклинаний с зарядами), `organs` (`crates/ss13_game/src/antag/objectives.rs`, `ObjectiveKind::StealOrgans`, `fresh_organs_on`: 5 не отказавших и не роботизированных органов среди вещей владельцев; собственные органы владельца, которые tg считает по ошибке, не засчитываются). В tg `organs` никому не выдаётся

### Особые цели: ядерная, поглощение, своя
Nuclear — взорвать станцию; absorb/absorb_most/absorb_changeling — цели генокрада; custom — произвольный текст от админа.

- **Код:** [`/datum/objective/nuclear`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L598), [`/datum/objective/absorb`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L767), [`/datum/objective/custom`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/gamemodes/objective.dm#L983)
- **Статус в ss13-rs:** ✅ реализовано — absorb, absorb_most и absorb_changeling у генокрада (`crates/ss13_game/src/antag/changeling/server/`, `LingObjective`), nuclear у нюков (`crates/ss13_game/src/antag/nukeop/server.rs`); custom (`ObjectiveKind::Custom`, `no_failure`): своя цель игрока (`submit_player_objective`, `crates/ss13_game/src/antag/traitor.rs`), цели шпиона, цель текстом от админа (`crates/ss13_game/src/mind.rs`, `add_objective`/`edit_objective`)

### Замена целей при уходе цели в крио (BandaStation)
Если цель уходит в криосон, зависимые цели (одержимость, генокрадские личность+изоляция) и индивидуальные цели переназначаются на новую цель или отменяются с уведомлением; цели культа и революции не переназначаются.

- **Код:** [`replace_unavailable_objectives()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/antagonists/code/objective_replacement.dm#L26), [`/datum/objective/proc/replace_unavailable_target()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/antagonists/code/objective_replacement.dm#L60)
- **BandaStation:** [`_antagonists.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/antagonists/_antagonists.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/antag/objectives.rs` (`replace_unavailable_objectives`, вызов из `crates/ss13_game/src/cryosleep.rs`: `despawn_occupant` и выгрузка ИИ): у генокрада пара «побег под личностью» + «изоляция» получает общую новую цель или обе отменяются; затем каждая цель с этой целью у предателя, брата (командные цели — у всех братьев), шпиона, сбойного ИИ, генокрада и вампира получает новую цель (`find_target_excluding`, уходящий в чёрном списке; для destroy — другой ИИ) или удаляется с сообщением «Ваша цель покинула раунд. … Задание отменено: …»; главы-цели революции перестают быть целями без замены; затронутым один раз показываются их задачи. Жертва культа идёт своим путём; переназначение одержимости — у антагониста «Одержимый» (`spy-brother-obsessed.md`, его нет)
