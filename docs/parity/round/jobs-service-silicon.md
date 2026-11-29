# Профессии: сервис, ассистенты, синтетики
Сервис, ассистенты, ИИ и киборги, профессии станционных трейтов.

### Бармен
Бар, дробовик бармена.

- **Код:** [`/datum/job/bartender`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/bartender.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черта печени `bartender_metabolism` на печени (`LiverTraits`, `liver_has_trait`); скиллчип `drunken_brawler` из аутфита (`crate::skillchips::implant_outfit`); бар и дробовик — в ../kitchen/ и ../combat/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; эффекты чипов — `crate::skillchips` (../mobs/skills.md); награда за сервис и счёт выручки бара (`award_service`) — ../round/holidays-achievements.md; возраст на ID несовершеннолетнего бармена — нет возраста персонажа (../ui/preferences.md)

### Повар
Кухня.

- **Код:** [`/datum/job/cook`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/cook.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `crates/ss13_game/src/jobs/service.rs` (`pre_equip`): второй и следующие повара смены — трим «Повар» (`/datum/id_trim/job/cook`, `hudcook`, КПК по нему), фартук и кепка мима вместо кителя и колпака (`ServiceSpawns::cooks`); `after_spawn` (`crates/ss13_game/src/jobs.rs`): черта печени `culinary_metabolism`, `desensitized_base` 0,5 (`MindData::desensitized_level`); скиллчип `job/chef` из аутфита (`crate::skillchips::implant_outfit`); кухня — в ../kitchen/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; эффекты чипов — `crate::skillchips` (../mobs/skills.md) (и CQC шефа `under_siege` с картовыми `additional_cqc_areas`); награда за сервис (`award_service`) — ../round/holidays-achievements.md

### Ботаник
Гидропоника.

- **Код:** [`/datum/job/botanist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/botanist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; собственной логики у профессии в DM нет, гидропоника — `crates/ss13_game/src/botany/` (../botany/)

### Уборщик
Уборка, ведро, знаки.

- **Код:** [`/datum/job/janitor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/janitor.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит (ключ уборочной тележки), ID-трим и доступ; `crates/ss13_game/src/jobs/service.rs` (`pre_equip`): в День мусора (`GARBAGEDAY`, `crate::events::holidays`) — револьвер в рюкзаке и спидлоадер .357 в правом кармане; скиллчипы `job/janitor`, `disposals` из аутфита (`crate::skillchips::implant_outfit`); уборка — `crates/ss13_game/src/janitor.rs` (../service/). Нет (чужие группы): эффекты чипов — `crate::skillchips` (../mobs/skills.md)

### Клоун
Клоунская неуклюжесть, гудок, имя-клоун.

- **Код:** [`/datum/job/clown`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/clown.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит (радужная ID, имплант грустного тромбона — `crate::outfit::implant_outfit`), ID-трим и доступ; `crates/ss13_game/src/jobs/service.rs`: имя из `strings/names/clown.txt`, не занятое игроками (`spawn_name`: `post_equip` + `apply_pref_name` с выбором по умолчанию), фракция `clowns` (`crate::mobs::Faction`: свои для клоунских мобов) и `TRAIT_CLOWN_ENJOYER` (`FanTrait`, `post_spawn`), пять листов бананиума при трейте «Поставка бананиума» (`crate::station_traits::BANANIUM_SHIPMENT`, `pre_equip`); неуклюжесть (`make_clown_clumsy`, `/datum/mutation/clumsy`); `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`naive`), черта печени `comedy_metabolism`; скиллчип `job/clown`; гудок и обувь — `service/clown.rs`. Нет (чужие группы): своё имя из настроек персонажа (../ui/preferences.md); клоунская кровь на 1 апреля (../medical/blood.md); потребители `TRAIT_CLOWN_ENJOYER` (муд от значка, фан-HUD — ../mobs/quirks.md) и `TRAIT_NAIVE` (../mobs/mood.md); эффекты черт печени — ../medical/organs.md «Печень»; эффекты чипов — `crate::skillchips` (../mobs/skills.md)

### Мим
Обет молчания, невидимые стены, имя-мим.

- **Код:** [`/datum/job/mime`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/mime.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `crates/ss13_game/src/jobs/service.rs`: имя из `strings/names/mime.txt`, не занятое игроками (`spawn_name`), `TRAIT_MIME_FAN` (`FanTrait`); обет молчания (`grant_vow`: `MimeVow` — не говорит, не шепчет, не в рацию — и заклинание «Break Vow», `crate::spells::Spell::VowOfSilence`): каст спрашивает «Are you sure?», затем обет нарушен навсегда, муд `broken_vow`, +1 слот мима, кнопка исчезает (`break_vow`); книга мимики даёт обет и не-миму (`service/clown.rs`), заклинания мима — `spells/`. Проверено: `tests/it/service_jobs.rs`. Нет (чужие группы): своё имя из настроек персонажа (../ui/preferences.md); потребители `TRAIT_MIME_FAN` (../mobs/quirks.md); немые эмоции мима (../service/clown-mime.md)

### Капеллан
Выбор религии и божества, нуллрод из многих вариантов, святая вода, костюмы.

- **Код:** [`/datum/job/chaplain`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/chaplain/chaplain.dm#L1)
- **BandaStation:** [`chaplain_nullrod.dm#L52`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/chaplain/chaplain_nullrod.dm#L52) — нуллрод против вампиров
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` капеллана (`crate::service::chaplain_spawned`, `service/religion.rs`): Библия в рюкзак, первый — верховный жрец и выбирает религию, божество и Библию (шуточные религии с уроном мозга), следующие — жрецы существующей религии с нуллродом её формы и обращением секты; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`spiritual`), `desensitized_base` 0,5; скиллчип `entrails_reader`; нуллроды, святая вода, обряды — `crates/ss13_game/src/service/` (../service/). Нет (чужие группы): названия религии из настроек персонажа — спрашиваются в игре (../ui/preferences.md); потребители `TRAIT_SPIRITUAL` (../mobs/mood.md); эффекты чипов — `crate::skillchips` (../mobs/skills.md)

### Куратор
Библиотека, набор исследователя.

- **Код:** [`/datum/job/curator`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/curator.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; при спавне знает все языки и ничего не заблокировано (`grant_all`, `unblock`: `/datum/outfit/job/curator/post_equip`); `crates/ss13_game/src/jobs/service.rs` (`pre_equip`): первому куратору смены — вещательная камера в рюкзаке (`ServiceSpawns::camera_given`, камера — `devices/broadcast_camera.rs`); `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`tower_of_babel`) — иммунитет к проклятию Вавилонской башни (`crate::events::wizard::curse_of_babel`); библиотека — `service/library*.rs` (../service/)

### Психолог
Терапия, мудлеты.

- **Код:** [`/datum/job/psychologist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/psychologist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит (банки таблеток), ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черта печени `medical_metabolism`; скиллчип `job/psychology` из аутфита (`crate::skillchips::implant_outfit`); настроение — `crates/ss13_game/src/mood.rs` (../mobs/). Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; эффекты чипов — `crate::skillchips` (../mobs/skills.md)

### Ассистент
Профессия по умолчанию (overflow), разноцветные и гиммик-ассистенты.

- **Код:** [`/datum/job/assistant`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/assistant/assistant.dm#L6)
- **BandaStation:** [`assistant.dm#L73`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/assistant/assistant.dm#L73) — учёт лоадаута
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/jobs.rs`: профессия по умолчанию, спавн с аутфитом и ID-доступом; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черта печени `maintenance_metabolism`; `crates/ss13_game/src/jobs/service.rs` (`pre_equip`): праздничная шапка — 20% на каждый сегодняшний праздник со шляпой (`give_holiday_hat`, `ss13_mapload::jobs::HOLIDAY_HATS`); цветных комбинезонов нет и в BandaStation (`give_jumpsuit` выходит при сером `uniform` `/datum/outfit/job`, трейт цветных ассистентов — вес 0). Нет: гиммик-ассистентов (`get_outfit` по трейту `assistant_gimmicks` и 18 аутфитов `gimmick_assistants.dm`); нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### ИИ
Искусственный интеллект станции (законы, ядро).

- **Код:** [`/datum/job/ai`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/ai.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/silicon/mod.rs` (`join`), `silicon/ai.rs`: профессия играбельна — ядро на точке старта ИИ (первичная незанятая, иначе любая), законы, связь киборгов без ИИ с новым (`after_spawn`); механики ИИ — в ../silicon/

### Киборг
Киборг с модулями.

- **Код:** [`/datum/job/cyborg`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/cyborg.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/silicon/mod.rs` (`join`), `silicon/cyborg.rs`: профессия играбельна — тело киборга, привязка к ИИ, выбор модели; механики киборгов — в ../silicon/
