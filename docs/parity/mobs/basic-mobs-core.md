# Базовые механики basic-мобов
Общий фундамент `/mob/living/basic`: здоровье, атаки, среда обитания, еда, приручение, команды питомцам. В ss13-rs есть basic-мобы (`crates/ss13_game/src/mobs/`) с ИИ на деревьях поведения.

### Базовый тип basic-моба
Упрощённый живой моб без органов и частей тела: одна шкала `health`/`maxHealth`, урон по множителям `damage_coeff`, смерть со сменой спрайта (`look_dead`/`look_alive`), скорость `speed`, флаг `gold_core_spawnable` для ксенобиологии (золотое ядро призывает случайного моба).

- **Код:** [`/mob/living/basic`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic.dm#L2), [`Initialize()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic.dm#L107), [`death()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic.dm#L174), [`look_dead()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic.dm#L200)
- **BandaStation:** [`modular_bandastation/mobs/code/mobs_resting.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/mobs/code/mobs_resting.dm#L2) — спрайт отдыха `icon_resting` для лежащих basic-мобов; [`overrides.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/mobs/code/simple_animal/overrides.dm#L1) — русские глаголы реакции/атаки и звуки получения урона `damaged_sounds`
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/mod.rs`: прототипы `/mob/living/basic` (карта и спавн) получают определение из `mobs.ron` (`ss13-mapload convert`, `crates/ss13_mapload/src/mobs.rs`): `maxHealth`, `physiology`, одна шкала урона (всё в brute, tg `simple_transfer_to_brute_loss`), смерть при 0 без крита, `speed`, фракции, `icon_living`/`icon_dead`, `DEL_ON_DEATH`, `REMAIN_DENSE_WHILE_DEAD`, deathgasp «перестает двигаться...», осмотр; нет `gold_core_spawnable`, `icon_resting` форка, `FLIP_ON_DEATH`, гиба с лутом (отдых лёжа кошек и лис — `toggle_resting`, `_rest`, — перенесено из [basic-mobs-farm-pets.md](basic-mobs-farm-pets.md))

### Ближняя атака и защита basic-моба
Моб бьёт цель через `melee_attack` (урон `melee_damage_lower..upper`, тип `melee_damage_type`, кулдаун `melee_attack_cooldown`, глагол `attack_verb_*`); реакции на руку игрока (погладить/толкнуть/ударить через `response_*`), на удары предметами, пришельцев, животных.

- **Код:** [`proc/melee_attack()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic.dm#L229), [`attack_hand()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/basic_defense.dm#L1)
- **BandaStation:** [`modular_bandastation/mobs/code/simple_animal/overrides.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/mobs/code/simple_animal/overrides.dm#L1) — звук `damaged_sounds` при ударе по мобу
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/defense.rs`: `melee_attack` → `attack_animal` (`melee_damage_lower..upper`, тип, кулдаун, глаголы с `ru_attack_verb`, случайная зона), `attack_hand` (гладит/бьет 5-10 по `response_*`), удары предметами (`force`, `attack_speed`), `pet_bonus`-эмоции; `// shortcut:` без брони, блоков, ран, звуков, толчка (ПКМ) и `damaged_sounds`

### Дальние атаки и телеграф атак
Компонент `ranged_attacks` даёт мобу стрельбу снарядами/кастингами с кулдауном и залпами; `basic_mob_attack_telegraph` показывает предупреждение перед ударом (сильные мобы вроде голиафа).

- **Код:** [`/datum/component/ranged_attacks`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/ranged_attacks.dm#L4), [`/datum/component/basic_mob_attack_telegraph`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/basic_mob_attack_telegraph.dm#L4)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/ranged.rs`, `crates/ss13_game/src/mobs/ai/fauna.rs`: `ranged_attacks` (снаряд по цели с кулдауном, поворот к цели) хайвботов (10 урона) и стикмена-стрелка (9 мм, 5 с), `basic_ranged_attack` (в обзоре до 9, без огня по своим: шаг в сторону); нет залпов (`burst_shots`), гильз, звуков выстрела, телеграфа атак

### Требования к атмосфере и температуре
Элементы `atmos_requirements` (мин/макс газы, урон `unsuitable_atmos_damage` вне нормы) и `body_temp_sensitive` (урон вне диапазона температур) — поэтому карпы живут в космосе, а корги умирают.

- **Код:** [`/datum/element/atmos_requirements`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/elements/atmos_requirements.dm#L6), [`/datum/element/body_temp_sensitive`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/elements/body_temp_sensitive.dm#L4)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/mobs/mod.rs` (`life`, `breathable`, `body_temperature_step`): `atmos_requirements` по молям газов клетки и `unsuitable_atmos_damage`, температура тела по `/mob/living/handle_environment`, ожоги вне `minimum/maximum_survivable_temperature`; раз в 2 с (SSmobs); алертов нет (у мобов нет HUD)

### Поедание и добыча после смерти
`basic_eating` позволяет мобу есть подходящие предметы (лечит/ранит), `death_drops` выбрасывает лут при смерти (мясо, шкуры, трофеи).

- **Код:** [`/datum/element/basic_eating`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/elements/basic_eating.dm#L6), [`/datum/element/death_drops`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/elements/death_drops.dm#L6)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/eating.rs`: `basic_eating` (корова, коза, ящерицы и крупные ящеры форка, моль-таракан, пингвин, змея, черепаха, улитка; списки еды из их `Initialize`, `// shortcut:`): съедают кормёжку из рук вне боевого режима и то, к чему подходит ИИ, лечатся на `heal_amt`, сообщение с глаголами `[eat_verbs]` форка; поедание мобов (бабочки, тараканы, мыши) удаляет их, кроме мобов игроков; нет `damage_amount`/`drinking`/`add_to_contents`, `death_drops`

### Приручение
Компонент `tameable`: скармливание любимой еды с шансом приручает моба (становится дружелюбным владельцу, иногда даёт езду или команды). Пример: лавовые ящеры, козы, гаты.

- **Код:** [`/datum/component/tameable`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/tameable.dm#L2)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/pets.rs`, `crates/ss13_game/src/mobs/eating.rs`: `tameable` коров, свиней, пони, карпов (затем слушаются команд), попугаев, собак, мышей (не крыс), змей: любимая еда с руки, шанс `tame_chance` растёт на `bonus_tame_chance`, приручивший — друг (`BB_FRIENDS_LIST`, союзная фракция: моб его не трогает), реакции `tamed()` (корова, пони, карп, собака, мышь); карп разлюбляет ударившего друга; нет `TRAIT_BEAST_EMPATHY` (+50%, имя питомцу), езды после приручения

### Команды питомцам
Компонент `obeys_commands`: друг моба выбирает команду в радиальном меню или голосом — «сидеть», «за мной», «фас», «охраняй», «притворись мёртвым», «апорт», «размножайся», «используй способность», «иди туда», «лови рыбу».

- **Код:** [`/datum/component/obeys_commands`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/pet_commands/obeys_commands.dm#L7), [`/datum/pet_command`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/pet_commands/pet_command.dm#L6), [`pet_commands_basic.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/pet_commands/pet_commands_basic.dm#L7)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/mobs/pets.rs`, `crates/ss13_game/src/mobs/ai/trees.rs` (`pet_command_root`): друг в обзоре 7 клеток говорит слово команды (рус./англ. `speech_commands` форка): сидеть, гулять, за мной (`start_active` — сразу у нового друга), фас (затем указать цель, друзей отказывается), притворись мёртвым, «хороший мальчик»; поддерево команды во главе дерева моба; нет радиального меню, коллаутов, апорта, «иди туда», трюков, способностей и размножения по команде

### Езда на существах
`riding/creature`: на некоторых мобов (лошади, гориллы, рапторы, крокодилы форка) можно сесть и управлять ими; смещения всадника по направлениям.

- **Код:** [`/datum/component/riding/creature`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/riding/riding_mob.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/mobs/riding.rs` поверх транспорта `crates/ss13_game/src/vehicles.rs`: приручённые корова, свинья, пони и ватный зверь становятся ездовыми (`tamed()` → `ridable`); перетащить себя на соседнего живого свободного моба — сесть (не сам на себя, никто не пристёгнут, не недееспособен, есть рука; поводок отпускается); шаги всадника — шаги моба с `vehicle_move_delay` (2 ds, пони 1.5, ватный зверь летает в космосе), ИИ моба на паузе (`AiPaused`, tg `TRAIT_AI_PAUSED`), всадник на 8/9/15 px выше, моб над ним лицом на юг; `ride_check` — лежащий моб сбрасывает всадника (паралич 1 с, сбивание 4 с), мёртвый роняет; сопротивление — слезть. Проверено: `tests/it/mobs.rs` `a_tamed_cow_is_ridden`. Нет: волков/пауков/голиафов (седло и лассо)/медведей/карпов/липеров/рапторов (их приручение или игровое управление не портированы — группы этих мобов), сдвигов всадника по x, усаживания другого моба, общих способностей, сброса вращением, roughrider, владельца у синдикатских пони

### Стаи и проход сквозь мобов
`swarming`: несколько мобов на одной клетке рассредоточиваются визуально и не мешают друг другу.

- **Код:** [`/datum/component/swarming`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/swarming.dm#L1)
- **BandaStation:** [`carp.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/space_fauna/carp/carp.dm#L23) — карпы роятся, проходят через столы и мобов
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/mobs/swarming.rs`: роящиеся мобы (карпы BandaStation 20×20, мыши и хомяки 16×16, пчёлы, гномы, змеи, спайдерлинги, выводки, молодые лобстросити 16×11 и др. по `Initialize`) на одной клетке смещаются на свой случайный пиксельный сдвиг и возвращаются, оставшись одни; `pass_flags` типа (`MobDef::pass_flags`, нужен `ss13-mapload convert`) — мобы с `PASSMOB` проходят сквозь мобов (`pass_flags_self = PASSMOB` у всех живых), с `PASSTABLE`/`PASSGRILLE` — сквозь столы и решётки (`pass_flags_self` объектов, `crates/ss13_game/src/bump.rs`; перевёрнутый стол снимает `PASSTABLE`, `tables.rs`). Проверено: `tests/it/mobs.rs` `carp_swarm_on_one_tile_and_cross_tables`. Нет: анимации сдвига (2 ds) — сдвиг мгновенный; клиентское предсказание шага не знает `pass_flags` (сервер поправляет)

### Конструктор питомца
Окно выбора и настройки личного питомца (собака, кошка, лиса, мелкие паразиты, попугай): тип, имя, пол, трюк, цвет переноски — для нейтральной черты станции «Приведите своего питомца на работу» (`/datum/station_trait/pet_day`): питомец в переноске выдаётся в руки при появлении на станции.

- **Код:** [`/datum/pet_customization`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/basic/pets/pet_designer.dm#L33); tgui: [`PetBuilder.tsx`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/tgui/packages/tgui/interfaces/PetBuilder.tsx)
- **BandaStation:** [`station_traits.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/balance/code/station_traits.dm#L11) — `pet_day` с весом 0; [`neutral_traits.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/station_traits/neutral_traits.dm#L577) — кнопка лобби, открывающая окно, удалена (`BANDASTATION REMOVAL - HTML Title Screen`; HTML-лобби показывает только `/datum/station_trait/job`)
- **Статус в ss13-rs:** ✅ не переносится — в BandaStation окно недостижимо: черта не выпадает, а даже принудительная не даёт кнопки, так что `GLOB.customized_pets` пуст и питомец не создаётся; в ss13-rs черта так же вне пула (`crates/ss13_game/src/station_traits.rs`, модульный комментарий). Если форк вернёт кнопку — нужны окно `PetBuilder`, переноска (`/obj/item/pet_carrier`) и `on_job_after_spawn`
