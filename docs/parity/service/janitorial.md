# Уборка и стирка
Грязь и её очистка, инвентарь уборщика, мокрый пол, стиральная машина, душ и раковины.

_«Грязь и пятна (cleanables)» описано в [../effects/decals.md](../effects/decals.md)._

### Механика очистки
Компонент очистки (швабра, мыло, тряпка, клинбот) по `do_after` смывает декали, кровь и отпечатки с тайла/предмета/моба; уборка даёт опыт навыка, ускоряющего её.

- **Код:** [`/datum/component/cleaner`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/cleaner.dm#L7), [`clean()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/cleaner.dm#L94), [`/datum/element/cleaning`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/elements/cleaning.dm#L1), [`/datum/skill/cleaning`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/skills/cleaning.dm#L1)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: `do_after` швабры и мыла, `wash()` с `clean_type` (тайл смывает свои cleanables, космоочиститель — всё на тайле); нет навыка уборки (модификатор всегда 1), пузырей, клинбота, мытья мобов (предметы теряют кровь, отпечатки и волокна — `crates/ss13_game/src/forensics/server.rs`)

### Швабра и ведро
Швабру мочат в ведре/тележке (вода из реагентов) и моют пол — очищает и делает пол мокрым; продвинутая швабра сама набирает воду. Ведро для швабры с водой.

- **Код:** [`/obj/item/mop`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/mop.dm#L1), [`/obj/item/mop/advanced`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/mop.dm#L77), [`/obj/structure/mop_bucket`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/structures/janitor.dm#L3)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: ведро (100 ед., открытая ёмкость, наполняется переливанием; раковин нет), правый клик шваброй смачивает её (15 ед.), мытьё за 1,5 с смывает при ≥1 ед. чистящего реагента, `expose` ×10 мочит пол, швабра теряет 1 ед.; продвинутая швабра не набирает воду сама

### Тележка уборщика
Тележка-ведро с местами для швабры, мусорного мешка, знаков, распылителя и заменителя ламп; таскается за собой.

- **Код:** [`/obj/structure/mop_bucket/janitorialcart`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/structures/janitor.dm#L53)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: работает как ведро (свой оверлей воды); мест для инструментов нет

_«Джанимобиль (pimpin' ride)» описано в [../vehicles/vehicles.md](../vehicles/vehicles.md)._

### Мокрый пол и скольжение
Мокрый пол (вода, мыльная пена, лёд, смазка) роняет бегущих (ходьба шагом защищает, кроме смазки), высыхает со временем; компонент скольжения у мыла, банановой кожуры, клоунских вещей.

- **Код:** [`/datum/component/wet_floor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/wet_floor.dm#L1), [`/datum/component/slippery`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/slippery.dm#L18), [`Slip()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/datums/components/slippery.dm#L187)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: `WetFloor` с `time_left_list` и `add_wet(min, add, max)`, высыхание по температуре воздуха каждую секунду, оверлей `wet_floor_static`; бегущий стоящий моб поскальзывается (0,5 с паралича BandaStation, нокдаун 6 с, 3 с daze), шагом — нет (`ClientIntent::ToggleMoveIntent`, `WALK_DELAY` 0,4 с); нет льда, смазки как источника, скольжения по тайлам, галош, скользких мыла/кожуры, конденсации пара; у клиента нет кнопки/клавиши ходьбы; перенесено из ../effects/meteors.md: флаги `slip` бананиевого метеора — скольжение `SLIDE` на 4 клетки и поскальзывание лёжа (`SLIP_WHEN_CRAWLING`); метеор зовёт `crate::janitor::try_slip(10 с)`

### Знаки «мокрый пол» и голобарьеры
Знак-предупреждение (носится как костюм, ставится на пол); голопроектор уборщика ставит голографические знаки мокрого пола.

- **Код:** [`/obj/item/clothing/suit/caution`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/clothing/suits/wetfloor.dm#L1), [`/obj/item/holosign_creator/janibarrier`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/holosign_creator.dm#L117), [`/obj/structure/holosign/barrier/wetsign`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/structures/holosign.dm#L166)
- **Статус в ss13-rs:** ✅ есть — знак носится в слоте костюма и ставится кликом на пол (`crate::inventory::place`); голопроектор уборщика (`crates/ss13_game/src/holosign.rs`) ставит до 12 плотных голобарьеров за 1 с, их пропускают идущие шагом и бессознательные/критические карбоны (`ss13_world::WalkPassable`/`PassesWalkBarriers`, синхронизация в `janitor.rs`, протаскивание в `pull.rs`); клиент не предсказывает проход (одна коррекция)

### Мыло
Мыло очищает тайл/моба/предмет быстрее швабры, расходуется (число использований по сорту: самодельное, NT, люкс, синдикат, омега); на полу скользкое.

- **Код:** [`/obj/item/soap`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/clown_items.dm#L14), [`should_clean()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/clown_items.dm#L152), [`/obj/item/soap/omega`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/clown_items.dm#L108)
- **BandaStation:** [`modular_bandastation/aesthetics/soap/code/soap.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/aesthetics/soap/code/soap.dm#L1) — свои спрайты мыла
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: чистит тайл/декаль за `cleanspeed` своего сорта, тратит использование и крошится; не скользкое, мобов не моет

### Космоочиститель и ранец уборщика
Распылитель space cleaner смывает пятна на расстоянии; ранец-бак уборщика с распылителем и режимом пены.

- **Код:** [`/obj/item/reagent_containers/spray/cleaner`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/reagents/reagent_containers/spray.dm#L184), [`/obj/item/watertank/janitor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/tanks/watertank.dm#L134)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: распылитель по соседнему тайлу выпускает `amount_per_transfer_from_this` (`VAPOR`): космоочиститель ≥1 ед. смывает тайл и всё на нём, вода мочит пол; нет облачка и дальности (кликов дальше соседнего тайла нет), ранца уборщика

### Мусорный мешок
Мешок собирает мелкий мусор с тайла кликом; синий мешок большей вместимости; вытряхивается в мусоропровод.

- **Код:** [`/obj/item/storage/bag/trash`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/storage/bags.dm#L27)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/storage.rs`: открывается и хранит предметы как обычное хранилище; сбора с тайла нет

### Метла
Двуручная метла сметает предметы с тайлов перед собой при ходьбе.

- **Код:** [`/obj/item/pushbroom`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/tools/janitorial/broom.dm#L4)
- **Статус в ss13-rs:** ✅ есть — `crates/ss13_game/src/janitor.rs`: использование в руке упирает метлу (нужна свободная вторая рука), с упёртой метлой каждый шаг сдвигает до 20 незакреплённых предметов с нового тайла дальше по ходу (`do_sweep`, стены и плотное не пускают), клик метлой сметает предметы кликнутого тайла по направлению взгляда; нет урона 12 в двух руках, джаустинга и опоры при ходьбе (`two_handed`, `jousting`, `walking_aid` не портированы)

_«Заменитель ламп» описано в [../power/lighting.md](../power/lighting.md)._

### Стиральная машина
Стирает одежду и предметы (цикл с водой), окрашивает их цветным предметом внутри (мелок и т.д.), можно залезть внутрь; разбирается.

- **Код:** [`/obj/machinery/washing_machine`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/machinery/washing_machine.dm#L176), [`wash_cycle()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/machinery/washing_machine.dm#L234), [`/obj/item/proc/dye_item()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/machinery/washing_machine.dm#L249), [`/atom/movable/proc/machine_wash()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/machinery/washing_machine.dm#L291)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/janitor.rs`: дверца открывается/закрывается рукой (открытие выкладывает загрузку), до 5 предметов внутрь вне боевого режима, правый клик по закрытой запускает цикл 20 с / уровень сервопривода, по окончании всё внутри `wash(CLEAN_WASH)`, спрайты `wm_*`; нет окрашивания (`dye_registry`, `dye_color`/`dying_key` не конвертируются), `machine_wash` шкур и костюма Иана, запихивания питомцев/людей, тряски; перенесено из medical/organs.md: стирка мозга (`brain/machine_wash`: гладкий мозг `-smooth`, `TRAIT_BRAINWASHING`)

### Душ и раковины
Душ моет и тушит стоящих под ним (температура воды настраивается, есть бак), раковина моет руки и предметы, наполняет ёмкости водой.

- **Код:** [`/obj/machinery/shower`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/structures/shower.dm#L29), [`/obj/structure/sink`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/structures/water_structures/sink.dm#L1)
- **Статус в ss13-rs:** ✅ есть — `crates/ss13_game/src/plumbing.rs`: раковина (100 ед., рециркулятор 0,5 ед./с) моет руки/лицо и предметы за 4 с по 5 ед., наполняет ёмкости, сливает (правый клик), мочит швабру; душ (бак 200 ед., пополнение 0,5 ед./с, включается рукой) каждую секунду моет тайл и всё на нём, обливает (тушит, мочит), ледяной/кипящий режим отвёрткой, режимы автоотключения мультитулом, по выключении мочит пол; нет тумана, звука, вантуза, рам (тесты `tests/it/plumbing.rs`)

### Ключ уборщика и доступ отдела с ключ-карты
Глава на устройстве авторизации ключ-картой нажимает «Grant Janitor Access» (откат 30 с, должность главы по карте): ключ уборщика временно получает доступ регионов его отдела.

- **Код:** [`ui_act "give_janitor_access"`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/security_levels/keycard_authentication.dm#L89), [`/obj/item/access_key`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/game/objects/items/tools/janitorial/janitor_key.dm#L4)
- **Статус в ss13-rs:** ✅ есть — кнопка «Grant Janitor Access» (`crates/ss13_game/src/keycard_client.rs`, `security_level/keycard.rs`: доступ `keycard_auth`, откат 30 с на устройство, ID в руке первым, должность трима — глава региона) шлёт регион всем ключам (`crates/ss13_game/src/janitor.rs`, `AccessKey`): ключ объявляет доступ, через 10 мин сбрасывает его; ключ на двери — 3 с поиска ключа, затем дверь открывается/закрывается, если её доступ входит в регион; нет логов расследований, осмотра ключа
