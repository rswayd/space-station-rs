# Бумаги и канцелярия
Бумага, ручки, печати, папки и прочая канцелярия из `code/modules/paperwork` и fork-модпака `paperwork`.

### Лист бумаги
Бумагу пишут ручкой/мелком в tgui-окне (Markdown, ограничение длины, поля ввода `[___]`), её читают, ставят печати, складывают в самолётик (Alt+клик), сжигают. Цвет и шрифт текста зависят от инструмента.

- **Код:** [`/obj/item/paper`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L15), [`ui_act()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L594), [`add_raw_text()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L176), [`/datum/paper_input`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L738); tgui: [`PaperSheet`](https://github.com/ss220club/BandaStation/tree/ce5b1f159748db35281bd3b673551598807f4a0b/tgui/packages/tgui/interfaces/PaperSheet)
- **BandaStation:** [`modular_bandastation/paperwork/code/paperwork.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/paperwork/code/paperwork.dm#L10) — `replace_text_keys()`: ключи `[name]`, `[age]`, `[sign]`, `[time]`, `[date]`, `[station_name]`, `[bank_id]`, `[job]`, `[department]`, `[species]`, `[gender]` в шаблонах бумаги подставляются данными игрока
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/service/paper.rs`: `Paper` (входы с шрифтом/цветом/жирностью, печати), чтение в руке и осмотром рядом (`examined`, «Alt-click … paper plane», «too far away») — окно `PaperSheet` (`crates/ss13_game/src/service/client.rs`), ручка/мелок пишут через `can_write` (грамотность, свет или ночное зрение, гравитация для ручек), лимит `MAX_PAPER_LENGTH` 5000, иконка `paper_words` (кроме `show_written_words = FALSE`), звук `writing_pen`; ключи BandaStation в написанном (`[name]`, подпись `[sign]`, `[job]`… — `crates/ss13_game/src/service/blanks.rs` `replace_text_keys`), поля `[input_field]`: список «в конец / поле N» и автозаполнение поля `autofill_type` значением пишущего; текст поля — дочерний вход (`PaperInput::fill_field`); горячий предмет поджигает бумагу (`burn_on_item_ignition`), горит в огне (`fire_act`) до пепла (`crates/ss13_game/src/fire.rs` `item_ash`), горящую не прочесть; самолётик по Alt+клику (`crates/ss13_game/src/service/office.rs`); апрельские «HONK»-листы с гудком (`honkspam`); `write_printed` для распечаток. Нет: окно `PaperSheet` не порт 1:1 (текст без рендера markdown/HTML, многострочный prompt вместо поля tgui, печати без места и поворота), нет noticeboard; verb «Rename paper» — нет объектных verb'ов в порте (группа клиента/verbs); показ бумаги в камеру — группа камер; ожог руки о горящую бумагу — компонент `burning` группы огня

### Готовые бумаги и инструкции
Предзаполненные листы на карте: SOP, инструкции по работе, записки, мятая и окровавленная бумага.

- **Код:** [`/obj/item/paper/fluff/sop`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper_premade.dm#L5), [`/obj/item/paper/crumpled`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L903)
- **BandaStation:** [`modular_bandastation/objects/code/items/papers.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/objects/code/items/papers.dm#L2) — бумаги ЦК на русском
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_mapload/src/service.rs` (`DmService.text` из `default_raw_text`, правки карты; экранированные `\[`/`\]` — обычные скобки; `show_written_words` → `hide_words`) → первый вход `Paper` с подставленными ключами `replace_text_keys` без пользователя (`crates/ss13_game/src/service/paper.rs` `add_parts`), мятые/окровавленные/грязные листы без `_words`. Нужен `ss13-mapload convert`. Строки-выражения (`[GLOB.deity]` правил honorbound — группа религии; коды сейфов away-миссий и руин, тексты из `Initialize` руин — группы руин) в дамп не попадают

### Ручки
Ручки разных цветов, четырёхцветная, перьевая, невидимые чернила, угольный стилус; клик в руке щёлкает колпачком. Ручки можно метнуть/воткнуть (embedding).

- **Код:** [`/obj/item/pen`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/pen.dm#L13), [`/obj/item/pen/fourcolor`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/pen.dm#L125), [`/obj/item/pen/fountain`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/pen.dm#L154)
- **BandaStation:** [`code/modules/paperwork/pen.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/pen.dm#L158) — читаемый шрифт перьевой ручки; [`modular_bandastation/objects/code/items/pen.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/objects/code/items/pen.dm#L1) — капитанская ручка
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/paper.rs`: ручки пишут своим цветом и шрифтом (синяя, красная, невидимая, угольная, survival, перьевая/капитанская — читаемый шрифт BandaStation), четырёхцветная переключается в руке (звук, описание, красная летит быстрее), мелки пишут жирно цветом мелка; щелчок ручкой в руке (`transforming`: `_retracted`, звук `pen_click`, щёлкнутая тупая и не пишет), ручки без гравитации не пишут (кроме перьевых и угольной), укол ручкой без силы через `try_inject` (`pen_stab`), Alt+клик по капитанской ручке — радиал скинов (`/datum/atom_skin/cap_pen`, один раз); застревание — `crates/ss13_game/src/embedding.rs`, поворот головки — `crates/ss13_game/src/antag/uplink.rs`. Перенесено: энергокинжал и сонная ручка — [uplink.md](../antagonists/uplink.md); ручки в пенных дротиках (`dart_insert`) — [ammo-projectiles.md](../combat/ammo-projectiles.md); разделка капитанской ручкой (`butchering`) — [melee-weapons.md](../combat/melee-weapons.md) Перенесено из [../items/closets.md](../items/closets.md) «Замки и доступ»: общее переименование ручкой (`/datum/element/tool_renaming` у всех `UNIQUE_RENAME`, в т.ч. шкафов) — у папок и рам турелей своё, общего нет; оттуда же ждёт маяк слежения (`/obj/item/beacon`, ../items/devices.md «Маяки»)

### Печати
Штампы глав, «Одобрено»/«Отказано», юриста и др. ставятся на бумагу в tgui-окне листа в выбранное место с поворотом.

- **Код:** [`/obj/item/stamp`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/stamps.dm#L1), [`/obj/item/paper/proc/add_stamp()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L205), [`/datum/paper_stamp`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L862)
- **BandaStation:** [`modular_bandastation/objects/code/items/stamp.dm`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/modular_bandastation/objects/code/items/stamp.dm#L1) — печати представителя NT, магистрата, ТСФ, СССП
- **Статус в ss13-rs:** 🟡 частично — `crates/ss13_game/src/service/paper.rs`: печать на бумаге ставится сразу (без выбора места и поворота в окне), до `MAX_PAPER_STAMPS` 30, первые 5 — оверлеи `paper_<icon_state>` со сдвигом, звук; в окне печати перечислены по имени. Нет: размещения печати в окне `PaperSheet`; печать-хамелеон — аплинк

### Планшет (clipboard)
Держит стопку бумаг и ручку; бумагу на верху можно писать и подписывать, не вынимая (tgui `Clipboard`).

- **Код:** [`/obj/item/clipboard`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/clipboard.dm#L21); tgui: [`Clipboard.tsx`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/tgui/packages/tgui/interfaces/Clipboard.tsx)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/office.rs`: бумаги внутри (последняя — сверху), одна ручка; бумага прикрепляется, ручка вставляется, прочее применяется к верхней бумаге; в руке список вместо tgui `Clipboard`: прочитать, писать ручкой планшета, вынуть, наверх, вынуть ручку; оверлеи верхнего листа, `clipboard_pen`, `clipboard_over`; планшет на бумаге подбирает её (без скинов-перекраски)

### Папки
Цветные папки хранят бумаги и фото (tgui `Folder`); секретные документы и папки Синдиката — цели краж.

- **Код:** [`/obj/item/folder`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/folders.dm#L1), [`/obj/item/folder/documents`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/folders_premade.dm#L21); tgui: [`Folder.tsx`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/tgui/packages/tgui/interfaces/Folder.tsx)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/office.rs`: держат бумаги, фото, секретные документы и отдельские документы (`folder_insertables`, и папка, кликнутая по ним; звук подбора), премейд-папки создаются с документами/древними бумагами (`FOLDER_CONTENTS`), в руке список «прочитать / осмотреть фото / вынуть» вместо tgui `Folder`, правый клик пустой рукой вынимает первое, осмотр «Right-click to remove …», оверлей `folder_paper`; ручка переименовывает (`tool_renaming`: «folder - 'имя'», сброс), нож/кусачки режут пустую на картон, горячий предмет поджигает; при уничтожении неуничтожимое содержимое выпадает (`folder_destroyed`). Документы — цели краж — группа антагонистов

### Конфиденциальный конверт (paper biscuit)
Запечатанный конверт с бумагой; вскрывается необратимо. Вариант с кодом сейфа запасной ID капитана.

- **Код:** [`/obj/item/folder/biscuit`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper_biscuit.dm#L1), [`/obj/item/folder/biscuit/confidential/spare_id_safe_code`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper_biscuit.dm#L111)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: `Biscuit` — папка, запечатанная не принимает и не отдаёт бумаги («open first!»), вскрытие в руке через alert необратимо (звук, `_cracked`, оверлей `paperbiscuit_paper` только вскрытой), `unsealed` запечатывается один раз; карточки кода сейфа запасной ID создают свой листок (код `[REDACTED]`: сейфа запасной ID в порте нет)

### Лоток с бумагой
Выдаёт новые листы (и ручку, если вложена); варианты из натуральной бумаги и с копиркой.

- **Код:** [`/obj/item/paper_bin`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paperbin.dm#L3), [`/obj/item/paper_bin/carbon`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paperbin.dm#L272)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/paper.rs`: 30 листов, пустая рука берёт сначала ручку, затем верхний лист (вложенный или новый лист типа лотка; апрельские HONK-листы), бумага и ручка кладутся внутрь, лоток с карты забирает ручку со своей клетки; оверлеи — лист на каждые 8 и верхний со ступенькой, оверлеи верхнего, край, ручка, `paper_bin0` пустой; обвал стопки на пределе оверлеев; осмотр числа листов; перетаскивание на себя поднимает (`drag_pickup`, `crates/ss13_game/src/drag.rs`); огонь сжигает листы; натуральная пачка: не берёт копирку, острым предметом 1 с режется шнур (пачка рассыпается, шнур — 2 кабеля), пустая или уничтоженная рассыпается, сгорает целиком

### Копировальная бумага
Лист с копиркой: написанное отрывается как копия.

- **Код:** [`/obj/item/paper/carbon`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/carbonpaper.dm#L1), [`/obj/item/paper/carbon_copy`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/carbonpaper.dm#L50)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: `CarbonPaper` — один раз отрывается копия `carbon_copy` «Copy - имя» (текст, печати) в руки, лист становится `paper`/`paper_words`, дальше складывается в самолётик; отличие: отрыв по Alt+клику по листу в руке (правый клик по слоту руки в порте не перехватывается)

### Бумажный самолётик
Сложенная бумага метается и может попасть в глаз; синдикатский вариант острее.

- **Код:** [`/obj/item/paperplane`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paperplane.dm#L1), [`/obj/item/paper/proc/make_plane()`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper.dm#L325)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/office.rs`: Alt+клик по бумаге (в руке или рядом) складывает самолётик (в руку, если рядом) с цветом бумаги и случайным сдвигом, оверлеи `paperplane_<печать>`, вид копирки `paperplane_carbon`; в руке разворачивается обратно, печать ставится на бумагу внутри, ручка — «unfold first»; брошенный попадает человеку в незакрытые глаза (2%, синдикатский 100%: размытие, урон глазам, паралич 4 с, крик — `plane_hit`, `crates/ss13_game/src/throw.rs`); горит (свой оверлей огня). `TRAIT_PAPER_MASTER` (складывание синдикатского, ловля) — оригами-набор аплинка, [uplink.md](../antagonists/uplink.md)

### Резак для бумаги
Режет бумагу на полоски (записки, предсказания); лезвие снимается.

- **Код:** [`/obj/item/papercutter`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper_cutter.dm#L1), [`/obj/item/paper/paperslip`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paper_cutter.dm#L180)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: `PaperCutter` с лезвием `cutterblade` внутри; бумага вставляется (кроме листков, памфлетов, holy writ), отвёртка фиксирует/освобождает лезвие, Alt+клик вынимает бумагу, иначе незакреплённое лезвие, правый клик пустой рукой режет на два `paperslip` (звук, оверлеи `paper`/`cutter_overlay`); нет пореза неуклюжего (нет трейта clumsy)

### Картотеки
Шкафы хранят бумаги и папки (tgui `FilingCabinet`); шкафы СБ, медбея и отдела кадров в начале раунда печатают записи экипажа / трудовые контракты.

- **Код:** [`/obj/structure/filingcabinet`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/filingcabinet.dm#L13), [`/obj/structure/filingcabinet/security`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/filingcabinet.dm#L125), [`/obj/structure/filingcabinet/employment`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/filingcabinet.dm#L185); tgui: [`FilingCabinet.tsx`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/tgui/packages/tgui/interfaces/FilingCabinet.tsx)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: `FilingCabinet` принимает предметы меньше normal (с карты — мелочь со своего тайла), вне боевого режима прочее отказывает, пустая рука — список содержимого вместо tgui `FilingCabinet` (вспышка `-open`), гаечный ключ правым кликом 2 с крепит/открепляет; шкафы СБ/медбея при первом открытии печатают рапшиты (`SR-N`) и медкарты из манифеста; нет телекинеза

### Трудовой контракт
Контракт на члена экипажа, хранится в картотеке отдела кадров.

- **Код:** [`/obj/item/paper/employment_contract`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/contract.dm#L3)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: шкаф отдела кадров при открытии кладёт `employment_contract` «paper- имя employment contract» с текстом tg на каждую запись `Manifest.locked`, ещё не подшитую (так же и поздние входы, как `AddEmploymentContract`)

### Ручной этикетировщик
Наклеивает на предмет ярлык (переименование в «name (label)»), заправляется рулоном.

- **Код:** [`/obj/item/hand_labeler`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/handlabeler.dm#L2), [`/obj/item/hand_labeler_refill`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/handlabeler.dm#L147)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/paper.rs`: включение в руке спрашивает текст (до 42 символов), включённый клеит метку (`Labels`: ` (метка)` к имени, спрайт `label` в месте курсора; лимит 64, 30 меток, рулон-заправка, мобов не метит); по помеченному включённый переименовывает метки, выключенный срывает (звук `poster_ripped`), мытьё снимает их (`crates/ss13_game/src/janitor.rs`); осмотр остатка меток и «It has a label…»; этикетировщик киборга (только киборгу, рулон восполняется из ячейки по 50 за метку)

### Отдельские документы для карго
Документы отделов, которые нужно заверить печатью соответствующего главы; проданные с верной печатью дают деньги карго, без неё — штраф.

- **Код:** [`/obj/item/paperwork`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paperwork.dm#L13), [`/obj/item/paperwork/photocopy`](https://github.com/ss220club/BandaStation/blob/ce5b1f159748db35281bd3b673551598807f4a0b/code/modules/paperwork/paperwork.dm#L216)
- **Статус в ss13-rs:** ✅ готово — `crates/ss13_game/src/service/stationery.rs`: `Paperwork` — печать нужного главы (по подтипу; древние — случайный глава) завершает документ оверлеем `paper_stamp-*`, чужая печать отказывает, VOID аннулирует фотокопию; при подробном осмотре (`examine_more`) глава своей должности читает детали, остальные — чья это работа или что уже проштамповано, у фотокопии — пометки копии; ксерокс копирует их (10 листов, проштампованный оригинал — копия с `paper_stamp-pc`, фотокопию не берёт). Продажа (`/datum/export/paperwork`, отрицательные цены) — группа карго; печать-хамелеон — аплинк
