# Виды: список
Каждый вид или семейство видов: стартовые (включены в конфиге), особые и антагские. В ss13-rs вид — `crates/ss13_game/src/species/mod.rs`.

### Люди
Базовый вид без особенностей, тон кожи; `payday_modifier` 1.1.

- **Код:** [`/datum/species/human`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/humans.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: вид по умолчанию, `TRAIT_USES_SKINTONES`, `payday_modifier` 1.1; `crates/ss13_game/src/human.rs`: тело

### Фелиниды
Люди с кошачьими ушами и хвостом: боятся воды, ненавидимы собаками, особый язык и мозг; можно сделать генетикой.

- **Код:** [`/datum/species/human/felinid`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/felinid.dm#L2)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: органы (мозг, глаза, уши, язык, хвост кошки), черты, тон кожи; язык нэкомиметик (`ss13_chat::language`); мозг фелинида даёт `TRAIT_CATLIKE_INSTINCT` (приземление на ноги, `crates/ss13_game/src/multiz.rs` `on_z_impact`) и `TRAIT_WATER_HATER`: распылённая вода пугает (`incapacitate`, муд «watersprayed», `crates/ss13_game/src/janitor.rs`), душ расстраивает и отнимает стамину (`crates/ss13_game/src/plumbing.rs`). Спрайты ушей и хвоста — в species-core.md «Видовые особенности внешности» и medical/organs.md «Внешние органы»; травля собаками (`TRAIT_HATED_BY_DOGS`) — mobs/mob-ai.md «ИИ собак и кошек»; в такле кошка «набрасывается» (`crates/ss13_game/src/tackle.rs`); муд от стола и картонки — mobs/mood.md «Общие положительные и отрицательные муд-события»

### Церулеане
Люди-рыбы: рыбьи лёгкие, желудок, печень, язык; хвост-плавник даёт плавание.

- **Код:** [`/datum/species/human/cerulean`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/cerulean.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: рыбьи лёгкие, желудок, печень, язык, хвост-плавник (`/obj/item/organ/tail/fish/cerulean`), `payday_modifier` 0,9; жабры дышат водяным паром (`crates/ss13_game/src/breath.rs` `breathe_water`: кислород не нужен, пар меньше 16 кПа — удушье и алерт «Обезвоживание», пар становится CO2 и лечит 5 oxy; мокрому (`WetStacks`, `TRAIT_IS_WET`) пар не нужен; амфибийные лёгкие без пара дышат кислородом). Плавание хвоста, бонус набора рыбьих органов, спрайт хвоста, оверлей жабр и ракообразная речь жабр — medical/organs.md «Внешние органы»

### Ящеры (и эшвалкеры, сильверскейлы)
Холоднокровные (`coldmod` 1.5, `heatmod` 0.67), хвост, свой язык и печень. Эшвалкеры — обитатели Лаваленда, дышат его воздухом; сильверскейлы — иммунные к давлению с серебряной кожей.

- **Код:** [`/datum/species/lizard`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/lizardpeople.dm#L1), [`/datum/species/lizard/ashwalker`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/lizardpeople.dm#L103), [`/datum/species/lizard/silverscale`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/lizardpeople.dm#L142)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: `coldmod`/`heatmod`, пределы температуры, холоднокровие (`breath.rs`), органы и хвост (`medical/organs.rs`, виляние), кровь L, части тела с мутантным цветом; эшвалкеры с цифровыми ногами; сильверскейлы без дыхания, иммунны к давлению, серебряные; лавалендские лёгкие эшвалкеров (`crates/ss13_game/src/breath.rs` `BodyLife::adapt_to`): пороги от атмосферы Лаваленда этого раунда (`Atmos::atmos_gen`) — минимум кислорода, азота и плазмы = парциальное давление − 5 кПа, предел плазмы + её давление, предел CO2 = давление CO2 + 10, пороги BZ выше на давление BZ, миазмы не действуют, если они есть в воздухе; азот выдыхается как CO2 (`breathe_nitro`, алерт «Удушье (Нехватка N2)»). Рога, морды, гребни — species-core.md «Видовые особенности внешности»

### Моли
Крылья (планируют в невесомости), едят одежду, чувствительные к вспышкам глаза; своя группа крови.

- **Код:** [`/datum/species/moth`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/mothmen.dm#L1)
- **BandaStation:** [`modular_bandastation/species/code/human/species_type/moth.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/moth.dm#L1) — своя группа крови молей
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: части тела и глаза молей, урон частям ×1.15, органы, кровь молей (BandaStation); поедание одежды (`crates/ss13_game/src/species/moth.rs`): с `TRAIT_CLOTH_EATER` (вид или желудок моли) вне боевого режима одежда в руке, применённая к мобу, съедается через скрытую «закуску» (`/obj/item/food/clothing`: укусы по 1 ед. тканевых волокон со вкусом пыли и ворса, едой из `crates/ss13_game/src/food.rs`), каждый укус снимает 15 прочности одежды (`clothing/damage.rs` `consume_damage`: износ, разрыв), неразрушимую не едят; тканевые волокна в крови дают +15 питания за метаболизацию при сытости < 600 и забирают накопленное (+30) при исчезновении. Крылья и антенны (планирование в невесомости) — medical/organs.md «Внешние органы»; чувствительность глаз молей к вспышкам — medical/organs.md «Глаза»

### Эфириалы (и lustrous)
Светящиеся, питаются электричеством (желудок-батарея), `siemens_coeff` 0.5, сердце-кристалл воскрешает; lustrous — пиратский подвид с травмой «пророка».

- **Код:** [`/datum/species/ethereal`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/ethereal.dm#L1), [`/datum/species/ethereal/lustrous`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/ethereal.dm#L120)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/species/mod.rs`: `siemens_coeff` 0.5 (`wires.rs`), brute ×1.25, норма и пределы температуры, органы, кровь LE, части тела с цветом; lustrous без дыхания и давления; нет желудка-батареи, свечения, воскрешения сердцем, травмы «пророка»

### Плазмамены
Дышат плазмой, горят в кислороде без защитного костюма (энвиро-костюм и шлем в аутфите), без крови и ДНК, иммунны к радиации.

- **Код:** [`/datum/species/plasmaman`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/plasmamen.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: дышат плазмой (лёгкие `safe_plasma_min`, `breath.rs`), загораются вне герметичного костюма в кислороде, без крови и генов, `heatmod` 1.5, пределы температуры; при входе в раунд — `plasmaman_outfit` профессии (`equip_job_species_outfit`: энвиро-костюм, шлем, перчатки, маска профессии, баллон в кармане открыт; данные — `crates/ss13_mapload/src/jobs.rs` `Job::plasmaman_outfit`), без него — базовый `/datum/outfit/plasmaman` (`equip_species_outfit`). Плазма и порох в плазменной печени — medical/organs.md «Печень»

### Скреллы (BandaStation)
Вид форка: водные, не тонут, плавают, свои органы, головной карман (прячут предмет в щупальцах), язык курволиус; `payday_modifier` 1.5.

- **Код:** [`/datum/species/skrell`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/skrell.dm#L1)
- **BandaStation:** [`modular_bandastation/species/code/human/species_type/skrell.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/skrell.dm#L1) — весь вид
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: органы, части тела, кровь SK, `payday_modifier` 1.5, черты `TRAIT_NODROWN`/`TRAIT_SWIMMER` (их читатели — в своих группах); язык курволиус (`ss13_chat::language`). Головной карман и щупальца — органы скреллов в medical/organs.md «Внешние органы»

### Таяры (BandaStation)
Вид форка: кошачьи, кошачьи инстинкты (приземляются на ноги), ненавидимы собаками, лучше переносят холод (`coldmod` 0.7), свои органы и аксессуары.

- **Код:** [`/datum/species/tajaran`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/tajaran.dm#L1)
- **BandaStation:** [`modular_bandastation/species/code/human/species_type/tajaran.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/tajaran.dm#L1) — весь вид
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: `coldmod` 0.7, `heatmod` 1.3, пределы температуры, органы и хвост (`medical/organs.rs`), части тела с цифровыми ногами, `payday_modifier` 0.9; `TRAIT_CATLIKE_INSTINCT`: при падении с уровня приземляется на ноги — урон ×1,66 без сбивания с ног и замедление на 2 с за уровень (`crates/ss13_game/src/multiz.rs`, `LandedOnFeet`), с фрираннингом — замедление вместо переката, в такле «набрасывается» (`tackle.rs`). Маркировки — species-core.md «Видовые особенности внешности»; травля собаками — mobs/mob-ai.md «ИИ собак и кошек»

### Вульпканины (BandaStation)
Вид форка: лисоподобные, свои органы (острый нюх/слух), язык канилунц; `payday_modifier` 0.8.

- **Код:** [`/datum/species/vulpkanin`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/vulpkanin.dm#L1)
- **BandaStation:** [`modular_bandastation/species/code/human/species_type/vulpkanin.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/species/code/human/species_type/vulpkanin.dm#L1) — весь вид
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: органы и хвост (`medical/organs.rs`), части тела с цифровыми ногами, пределы температуры, `payday_modifier` 0.8. Маркировки — species-core.md «Видовые особенности внешности»; нюх (`/datum/action/cooldown/sniff` мозга) и `TRAIT_GOOD_HEARING` ушей — medical/organs.md «Видовые органы форка»

### Желеобразные (джелли, слаймолюди, люминесцентные, звездочёты)
Без сердца, любят токсины (лечатся ими), уязвимы к холоду, регенерируют конечности из объёма крови. Слаймолюди переключаются между телами, люминесцентные используют экстракты слаймов, звездочёты общаются телепатически.

- **Код:** [`/datum/species/jelly`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/jellypeople.dm#L8), [`/datum/species/jelly/slime`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/jellypeople.dm#L215), [`/datum/species/jelly/luminescent`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/jellypeople.dm#L526), [`/datum/species/jelly/stargazer`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/jellypeople.dm#L716)
- **BandaStation:** [`code/modules/mob/living/carbon/human/species_types/jellypeople.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/jellypeople.dm#L368) — SSD-индикатор при смене тел
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/species/mod.rs`: без сердца, `TRAIT_TOXINLOVER` (токсины лечат, `health.rs`), `coldmod` 6, burn ×0.5, слизистая кровь, лёгкие без вреда от плазмы; нет регенерации конечностей, смены тел, экстрактов (сюда же из ../chemistry/reagent-families.md: энергизированное желе сокращает `extract_cooldown` люминесцента на 1 с × коэффициент × секунды), телепатии

### Мухолюди
Каждый орган — мушиный; рвота при еде, едят с пола, жужжащая речь; результат несчастного случая с телепадом.

- **Код:** [`/datum/species/fly`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/flypeople.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: мушиные органы (`mutant*`) и части тела, мясо. Поведение мушиных органов (рвота после еды у желудка, жужжание и язык у языка, бонус набора органов) — medical/organs.md «Желудок», «Язык и голосовые связки»

### Подолюди (podpeople)
Растения: лечатся на свету, вянут в темноте, безопасны для растительных ядов, уязвимы к жаре; рождаются из семян реплики.

- **Код:** [`/datum/species/pod`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/podpeople.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: органы, burn ×1.25, `heatmod` 1.5, кровь-вода, черты; фотосинтез частей тела (`crates/ss13_game/src/species/pod.rs`: раз в секунду питание от света, лечение 0,5 brute/burn/tox/oxy на светлом тайле, 1 brute при голоде, коэффициент по числу частей тела); `TRAIT_PLANT_SAFE` защищает от обратного удара растений (`crates/ss13_game/src/botany/unique.rs`). Яд «Plant-B-Gone» печени подолюдей — medical/organs.md «Печень»; рождение из семян реплики — botany/produce.md

### Гриболюди
Не дышат, иммунны к вспышкам, ночное зрение, свой боевой стиль «грибной удар», шляпка.

- **Код:** [`/datum/species/mush`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/mushpeople.dm#L3)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: без дыхания, запрет слотов (`no_equip_flags`, `inventory.rs`), burn ×1.25. Грибной удар (`/datum/martial_art/mushpunch`) и его выдача виду (`on_species_gain`: `teach` с `locked_to_use`) — combat/martial-arts.md «Прочие стили»; шляпка — species-core.md «Видовые особенности внешности»; ночное зрение глаз — medical/organs.md «Глаза»

### Улиткообразные
Не скользят, раковина-рюкзак, оставляют слизь, `siemens_coeff` 2, медленные.

- **Код:** [`/datum/species/snail`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/snail.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: `siemens_coeff` 2, burn ×2, `coldmod` 0.5, кровь S; `TRAIT_NO_SLIP_ALL` (не скользят, `crates/ss13_game/src/janitor.rs` `try_slip`); раковина-рюкзак с `TRAIT_NODROP` на спине при получении вида, при потере вида высыпается и удаляется; печень улитки (`crates/ss13_game/src/species/snail.rs`): замедление +6, лёжа ползут на 7 быстрее и оставляют смазку (`lube_walking`, 2 с). Ожог солью от печени улитки — medical/organs.md «Печень»

### Скелеты
Не дышат, без крови, легко теряют конечности и прикрепляют их обратно, иммунны к холоду/жаре/радиации, лечатся молоком.

- **Код:** [`/datum/species/skeleton`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/skeletons.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: без дыхания и крови, иммунны к холоду, жаре, давлению и токсинам; легко теряют конечности (`TRAIT_EASYDISMEMBER`, `medical/wounds/roll.rs`) и вставляют их обратно рукой (`TRAIT_LIMBATTACHMENT`, `crates/ss13_game/src/medical/bodyparts.rs` `hand_attach`); молоко лечит костяную печень (`bone_liver`: 1,25 brute и burn в секунду, излишек сверх 50 ед. стекает). Костоломный сок и заживление ран молоком (`on_xadone`) — medical/organs.md «Печень»

### Тени (shadowpeople)
Лечатся во тьме и горят на свету; основа антага «Кошмар» (`/datum/species/shadow/nightmare`, см. ../antagonists/).

- **Код:** [`/datum/species/shadow`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/shadowpeople.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: без дыхания и крови, burn ×1.5; `nyxosynthesis` частей тела: 1 brute и 1 burn в секунду на свету, лечение 0,5 во тьме (`crates/ss13_game/src/antag/nightmare.rs` `nightmare_life`, общий с Кошмаром)

_«Зомби» описано в [../antagonists/zombies.md](../antagonists/zombies.md)._

### Вампиры
Пьют кровь вместо еды, не дышат, горят от святой воды и в капелле, клан крови; в форке — правки питания.

- **Код:** [`/datum/species/human/vampire`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/vampire.dm#L7)
- **BandaStation:** [`code/modules/mob/mob.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/mob.dm#L1503) — вампиры не насыщаются обычной едой (антаг-версия — `modular_bandastation/vampire`, см. ../antagonists/)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/species/mod.rs`: вампирское сердце, кровь V, черты; Жажда (`crates/ss13_game/src/species/vampire.rs`, каждый тик `SSmobs`): в гробу лечит 2 brute/burn (органические части), toxin и oxy в секунду, вне гроба теряет 0,125 крови в секунду и рассыпается в прах на `BLOOD_VOLUME_SURVIVE`, в капелле горит (10 burn и 3 стака огня в секунду, поджог). Нет: клыков (`/obj/item/organ/fangs/vampire`: нет слота органа — потому нет их `TRAIT_NOBREATH`/`TRAIT_NOHUNGER`/`TRAIT_DRINKS_BLOOD`), осушения жертвы (действие клыков), прокусывания пакетов крови, HUD уровня крови, кланов (выбор в префах), альбиносной кожи; чеснок и серебро — в своих группах (химия, материалы)

### Големы
Каменные: без крови, дыхания, крита и голода, иммунны к лаве; едят минералы для разных бонусов; создаются с шахтёрских шаблонов.

- **Код:** [`/datum/species/golem`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/golems.dm#L2)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/species/mod.rs`: урон ×0.5, без дыхания, крови, мягкого крита (`TRAIT_NOSOFTCRIT`), `siemens_coeff` 0.01, запрет слотов, `TRAIT_LAVA_IMMUNE` (`crates/ss13_game/src/lava.rs`, `weather.rs`); оболочки големов — `golems.rs`; нет поедания минералов и их бонусов, питания как здоровья и пересборки

### Андроиды
Полностью роботизированные тела: не дышат, без крови, голода и ДНК, иммунны к передозу.

- **Код:** [`/datum/species/android`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/android.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: роботизированные части (×0.8), без дыхания, крови, голода, генов, иммунны к температуре, давлению и токсинам, масло вместо крови; `TRAIT_OVERDOSEIMMUNE` — нет передоза и очков зависимости (`crates/ss13_reagents/src/metabolism.rs` `Body::overdose_immune`, `crates/ss13_game/src/chem.rs`); `TRAIT_LIMBATTACHMENT` — `medical/bodyparts.rs` `hand_attach`

### Абдукторы
Серые пришельцы-антаги: без еды, дыхания, крови, телепатическая речь, HUD абдукторов.

- **Код:** [`/datum/species/abductor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/abductors.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: без еды, дыхания и крови, без сердца, желудка и лёгких, черты. Телепатия команды (язык абдукторов) и HUD абдукторов — antagonists/abductors.md

### Дуллаханы
Голова отделена от тела и носится в руке; видят и говорят через неё.

- **Код:** [`/datum/species/dullahan`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/dullahan.dm#L1)
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/species/mod.rs`: органы и черты; нет отделённой головы

### Духи и призраки (spirit)
Летающие бесплотные тела без крови и ДНК (для админ-событий, ролей).

- **Код:** [`/datum/species/spirit`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/ghost.dm#L2), [`/datum/species/spirit/ghost`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/ghost.dm#L88)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: без крови и генов, запрет обуви, спрайты без ног; `TRAIT_MOVE_FLYING` — летают (`crates/ss13_game/src/multiz.rs` `flies`: не падают в открытый космос, не скользят, конвейеры не тащат). Прохождение сквозь стены призрака (`movement_type = PHASING` мозга призрака) — medical/organs.md «Мозг как орган»

### Обезьяны
Вид `monkey` для мартышек: маленькое тело, ползают по вентиляции без одежды, не умеют читать и пользоваться сложными инструментами; превращение генетикой.

- **Код:** [`/datum/species/monkey`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/species_types/monkeys.dm#L3), [`monkey.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/mob/living/carbon/human/monkey.dm#L1)
- **Статус в ss13-rs:** ✅ реализовано — `crates/ss13_game/src/species/mod.rs`: датум вида (органы, хвост обезьяны, части тела, запрет слотов, `TRAIT_LESSER_HUMANOID`); превращение — `crates/ss13_game/src/transform.rs` (mobs/life-and-health.md), вентиляция — mobs/movement.md. Неграмотность и неумение пользоваться сложными инструментами (мозг примата без `TRAIT_LITERATE`/`TRAIT_ADVANCEDTOOLUSER`) — medical/organs.md «Мозг как орган»
