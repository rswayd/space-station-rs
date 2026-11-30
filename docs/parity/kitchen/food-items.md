# Семейства блюд
Готовые блюда и полуфабрикаты из `code/modules/food_and_drinks/food/` (~1100 типов), сгруппированные по файлам. Общая механика еды — в [food-mechanics.md](food-mechanics.md); выращенные плоды — см. ../botany/.

Во всех записях ниже ss13-rs берёт данные блюда из DM (`DmFood`: реагенты, укус, вкусы, мусор, нарезка, результат микроволновки) и умеет его есть, резать и греть в микроволновке; общие пробелы (запекание, жарка на гриле, крафт, foodtypes) перечислены в соответствующих файлах и здесь не повторяются.

### Хлеб, тосты и сэндвичи
Буханки режутся на ломтики, ломтики — основа сэндвичей и тостов; есть кастомный хлеб и сэндвичи (см. [recipes-crafting.md](recipes-crafting.md)), хлеб с начинкой-тайником.

- **Код:** [`/obj/item/food/bread`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/bread.dm#L3), [`/obj/item/food/breadslice`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/bread.dm#L29), [`/obj/item/food/sandwich`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/sandwichtoast.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`, `cooking.rs`: едятся, режутся, тесто запекается в хлеб в духовке (`bake_result`), тосты — на гриле; кастомный хлеб и сэндвичи — `custom_food.rs` (recipes-crafting.md), хлеб-тайник — `food_storage.rs` (food-mechanics.md); `crates/ss13_game/src/food_items.rs`: багет мима (`attack_self` при обете молчания: держит как меч — звук удара рапиры даже без силы, `TRAIT_CUSTOM_TAP_SOUND`; боевой багет — сила 20, блок 50% со звуком парирования; выпал из рук — обычный багет; подсказка в осмотре мимам), сэндвич смерти (`check_liked`: любят только с причёской Gelled Back в шортах-джортах, иначе `FOOD_ALLERGIC` — «Что это, черт побери, было?!» и мудлет токсичной еды; каждый укус «не так» — «съедено неправильно!» и болезнь `death_sandwich_poisoning`; осмотр — кислый привкус). Отвращение (`adjust_disgust`) осмотра — у disgust, food-mechanics.md; `suicide_act` сэндвича — общий механизм `suicide_act` предметов, ../items/misc-items.md

### Тесто
Тесто, сладкое тесто, лепёшки, пицца-основа: раскатываются скалкой, режутся, запекаются в духовке.

- **Код:** [`/obj/item/food/dough`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/dough.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs` (раскатка скалкой и нарезка, `processable`), `cooking.rs` (запекание в духовке, `bakeable`), `chem.rs` (`refresh_container`: реакции еды с `resulting_food_path` создают тесто, рисовое тесто, тесто для торта и пиццы мотыльков рядом с ёмкостью; данные — `ss13_reagents::ReactionDef::food`, нужен `ss13-mapload convert`)

### Бургеры
Около 40 видов бургеров от обычного до тематических (клоунский, бургер-призрак и др.); крафтятся из булки и начинки.

- **Код:** [`/obj/item/food/burger`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/burgers.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся; крафт — меню крафта (`crafting.rs`, recipes-crafting.md); призрачный бургер — `ghost_edible.rs` (food-mechanics.md) и `crates/ss13_game/src/food_items.rs` (`haunt`, раз в 2 с на полу: гремит цепью со звуком, «OoOoOoo.», шаг в случайную или свою сторону, мигание лампы в 4 клетках, звук «I see you», сгусток эктоплазмы со шлепком), безумный бургер (`SPT_PROB(2.5)` — зелёный дым). Имена «[жертва] burger» по материалу мяса (`subjectname`) — у кастомных материалов, food-mechanics.md; `suicide_act` супербайта — ../items/misc-items.md

### Пицца
Целые пиццы режутся на 6 кусков; есть особые (пицца-бомба в коробке — см. [storage-utensils.md](storage-utensils.md)).

- **Код:** [`/obj/item/food/pizza`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pizza.dm#L2), [`/obj/item/food/pizzaslice`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pizza.dm#L121)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: нарезка на куски и поедание; сырая пицца запекается в духовке (`cooking.rs`, `bake_result`); пицца-бомба и коробки — storage-utensils.md

### Торты, пироги и выпечка
Торты (режутся на куски), пироги, маффины, печенье, вафли, блины, пончики. Кремовый пирог при броске залепляет лицо кремом.

- **Код:** [`/obj/item/food/cake`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/cake.dm#L1), [`/obj/item/food/pie`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pie.dm#L1), [`/obj/item/food/pie/cream`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pie.dm#L60), [`/obj/item/food/muffin`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pastries.dm#L5), [`/obj/item/food/donut`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/donuts.dm#L3), [`/obj/item/food/pancakes`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/pancakes.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся и режутся, макание в напиток (`dunk`), запекание — `cooking.rs`; `crates/ss13_game/src/food_items.rs`: брошенный кремовый пирог (`splat`) — пятно, паралич 2 с (кроме `nostun`), размытие 2 с при голове, звук; крем на лице (`face_decal/splat`: у человека оверлей головы `creampie_human/_lizard/_monkey` на `BODY_FRONT_LAYER`, мудлет «Я весь в креме» −2 на 3 мин, у корги и ИИ — свой оверлей), смывается мытьём с `CLEAN_TYPE_BLOOD`; энергетический торт (кормление, поедание и удар в бою — 30 brute в голову цели и звук клинка, пацифист не может на других) и его кусок (укус — 18 brute в голову, пацифисту — «это опасно!»); моффин — один из трёх спрайтов и осмотр по любви к CLOTH; пончики: 30% посыпки при появлении (имя «sprinkled», спрайт `decorated_icon`, `donut2` в руке, +1 sprinkles, после крафта простой снова получает посыпку), начинка чаос- и желейных пончиков (+3), любовь охраны к пончикам — `medical/liver.rs`; блины — стопка до 10 (оверлеи со смещением, «stack of pancakes», осмотр по высоте и составу, едят верхний, инструмент — верхнему), сырой блин с черникой или шоколадом (имя, спрайт, результат гриля, подсказка в осмотре); печенье с предсказанием оставляет записку с мудростью (`trash_type`, `paperslip/fortune/Initialize`: случайная из `GLOB.wisdoms` — `service/paper.rs`). Воспоминания о брошенном пироге (`add_memory_in_range`) — ../mobs/mind.md; спрайт пончика в коробке (`in_box_sprite`) — ../items/storage.md (наборы «fancy»)

### Мясо и мясные блюда
Куски мяса разных существ (из гиббера, мясника), котлеты, стейки, отбивные, рыба, морепродукты; сырое мясо жарится на гриле/сковороде в стейк.

- **Код:** [`/obj/item/food/meat`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/meatslab.dm#L1), [`/obj/item/food/cubancarp`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/meatdish.dm#L6)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: нарезка мяса; жарка на гриле (`cooking.rs`, `grill_result`), фритюр; синтетическое мясо и имитация карпа из реакций (`chem.rs`); мясо из гиббера — `gibber.rs`; `crates/ss13_game/src/food_items.rs`: сырая котлета из куска мяса — «raw [кусок] cutlet» с красным оверлеем `rawcutlet_coloration`, стейк из микроволновки — «[мясо] steak», котлета — «[мясо] cutlet»; переименованная еда режется в «slice of …» (`created_by_processing`); кусок мяса голиафа, сгоревший в огне, — стейк голиафа (`burn()`, `fire.rs`). Разделка туш (`/datum/component/butchering`, в т.ч. лопатой из cargo/mining-equipment.md) — перенесена в ../combat/melee-weapons.md; имена человеческого мяса (`subjectname`/`subjectjob`) — кастомные материалы, food-mechanics.md; съедобная живая рыба и её филе (`/obj/item/fish/make_edible`, `add_fillet_type`) — ../service/fishing.md; корм рапторов (`raptor_food`) — ../mobs/basic-mobs-lavaland-icemoon.md (ранчо рапторов)

### Яйца
Яйца, варёные и жареные яйца, омлеты, шоколадные яйца; яйцо можно разбить о предмет или в посуду.

- **Код:** [`/obj/item/food/egg`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/egg.dm#L19), [`/obj/item/food/boiledegg`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/egg.dm#L235), [`/obj/item/food/friedegg`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/egg.dm#L203)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/kitchen.rs` (варка в микроволновке), `food.rs`: ПКМ яйцом (и мешком спор — в споровое яйцо) по грилю разбивает его на плите (`crack_egg`, жарится в глазунью по `grill_result`), брошенное яйцо оставляет пятно, с шансом 13% цыплёнка (`spawn_impact_chick`) и обливает реагентами то, во что попало, или пол (`thrown`, `reagents.expose(TOUCH)`); `crates/ss13_game/src/food_items.rs`: мелок одного из 8 цветов перекрашивает яйцо (`egg-[цвет]`, иначе «не принимает этот цвет»), клоунский штамп — одна из 16 клоунских рожиц и описание, ёмкость с водой — тухлое всплывает, свежее тонет; цыплята из брошенных яиц — не больше 50 за раунд (`MAX_CHICKENS`), 3% — джекпот до 4 с сообщением

### Сыр
Головки сыра режутся на дольки; есть особые сорта (моцарелла, творожный сыр, сыры мотыльков).

- **Код:** [`/obj/item/food/cheese`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/cheese.dm#L6)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: нарезка головки на дольки; головка сыра, творожный сыр и моцарелла появляются из реакций молока (`chem.rs`, `ReactionDef::food`)

### Донк-покеты
Готовая еда в упаковке, греется в микроволновке (тёплая версия добавляет омнизин).

- **Код:** [`/obj/item/food/donkpocket`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/donkpocket.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/kitchen.rs`, `cooking.rs`: разогрев в микроволновке и духовке в тёплую версию, `food.rs` (`warm_bonus`): тёплый получает омнизин холодного (6, у вкусовых 2); перегретый тёплый сгорает

### Супы, салаты, паста, мексиканская и прочие блюда
Супы в мисках (`bowled`), салаты в мисках, спагетти и макароны, буррито/тако/начос, овощные блюда, разное.

- **Код:** [`/obj/item/food/bowled`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/soup.dm#L1), [`/obj/item/food/salad`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/salad.dm#L3), [`/obj/item/food/spaghetti`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/spaghetti.dm#L2), [`/obj/item/food/tortilla`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/mexican.dm#L1), [`/obj/item/food/eggplantparm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/vegetables.dm#L1), [`/obj/item/food/watermelonslice`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/misc.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся; супы варятся в кастрюле на плите и лапша — там же (`crates/ss13_game/src/stove.rs`, реакции `/datum/chemical_reaction/food/soup`); салаты, буррито и прочее — меню крафта (`crafting.rs`, recipes-crafting.md); `crates/ss13_game/src/food_items.rs`: масло на палочке (стержень в брусок масла, «Будь у вас стержень…» в осмотре), подгоревшая каша (`badrecipe`) из готовки, микроволновки и гниения превращает 60–80% съедобных реагентов в `bad_food` и не жарится; чернильный мешок при броске (`splat`) — пятно чернил, слепота и спутанность до 3 с, чёрные чернила на лице, мудлет; любовь коронера к солёным огурцам — `medical/liver.rs`. Сок из ломтиков дыни/ананаса (`juice_typepath`) — у соковыжималки, cooking-machines.md; омлет на вилку (`forkload`) — у столовых приборов, storage-utensils.md

### Национальные кухни: ящеры, мотыльки, марсианская
Отдельные линейки блюд ящеров (Тизира), мотыльков и марсианской кухни с собственными ингредиентами и рецептами.

- **Код:** [`/obj/item/food/raw_tiziran_sausage`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/lizard.dm#L5), [`/obj/item/food/herby_cheese`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/moth.dm#L6), [`/obj/item/food/kimchi`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/martian.dm#L2)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся, `foodtypes` из `DmFood` и вкусы языков видов (`tongue_tastes`, food-mechanics.md); блюда готовятся в машинах и меню крафта (cooking-machines.md, recipes-crafting.md). Икра лунной рыбы в аквариуме (`generate_aquarium_appearance`) — ../service/fishing.md (аквариум)

### Снеки, сладости и упакованная еда
Чипсы, батончики, конфеты, вяленое мясо из торгоматов; консервы, которые надо открыть.

- **Код:** [`/obj/item/food/candy`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/snacks.dm#L5), [`/obj/item/food/chips`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/snacks.dm#L87), [`/obj/item/food/candy_corn`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/sweets.dm#L3), [`/obj/item/food/canned`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/packaged.dm#L4)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся, обёртка остаётся (`trash_type`); консервы открываются в руке (`open_can`: язычок, звук, спрайт `_open`, ёмкость открыта) и не едятся закрытыми

### Замороженные десерты
Мороженое-сэндвичи, фруктовый лёд, снежные конусы; мороженое в рожке — см. машину мороженого в [cooking-machines.md](cooking-machines.md).

- **Код:** [`/obj/item/food/icecreamsandwich`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/food_and_drinks/food/frozen.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/food.rs`: едятся; `crates/ss13_game/src/food_items.rs`: эскимо — укус четверть реагентов (`bite_states`), съедобная часть оверлеем своего `overlay_state` (11 типов) и меньше с каждым укусом, палочка — мусор; снежный рожок после крафта меняет 15 льда на 11 воды и +1 нутримента. Таяния в tg нет; мороженое в рожке — машина мороженого, cooking-machines.md
