# Профессии: инженерия, медицина, наука, карго
Технические отделы станции.

### Старший инженер
Глава инженерии: продвинутые магнитные ботинки, чертежи.

- **Код:** [`/datum/job/chief_engineer`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/chief_engineer.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ, объявление главы; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`fast_tying`, `high_value_ransom`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`), черты печени `engineer_metabolism`, `royal_metabolism` на печени (`LiverTraits`, `liver_has_trait`); скиллчип `job/engineer` из аутфита (`crate::skillchips::implant_outfit`); чертежи и магбутсы — в шкафу СИ (../engineering/). Нет (чужие группы): память с ключом сервера сообщений (`after_spawn`: нет `/datum/memory` — ../mobs/mind.md, нет ключа сервера — ../comms/telecomms.md); эффекты черт печени — ../medical/organs.md «Печень»; `HEAD_OF_STAFF_MIND_TRAITS`: быстрое завязывание галстука (../items/clothing-gear.md) и ценный выкуп у пиратов (../antagonists/raiders.md)

### Инженер станции
Ремонт, питание, двигатель.

- **Код:** [`/datum/job/station_engineer`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/station_engineer.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `engineer_metabolism` на печени (`LiverTraits`, `liver_has_trait`); скиллчип `job/engineer` из аутфита (`crate::skillchips::implant_outfit`); двигатель и ремонт — в ../engineering/ и ../power/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Атмосферный техник
Атмосфера и пожаротушение.

- **Код:** [`/datum/job/atmospheric_technician`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/atmospheric_technician.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `engineer_metabolism` на печени (`LiverTraits`, `liver_has_trait`); скиллчип инженера по BandaStation (`crate::skillchips::implant_outfit`); атмосфера — в ../atmos/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Главврач
Глава медицины: гипоспрей, наладонный мед-HUD.

- **Код:** [`/datum/job/chief_medical_officer`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/chief_medical_officer.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ, объявление главы; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`fast_tying`, `high_value_ransom`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`), черты печени `medical_metabolism`, `royal_metabolism` на печени (`LiverTraits`, `liver_has_trait`), `desensitized_base` 0,5 (`MindData::desensitized_level`, муд от смертей); скиллчип `entrails_reader` из аутфита (`crate::skillchips::implant_outfit`); гипоспрей — предмет шкафа главврача (`crates/ss13_game/src/chem.rs`), мед-HUD — `records/medhud.rs`. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; `HEAD_OF_STAFF_MIND_TRAITS`: быстрое завязывание галстука (../items/clothing-gear.md) и ценный выкуп у пиратов (../antagonists/raiders.md)

### Врач
Лечение и хирургия.

- **Код:** [`/datum/job/doctor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/medical_doctor.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `medical_metabolism` на печени (`LiverTraits`, `liver_has_trait`), `desensitized_base` 0,5 (`MindData::desensitized_level`, муд от смертей); скиллчип `entrails_reader` из аутфита (`crate::skillchips::implant_outfit`); хирургия и лечение — в ../medical/ (`crates/ss13_game/src/medical/`). Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Парамедик
Спасение раненых по станции.

- **Код:** [`/datum/job/paramedic`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/paramedic.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `medical_metabolism` на печени (`LiverTraits`, `liver_has_trait`); других механик у профессии в DM нет. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Химик
Химия и лекарства.

- **Код:** [`/datum/job/chemist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/chemist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `medical_metabolism` на печени (`LiverTraits`, `liver_has_trait`); химия — в ../chemistry/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Коронер
Морг и вскрытия.

- **Код:** [`/datum/job/coroner`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/coroner.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`morbid`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`), черты печени `coroner_metabolism` на печени (`LiverTraits`, `liver_has_trait`), `desensitized_base` 0,5 (`MindData::desensitized_level`, муд от смертей); скиллчип `entrails_reader` из аутфита (`crate::skillchips::implant_outfit`); вскрытие — операция в ../medical/ (`medical/surgery/autopsy.rs`). Нет (чужие группы): потребители `TRAIT_MORBID` — скорость вскрытия и муд (../medical/surgery.md, ../mobs/mood.md); эффекты черт печени — ../medical/organs.md «Печень»

### Директор исследований
Глава науки: исследования, ИИ, роботы.

- **Код:** [`/datum/job/research_director`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/research_director.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ, объявление главы; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`fast_tying`, `high_value_ransom`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`), черты печени `royal_metabolism`, `ballmer_scientist` на печени (`LiverTraits`, `liver_has_trait`); скиллчипы `research_director` и `job/roboticist` из аутфита (`crate::skillchips::implant_outfit`); исследования — в ../science/, ИИ и киборги — в ../silicon/. Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; `HEAD_OF_STAFF_MIND_TRAITS`: быстрое завязывание галстука (../items/clothing-gear.md) и ценный выкуп у пиратов (../antagonists/raiders.md)

### Учёный
Исследования, ксенобиология, аномалии.

- **Код:** [`/datum/job/scientist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/scientist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): черты печени `ballmer_scientist` на печени (`LiverTraits`, `liver_has_trait`); «ужасный галстук» на шею с шансом 0,4% (`try_giving_horrible_tie`, `pre_equip`); исследования, ксенобиология, аномалии — в ../science/ (`crates/ss13_game/src/science/`). Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»

### Робототехник
Мехи, киборги, импланты.

- **Код:** [`/datum/job/roboticist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/roboticist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; скиллчип `job/roboticist` из аутфита (`crate::skillchips::implant_outfit`); других механик у профессии в DM нет (черт печени и разума у неё нет); мехи — `crates/ss13_game/src/mecha/`, киборги — `silicon/`, импланты — `implants/`, `medical/cyberimps.rs`

### Генетик
Генетика и мутации.

- **Код:** [`/datum/job/geneticist`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/geneticist.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; собственной логики у профессии в DM нет, генетика — в ../genetics/ (`crates/ss13_game/src/genetics/`)

### Квартирмейстер
Глава карго: заказы, бюджет.

- **Код:** [`/datum/job/quartermaster`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/quartermaster.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ, объявление главы; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`fast_tying`, `high_value_ransom`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`), черты печени `royal_metabolism` на печени (`LiverTraits`, `liver_has_trait`); консоль снабжения, экспресс-консоль, бюджет — в ../cargo/ (`crates/ss13_game/src/cargo/`). Нет (чужие группы): эффекты черт печени — ../medical/organs.md «Печень»; `HEAD_OF_STAFF_MIND_TRAITS`: быстрое завязывание галстука (../items/clothing-gear.md) и ценный выкуп у пиратов (../antagonists/raiders.md)

### Грузчик
Доставка заказов.

- **Код:** [`/datum/job/cargo_technician`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/cargo_technician.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; собственной логики у профессии в DM нет; шаттл снабжения, продажа, почта — в ../cargo/

### Шахтёр
Добыча на Лаваленде.

- **Код:** [`/datum/job/shaft_miner`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/jobs/job_types/shaft_miner.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; `after_spawn` (`crates/ss13_game/src/jobs.rs`): `mind_traits` (`detect_storm`) на разуме (`MindData::traits`, `crate::mind::has_mind_trait`); скиллчип `job/miner` из аутфита (`crate::skillchips::implant_outfit`); шахтёрское снаряжение, фауна и шаттл — `crates/ss13_game/src/mining/`, `mobs/lavaland/`, `mining_shuttles.rs` (../cargo/). Нет (чужие группы): предупреждения о буре вне её зоны по `TRAIT_DETECT_STORM` (`can_see_weather`, ../effects/weather.md «Жизненный цикл погоды»)

### Битраннер
Виртуальные домены за награды.

- **Код:** [`/datum/job/bitrunner`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/bitrunning/job.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ; собственной логики у профессии в DM нет, битраннинг — `crates/ss13_game/src/science/bitrunning/` (../science/)

### Исследователь (BandaStation)
Карго-профессия для исследования космоса.

- **Код:** [`/datum/job/explorer`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/jobs/code/job_types/explorer/job.dm#L1)
- **BandaStation:** [`modular_bandastation/jobs/code/job_types/explorer/job.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/jobs/code/job_types/explorer/job.dm#L1)
- **Статус в ss13-rs:** ✅ — `crates/ss13_game/src/jobs.rs`: профессия, аутфит, ID-трим и доступ (аутфит, трим и КПК форка); собственной логики у профессии в DM нет; экспедиции — в ../map/
