//! The messages that the font crates give when they refuse something, and the
//! next steps that they suggest, in English, Russian and Simplified Chinese.
//! The font crates write English to every caller, because the CLI answers
//! agents. The apps translate a message here when they show it. A message is
//! matched against its English template, including the `{}` holes, and the
//! values in the holes are carried over. Commands in backticks stay as typed,
//! because they are what a person runs.

pub(crate) const MESSAGES: &[[&str; 3]] = &[
    // Moving a sidebearing by an amount (`glyph set-sidebearings --left-by`).
    [
        "Pass --left, --right, or both, or move a side with --left-by or --right-by.",
        "Укажите --left, --right или оба, либо сдвиньте сторону через --left-by или --right-by.",
        "请传入 --left、--right 或两者，或用 --left-by、--right-by 移动一侧。",
    ],
    [
        "`{}` has no ink to measure its sidebearings from",
        "У `{}` нет чернил, по которым можно измерить боковые поля",
        "`{}` 没有可用于测量边距的笔画",
    ],
    [
        "Draw the glyph first, or set its advance with `glyph set-advance`.",
        "Сначала нарисуйте глиф или задайте его ширину через `glyph set-advance`.",
        "请先绘制该字形，或用 `glyph set-advance` 设置其步进宽度。",
    ],
    // An accent given a place by hand (`glyph set-components`).
    [
        "`{}` sits on its base by rule in `{}`, at {},{}, not where it was given ({},{})",
        "`{}` в `{}` стоит на основе по правилу, в точке {},{}, а не там, где её задали ({},{})",
        "`{}` 在 `{}` 中按规则坐在基字上，位于 {},{}，而不是指定的位置（{},{}）",
    ],
    [
        "To move it on every letter built on `{}`, move the anchor that it sits on with `glyph set-anchors {}`. To place it here alone, run `glyph detach {}` first, which makes the letter its own drawing.",
        "Чтобы сдвинуть её во всех буквах на основе `{}`, сдвиньте якорь, на котором она стоит, через `glyph set-anchors {}`. Чтобы поставить её только здесь, сначала выполните `glyph detach {}`: буква станет отдельным рисунком.",
        "要在所有以 `{}` 为基字的字母中移动它，请用 `glyph set-anchors {}` 移动它所在的锚点。若只想在此处放置，请先运行 `glyph detach {}`，让这个字母成为独立的绘图。",
    ],
    // The names, version and links of a font (`font set-info`, the Names and
    // Licence sheet).
    [
        "`{}` is not a web address",
        "`{}` — не веб-адрес",
        "`{}` 不是网址",
    ],
    [
        "Write the whole address, starting with https:// or http://, as in https://example.com/fonts.",
        "Напишите адрес целиком, начиная с https:// или http://, например https://example.com/fonts.",
        "请写出完整的网址，以 https:// 或 http:// 开头，例如 https://example.com/fonts。",
    ],
    [
        "`{}` is not a version: write it as major.minor, digits only",
        "`{}` — не версия: напишите её как старшая.младшая, только цифрами",
        "`{}` 不是版本号：请写成“主版本.次版本”，只用数字",
    ],
    [
        "Pass a version such as 1.1 (stored as 1.100) or 1.001.",
        "Укажите версию вида 1.1 (хранится как 1.100) или 1.001.",
        "请填写 1.1（存为 1.100）或 1.001 这样的版本号。",
    ],
    [
        "`{}` has {} digits after the point; a version name carries three",
        "в `{}` после точки {} цифр, а в названии версии их три",
        "`{}` 的小数点后有 {} 位数字，而版本名只有三位",
    ],
    // What a printer reports after the pages went to it (`print printers`).
    [
        "out of paper: load paper",
        "нет бумаги: положите бумагу",
        "缺纸：请装入纸张",
    ],
    [
        "paper jam: clear the jammed paper",
        "бумага застряла: уберите застрявший лист",
        "卡纸：请取出卡住的纸张",
    ],
    [
        "out of toner or ink: replace the cartridge",
        "кончился тонер или чернила: замените картридж",
        "墨粉或墨水用完：请更换墨盒",
    ],
    [
        "a door or cover is open: close it",
        "открыта дверца или крышка: закройте её",
        "机门或机盖打开：请关上",
    ],
    [
        "the printer is offline: turn it on and check its connection",
        "принтер не в сети: включите его и проверьте подключение",
        "打印机离线：请打开电源并检查连接",
    ],
    [
        "the printer is stopped: start it again in the system's printer settings",
        "принтер остановлен: запустите его снова в настройках принтеров системы",
        "打印机已停止：请在系统的打印机设置中重新启动",
    ],
    // Legibility (`font legibility`, the Join Check sheet).
    [
        "no text recogniser is available: the letter reader `loveletter-ocr` is not here",
        "распознавание текста недоступно: программы чтения букв `loveletter-ocr` нет на месте",
        "无法使用文字识别：找不到读字程序 `loveletter-ocr`",
    ],
    [
        "the text recogniser could not read the test words: {}",
        "распознавание текста не смогло прочитать проверочные слова: {}",
        "文字识别无法读出测试词：{}",
    ],
    [
        "the text recogniser did not answer within {} s",
        "распознавание текста не ответило за {} с",
        "文字识别在 {} 秒内没有回应",
    ],
    [
        "the text recogniser did not answer within {} s, its first reading",
        "распознавание текста не ответило за {} с на первое чтение",
        "文字识别在 {} 秒内没有回应第一次识读",
    ],
    [
        "the text recogniser is not ready: it is still preparing its text model for this Mac, which happens once",
        "распознавание текста не готово: оно ещё готовит текстовую модель для этого Mac, это делается один раз",
        "文字识别尚未就绪：它仍在为这台 Mac 准备文字模型，这只需进行一次",
    ],
    // How legible one glyph is (`glyph review`'s `legibility`, the editor's
    // Legibility line): each part of the verdict, split at `; `.
    [
        "{}: {} reads as {} in {} of {} test words",
        "{}: {} читается как {} в {} из {} проверочных слов",
        "{0}：{1} 在 {4} 个测试词中有 {3} 个读作 {2}",
    ],
    [
        "{} reads as {} in {} of {} test words",
        "{} читается как {} в {} из {} проверочных слов",
        "{0} 在 {3} 个测试词中有 {2} 个读作 {1}",
    ],
    [
        "the reader found no text in the rest",
        "в остальных распознавание не нашло текста",
        "其余的识别未找到文字",
    ],
    [
        "alone, {} reads as {} {} of {} times",
        "отдельно {} читается как {} {} раз из {}",
        "单独时，{} 读作 {} {} 次（共 {} 次）",
    ],
    [
        "alone, {} is not read {} of {} times",
        "отдельно {} не прочитана {} раз из {}",
        "单独时，{} 有 {} 次未被读出（共 {} 次）",
    ],
    [
        "alone, {} read as {} {} of {} times",
        "отдельно {} прочитана как {} {} раз из {}",
        "单独时，{} 被读作 {} {} 次（共 {} 次）",
    ],
    [
        "no test word sets `{}` and it is no letter read alone, so there is nothing to read it in",
        "ни одно проверочное слово не набирает `{}`, и это не буква, читаемая отдельно, так что читать его не в чем",
        "没有测试词排出 `{}`，它也不是单独识读的字母，因此无处识读",
    ],
    [
        "the text recogniser misreads `{}` in {} of {} test words: {}",
        "распознавание текста неверно читает `{}` в {} из {} проверочных слов: {}",
        "文字识别在 {1} 个测试词中误读 `{0}`（共 {2} 个）：{3}",
    ],
    [
        "read alone, with no word to guess from, `{}` is taken for something else: {}",
        "отдельно, без слова для подсказки, `{}` принимают за другое: {}",
        "单独识读、没有词可供猜测时，`{}` 被当成了别的：{}",
    ],
    [
        "the legibility reading was called off",
        "проверка разборчивости отменена",
        "易读性识读已取消",
    ],
    [
        "the text recogniser did not answer: this Mac's screen is locked",
        "распознавание текста не ответило: экран этого Mac заблокирован",
        "文字识别没有回应：这台 Mac 的屏幕已锁定",
    ],
    [
        "the font cannot set any test word yet: it lacks letters every word needs",
        "шрифт пока не может набрать ни одного проверочного слова: в нём нет нужных букв",
        "字体还无法排出任何测试词：缺少每个词都需要的字母",
    ],
    [
        "Legibility is read by the platform's text recogniser: Apple Vision on macOS, Tesseract on Linux (`apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor`), Windows.Media.Ocr on Windows (adding a language in Settings adds its recogniser). Build the reader with `cargo build -p loveletter-ocr`, or set LOVELETTER_OCR to its path.",
        "Разборчивость проверяет системное распознавание текста: Apple Vision в macOS, Tesseract в Linux (`apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor`), Windows.Media.Ocr в Windows (язык, добавленный в «Параметрах», приносит своё распознавание). Соберите программу чтения командой `cargo build -p loveletter-ocr` или укажите путь к ней в LOVELETTER_OCR.",
        "易读性由系统文字识别检查：macOS 上是 Apple Vision，Linux 上是 Tesseract（`apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor`），Windows 上是 Windows.Media.Ocr（在“设置”中添加语言，就会一并添加它的文字识别）。用 `cargo build -p loveletter-ocr` 构建读字程序，或在 LOVELETTER_OCR 中设置其路径。",
    ],
    // The next step when the recogniser did not answer. The reader's own
    // reason comes first, in English, as the reader wrote it.
    [
        "Run again when the machine is free (on a Mac, with its screen unlocked); LOVELETTER_OCR_TIMEOUT gives the reader more seconds.",
        "Запустите снова, когда компьютер освободится (на Mac — с разблокированным экраном); LOVELETTER_OCR_TIMEOUT даёт программе чтения больше секунд.",
        "请在电脑空闲时再运行一次（在 Mac 上需先解锁屏幕）；LOVELETTER_OCR_TIMEOUT 可以给读字程序更多秒数。",
    ],
    [
        "{} Run again when the machine is free (on a Mac, with its screen unlocked); LOVELETTER_OCR_TIMEOUT gives the reader more seconds.",
        "{} Запустите снова, когда компьютер освободится (на Mac — с разблокированным экраном); LOVELETTER_OCR_TIMEOUT даёт программе чтения больше секунд.",
        "{} 请在电脑空闲时再运行一次（在 Mac 上需先解锁屏幕）；LOVELETTER_OCR_TIMEOUT 可以给读字程序更多秒数。",
    ],
    [
        "Run again when the machine is free (on a Mac, with its screen unlocked); LOVELETTER_OCR_TIMEOUT gives the reader more seconds. A reading ended while the recogniser was preparing its text model makes the next one start the preparation over.",
        "Запустите снова, когда компьютер освободится (на Mac — с разблокированным экраном); LOVELETTER_OCR_TIMEOUT даёт программе чтения больше секунд. Если чтение прервать, пока распознавание готовит текстовую модель, следующее чтение начнёт подготовку заново.",
        "请在电脑空闲时再运行一次（在 Mac 上需先解锁屏幕）；LOVELETTER_OCR_TIMEOUT 可以给读字程序更多秒数。如果在文字识别准备文字模型时中断识读，下一次识读会重新开始准备。",
    ],
    [
        "Open Join Check again to read the font. A reading ended while the recogniser was preparing its text model makes the next one start the preparation over.",
        "Откройте «Проверку соединений» снова, чтобы прочитать шрифт. Если чтение прервать, пока распознавание готовит текстовую модель, следующее чтение начнёт подготовку заново.",
        "再次打开“连写检查”以识读字体。如果在文字识别准备文字模型时中断识读，下一次识读会重新开始准备。",
    ],
    // Hinting (`font hint check`, the Hinting Check sheet).
    [
        "it draws nothing, so there is nothing to hint",
        "он ничего не рисует, хинтинговать нечего",
        "它不绘制任何内容，无需微调",
    ],
    [
        "its outline is baked: no skeleton draws it any more, so its stems are unknown",
        "его контур запечён: скелет больше его не рисует, поэтому штамбы неизвестны",
        "它的轮廓已固化：不再由骨架绘制，因此主干未知",
    ],
    [
        "it has an outline but no skeleton, so its stems are unknown",
        "у него есть контур, но нет скелета, поэтому штамбы неизвестны",
        "它有轮廓但没有骨架，因此主干未知",
    ],
    [
        "built from parts in the font file; each part carries its own hints",
        "в файле шрифта собран из частей; у каждой части свой хинтинг",
        "在字体文件中由部件组成；每个部件自带微调",
    ],
    [
        "a variable font is left unhinted: smoothing alone draws it at every size",
        "вариативный шрифт остаётся без хинтинга: на любом размере его рисует одно сглаживание",
        "可变字体不做微调：任何字号都只靠平滑绘制",
    ],
    [
        "the font has no TrueType outlines to hint",
        "в шрифте нет контуров TrueType для хинтинга",
        "字体中没有可微调的 TrueType 轮廓",
    ],
    // Refusals.
    [
        "a ball terminal needs a scale greater than 0",
        "каплевидному окончанию нужен масштаб больше 0",
        "球形末端的缩放必须大于 0",
    ],
    [
        "a component needs the name of a base glyph",
        "компоненту нужно имя базового глифа",
        "组件需要基础字形的名称",
    ],
    [
        "a component transform must be finite numbers",
        "преобразование компонента должно состоять из конечных чисел",
        "组件变换必须是有限数值",
    ],
    [
        "a contour is not a readable path: {}",
        "контур — нечитаемый путь: {}",
        "轮廓不是可读的路径：{}",
    ],
    [
        "a flat cut needs a finite angle",
        "плоскому срезу нужен конечный угол",
        "平切需要有限的角度",
    ],
    [
        "a gradient runs between two different points",
        "градиент идёт между двумя разными точками",
        "渐变必须位于两个不同的点之间",
    ],
    [
        "a layer of `{}` paints palette entry {}, which the font's palette does not have",
        "слой `{}` закрашен цветом палитры {}, которого в палитре шрифта нет",
        "`{}` 的一个图层使用调色板条目 {}，而字体的调色板中没有该条目",
    ],
    [
        "a layer of `{}` paints with a {}, which loveletter does not read",
        "слой `{}` закрашен {}, а loveletter такое не читает",
        "`{}` 的一个图层使用 {} 绘制，loveletter 无法读取",
    ],
    [
        "a layer's alpha is between 0 (clear) and 1 (opaque)",
        "прозрачность слоя — от 0 (прозрачный) до 1 (непрозрачный)",
        "图层的 alpha 介于 0（透明）与 1（不透明）之间",
    ],
    [
        "a ligature replaces at least two glyphs",
        "лигатура заменяет не меньше двух глифов",
        "连字至少替换两个字形",
    ],
    [
        "a whole-word ligature needs the glyphs it replaces",
        "лигатуре на целое слово нужны глифы, которые она заменяет",
        "整词连字需要写出它替换的字形",
    ],
    ["a master needs a name", "мастеру нужно имя", "母版需要名称"],
    [
        "`{}` is not a kerning class this side of a pair can be set on",
        "`{}` — не класс кернинга, на который можно поставить эту сторону пары",
        "`{}` 不是字偶这一侧可以设置的字距类",
    ],
    [
        "Classes are found again whenever the font is kerned: run `loveletter kern check` for the sides as they are now (`loveletter group list` shows every class), or name the two glyphs to set that pair only.",
        "Классы находятся заново при каждом кернинге шрифта: запустите `loveletter kern check`, чтобы увидеть стороны как они есть сейчас (`loveletter group list` покажет все классы), или назовите два глифа, чтобы задать только эту пару.",
        "每次重新调整字距时都会重新确定字距类：运行 `loveletter kern check` 查看当前的两侧（`loveletter group list` 列出所有类），或者写出两个字形名称，只设置这一对。",
    ],
    [
        "`{}` belongs to no script",
        "`{}` не относится ни к одной письменности",
        "`{}` 不属于任何文字",
    ],
    [
        "a monospace advance must be a positive number",
        "моноширинная ширина должна быть положительным числом",
        "等宽字宽必须是正数",
    ],
    [
        "a serif needs a reach of 0 or more and a depth greater than 0",
        "засечке нужны вылет от 0 и глубина больше 0",
        "衬线的伸出必须不小于 0，深度必须大于 0",
    ],
    [
        "glyph `{}` has no stroke `{}`",
        "у глифа `{}` нет штриха `{}`",
        "字形 `{}` 没有笔画 `{}`",
    ],
    [
        "Its strokes are: {}.",
        "Его штрихи: {}.",
        "它的笔画有：{}。",
    ],
    [
        "a bracketed serif needs a reach and a bracket of 0 or more and a depth greater than 0",
        "засечке с подсечкой нужны вылет и подсечка от 0 и глубина больше 0",
        "带托线的衬线的伸出和托线必须不小于 0，深度必须大于 0",
    ],
    [
        "a wedge serif or a beak needs a reach and a depth greater than 0",
        "клиновидной засечке или клюву нужны вылет и глубина больше 0",
        "楔形衬线或喙形衬线的伸出和深度必须大于 0",
    ],
    [
        "a flare needs a scale of 1 or more and a length greater than 0",
        "расширению на конце нужны масштаб от 1 и длина больше 0",
        "末端展开的倍数必须不小于 1，长度必须大于 0",
    ],
    [
        "a target distance must be 0 or more",
        "целевое расстояние должно быть не меньше 0",
        "目标距离必须不小于 0",
    ],
    [
        "a target rhythm is between 0 and 1",
        "целевой ритм — от 0 до 1",
        "目标节奏介于 0 与 1 之间",
    ],
    [
        "advance must be 0 or more",
        "ширина должна быть не меньше 0",
        "字宽必须不小于 0",
    ],
    ["an axis needs a name", "оси нужно имя", "轴需要名称"],
    [
        "anchor name must not be empty",
        "имя якоря не может быть пустым",
        "锚点名称不能为空",
    ],
    [
        "another process holds `{}`; retry after it finishes",
        "шрифт `{}` сейчас держит другой процесс; повторите, когда он закончит",
        "另一个进程正占用 `{}`；等它结束后再试",
    ],
    [
        "axis `{}`: need minimum <= default <= maximum",
        "ось `{}`: нужно минимум <= по умолчанию <= максимум",
        "轴 `{}`：需要 最小值 <= 默认值 <= 最大值",
    ],
    [
        "axis `{}`: the tag must be four ASCII letters",
        "ось `{}`: тег — четыре латинские буквы",
        "轴 `{}`：标签必须是四个 ASCII 字母",
    ],
    [
        "built-in template `{}` is not valid: {}",
        "встроенный шаблон `{}` некорректен: {}",
        "内置模板 `{}` 无效：{}",
    ],
    [
        "cannot create {}: {}",
        "не удаётся создать {}: {}",
        "无法创建 {}：{}",
    ],
    [
        "cannot delete `{}`: {} keeps at least {} points and this one has {}",
        "нельзя удалить `{}`: в {} остаётся не меньше {} точек, а здесь {}",
        "无法删除 `{}`：{} 至少保留 {} 个点，而此处有 {} 个",
    ],
    [
        "cannot read designspace: {}",
        "не удаётся прочитать designspace: {}",
        "无法读取 designspace：{}",
    ],
    [
        "cannot read {}: {}",
        "не удаётся прочитать {}: {}",
        "无法读取 {}：{}",
    ],
    [
        "cannot write designspace: {}",
        "не удаётся записать designspace: {}",
        "无法写入 designspace：{}",
    ],
    [
        "cannot write {}: {}",
        "не удаётся записать {}: {}",
        "无法写入 {}：{}",
    ],
    [
        "closed contour has no on-curve point",
        "у замкнутого контура нет точки на кривой",
        "闭合轮廓没有曲线上的点",
    ],
    [
        "could not write COLR: {}",
        "не удалось записать COLR: {}",
        "无法写入 COLR：{}",
    ],
    [
        "could not write CPAL: {}",
        "не удалось записать CPAL: {}",
        "无法写入 CPAL：{}",
    ],
    [
        "designspace has no sources",
        "в designspace нет источников",
        "designspace 没有源",
    ],
    [
        "duplicate stroke id `{}`",
        "повторяющийся идентификатор штриха `{}`",
        "笔画 ID `{}` 重复",
    ],
    [
        "every glyph of `{}` is already in the font",
        "все глифы `{}` уже есть в шрифте",
        "`{}` 的所有字形都已在字体中",
    ],
    [
        "family and style names must not be empty",
        "названия семейства и начертания не могут быть пустыми",
        "字族与样式名称不能为空",
    ],
    [
        "family name must not be empty",
        "название семейства не может быть пустым",
        "字族名称不能为空",
    ],
    [
        "glyph `{}` already exists",
        "глиф `{}` уже есть",
        "字形 `{}` 已存在",
    ],
    [
        "glyph `{}` cannot be a ligature of itself",
        "глиф `{}` не может быть лигатурой самого себя",
        "字形 `{}` 不能是自身的连字",
    ],
    [
        "glyph `{}` cannot contain itself",
        "глиф `{}` не может содержать сам себя",
        "字形 `{}` 不能包含自身",
    ],
    [
        "glyph `{}` carries a reordering that says nothing",
        "у глифа `{}` пустое описание перестановки",
        "字形 `{}` 的重排描述为空",
    ],
    [
        "glyph `{}` does not exist",
        "глифа `{}` нет",
        "字形 `{}` 不存在",
    ],
    [
        "glyph `{}` has no outline to space",
        "у глифа `{}` нет контура для отступов",
        "字形 `{}` 没有可调整间距的轮廓",
    ],
    [
        "glyph `{}` has nothing to derive from",
        "у глифа `{}` нет ничего, из чего его вывести",
        "字形 `{}` 没有可派生的内容",
    ],
    [
        "glyph `{}` is a conjunct of one consonant, which is that consonant",
        "глиф `{}` — лигатура из одной согласной, то есть сама эта согласная",
        "字形 `{}` 是只有一个辅音的合体字，即该辅音本身",
    ],
    [
        "glyph `{}` is a form of a letter, but its name carries no letter to be a form of",
        "глиф `{}` — форма буквы, но в его имени нет буквы",
        "字形 `{}` 是某字母的变体，但其名称中没有该字母",
    ],
    [
        "glyph `{}` is a joining form, but its name carries no letter to join to",
        "глиф `{}` — соединительная форма, но в его имени нет буквы",
        "字形 `{}` 是连写形式，但其名称中没有要连接的字母",
    ],
    [
        "glyph `{}` is already baked",
        "глиф `{}` уже запечён",
        "字形 `{}` 已烘焙",
    ],
    [
        "glyph `{}` is baked; its outline is the truth",
        "глиф `{}` запечён; главное в нём — контур",
        "字形 `{}` 已烘焙；以轮廓为准",
    ],
    [
        "glyph `{}` is baked; unbake it to build it from components",
        "глиф `{}` запечён; отмените запекание, чтобы собрать его из компонентов",
        "字形 `{}` 已烘焙；取消烘焙后才能用组件构建",
    ],
    [
        "glyph `{}` is more than one form at once",
        "глиф `{}` сразу в нескольких формах",
        "字形 `{}` 同时属于多种形式",
    ],
    [
        "glyph `{}` is not baked",
        "глиф `{}` не запечён",
        "字形 `{}` 未烘焙",
    ],
    [
        "glyph `{}` is not baked; its strokes already drive it",
        "глиф `{}` не запечён; его и так задают штрихи",
        "字形 `{}` 未烘焙；它已由笔画驱动",
    ],
    [
        "glyph `{}` is not baked; strokes drive its outline",
        "глиф `{}` не запечён; его контур задают штрихи",
        "字形 `{}` 未烘焙；其轮廓由笔画驱动",
    ],
    [
        "glyph name must be non-empty with no spaces or slashes",
        "имя глифа не может быть пустым, содержать пробелы или косые черты",
        "字形名称不能为空，也不能含空格或斜杠",
    ],
    [
        "group name must not be empty",
        "имя группы не может быть пустым",
        "组名不能为空",
    ],
    [
        "hairline and shade belong to a pointed pen: set the shape to `pointed`, or leave them out",
        "волосная линия и нажим бывают только у острого пера: выберите форму `pointed` или уберите их",
        "细线和压感只属于尖头笔：把形状设为 `pointed`，或去掉它们",
    ],
    [
        "history cursor is not a number",
        "позиция истории — не число",
        "历史游标不是数字",
    ],
    [
        "history line {} is not valid: {}",
        "строка истории {} некорректна: {}",
        "历史记录第 {} 行无效：{}",
    ],
    [
        "Copy the font's whole .loveletter folder with the font: its packed files hold the older changes. If another process was compacting the history, try again.",
        "Скопируйте вместе со шрифтом всю его папку .loveletter: в её упакованных файлах хранятся более ранние правки. Если в это время другой процесс сжимал историю, попробуйте ещё раз.",
        "请连同字体一起复制它的整个 .loveletter 文件夹：较早的更改保存在其中的打包文件里。如果当时有其他进程在压缩历史，请再试一次。",
    ],
    [
        "invalid SVG path: {}",
        "некорректный путь SVG: {}",
        "无效的 SVG 路径：{}",
    ],
    [
        "join_thinning must be between 0 and 0.9",
        "join_thinning должен быть от 0 до 0.9",
        "join_thinning 必须介于 0 与 0.9 之间",
    ],
    [
        "kern value must be a number",
        "кернинг должен быть числом",
        "字偶距必须是数字",
    ],
    [
        "layer {} of `{}` paints palette entry {}, which the font's palette does not have",
        "слой {} глифа `{}` закрашен цветом палитры {}, которого в палитре шрифта нет",
        "`{1}` 的第 {0} 个图层使用调色板条目 {2}，而字体的调色板中没有该条目",
    ],
    [
        "lib key {} is not valid: {}",
        "ключ lib {} некорректен: {}",
        "lib 键 {} 无效：{}",
    ],
    [
        "master `{}` has no value on axis `{}`",
        "у мастера `{}` нет значения на оси `{}`",
        "母版 `{}` 在轴 `{}` 上没有值",
    ],
    [
        "master `{}` names an axis `{}` the font does not have",
        "мастер `{}` ссылается на ось `{}`, которой в шрифте нет",
        "母版 `{}` 指定了字体中不存在的轴 `{}`",
    ],
    [
        "master `{}`: {} is outside axis `{}` ({}..{})",
        "мастер `{}`: {} вне оси `{}` ({}..{})",
        "母版 `{}`：{} 超出轴 `{}` 的范围（{}..{}）",
    ],
    [
        "metrics must satisfy descender < 0 < x_height <= cap_height <= ascender",
        "метрики должны удовлетворять: выносные вниз < 0 < высота строчных <= высота прописных <= выносные вверх",
        "度量必须满足 下伸部 < 0 < x 字高 <= 大写高度 <= 上伸部",
    ],
    // Before the shorter row: the first row that matches is the one used.
    [
        "no font at {} (looked in {})",
        "по пути {} шрифта нет (поиск в папке {})",
        "{} 处没有字体（查找位置：{}）",
    ],
    ["no font at {}", "по пути {} шрифта нет", "{} 处没有字体"],
    [
        "no glyph has an outline to measure",
        "ни у одного глифа нет контура для измерения",
        "没有任何字形有可测量的轮廓",
    ],
    [
        "no glyph id for `{}`",
        "нет идентификатора глифа для `{}`",
        "`{}` 没有字形 ID",
    ],
    [
        "no handle `{}` on `{}`",
        "у `{}` нет точки `{}`",
        "`{1}` 上没有控制点 `{0}`",
    ],
    [
        "no master called `{}`",
        "нет мастера `{}`",
        "没有名为 `{}` 的母版",
    ],
    [
        "no masters to write",
        "нет мастеров для записи",
        "没有可写入的母版",
    ],
    [
        "no stroke could be found in the outline",
        "в контуре не нашлось ни одного штриха",
        "轮廓中找不到任何笔画",
    ],
    [
        "no template covers the script `{}`",
        "ни один шаблон не охватывает письменность `{}`",
        "没有模板涵盖文字 `{}`",
    ],
    [
        "no template named `{}`",
        "нет шаблона `{}`",
        "没有名为 `{}` 的模板",
    ],
    ["nothing to redo", "нечего повторять", "没有可重做的操作"],
    ["nothing to undo", "нечего отменять", "没有可撤销的操作"],
    [
        "say which change to undo",
        "скажите, какую правку отменить",
        "请指明要撤销哪一项更改",
    ],
    [
        "say which change to redo",
        "скажите, какую правку повторить",
        "请指明要重做哪一项更改",
    ],
    [
        "the latest change is #{} \u{201c}{}\u{201d} by {}, not {}",
        "последняя правка — №{} «{}» ({}), а не {}",
        "最新的更改是 #{}“{}”（{}），不是 {}",
    ],
    [
        "the next change to redo is #{} \u{201c}{}\u{201d} by {}, not {}",
        "следующая правка для повтора — №{} «{}» ({}), а не {}",
        "下一个可重做的更改是 #{}“{}”（{}），不是 {}",
    ],
    [
        "The latest change is #{} \u{201c}{}\u{201d} by {}: run `loveletter undo --id {}`.",
        "Последняя правка — №{} «{}» ({}): выполните `loveletter undo --id {}`.",
        "最新的更改是 #{}“{}”（{}）：运行 `loveletter undo --id {}`。",
    ],
    [
        "The next change to redo is #{} \u{201c}{}\u{201d} by {}: run `loveletter redo --id {}`.",
        "Следующая правка для повтора — №{} «{}» ({}): выполните `loveletter redo --id {}`.",
        "下一个可重做的更改是 #{}“{}”（{}）：运行 `loveletter redo --id {}`。",
    ],
    [
        "Run `loveletter undo {}` to undo it, or `loveletter history` to see every change.",
        "Выполните `loveletter undo {}`, чтобы отменить её, или `loveletter history`, чтобы увидеть все правки.",
        "运行 `loveletter undo {}` 撤销它，或运行 `loveletter history` 查看所有更改。",
    ],
    [
        "Run `loveletter redo {}` to redo it, or `loveletter history` to see every change.",
        "Выполните `loveletter redo {}`, чтобы повторить её, или `loveletter history`, чтобы увидеть все правки.",
        "运行 `loveletter redo {}` 重做它，或运行 `loveletter history` 查看所有更改。",
    ],
    [
        "overshoot must be 0 or more",
        "свес должен быть не меньше 0",
        "过冲必须不小于 0",
    ],
    [
        "pen angle must be a number",
        "угол пера должен быть числом",
        "笔的角度必须是数字",
    ],
    [
        "pen contrast must be between 0 and 1",
        "контраст пера — от 0 до 1",
        "笔的对比度必须介于 0 与 1 之间",
    ],
    [
        "pen hairline must be between 0.05 and 1 (a share of the pen width)",
        "волосная линия пера — от 0.05 до 1 (доля ширины пера)",
        "笔的细线必须介于 0.05 与 1 之间（笔宽的比例）",
    ],
    [
        "pen shade must be between 0 (slow swell) and 1 (quick swell)",
        "нажим пера — от 0 (плавный) до 1 (быстрый)",
        "笔的压感必须介于 0（缓慢加粗）与 1（迅速加粗）之间",
    ],
    [
        "pen speed must be between 0 (off) and 1",
        "скорость пера — от 0 (выключена) до 1",
        "笔的速度必须介于 0（关闭）与 1 之间",
    ],
    [
        "pen width must be greater than 0",
        "ширина пера должна быть больше 0",
        "笔宽必须大于 0",
    ],
    [
        "stroke `{}` has an empty skeleton",
        "у штриха `{}` пустой скелет",
        "笔画 `{}` 的骨架为空",
    ],
    [
        "stroke id must not be empty",
        "идентификатор штриха не может быть пустым",
        "笔画 ID 不能为空",
    ],
    [
        "stroke rule {} must be greater than 0",
        "правило штриха {} должно быть больше 0",
        "笔画规则 {} 必须大于 0",
    ],
    [
        "template `{}`: glyph `{}` copies `{}`, which does not exist",
        "шаблон `{}`: глиф `{}` копирует `{}`, которого нет",
        "模板 `{}`：字形 `{}` 复制了不存在的 `{}`",
    ],
    [
        "that path does not start with a move",
        "этот путь не начинается с перемещения",
        "该路径不是以移动开始的",
    ],
    [
        "that path goes on after closing",
        "этот путь продолжается после замыкания",
        "该路径在闭合后仍在继续",
    ],
    [
        "that path has more than one subpath",
        "в этом пути больше одного подпути",
        "该路径包含多个子路径",
    ],
    [
        "the built font could not be read back: {}",
        "собранный шрифт не удалось прочитать обратно: {}",
        "无法回读已构建的字体：{}",
    ],
    [
        "the components form a cycle at `{}`",
        "компоненты замыкаются в цикл на `{}`",
        "组件在 `{}` 处形成循环",
    ],
    [
        "the font did not compile: {}",
        "шрифт не собрался: {}",
        "字体未能编译：{}",
    ],
    [
        "the font has no colour layers",
        "в шрифте нет цветных слоёв",
        "字体没有彩色图层",
    ],
    [
        "the font has no masters besides its own style",
        "у шрифта нет мастеров, кроме собственного стиля",
        "除自身样式外，字体没有其他母版",
    ],
    [
        "the font is monospace: every glyph advances {}",
        "шрифт моноширинный: ширина каждого глифа {}",
        "字体为等宽：每个字形的字宽均为 {}",
    ],
    [
        "the outline has no ink to find strokes in",
        "в контуре нет краски, в которой искать штрихи",
        "轮廓中没有可查找笔画的墨迹",
    ],
    [
        "the outline has no ink to keep",
        "в контуре нет краски, которую можно сохранить",
        "轮廓中没有可保留的墨迹",
    ],
    [
        "the two fonts have no character in common",
        "у двух шрифтов нет общих символов",
        "两个字体没有共同的字符",
    ],
    [
        "the weight of `{}` must be 0 or more",
        "вес `{}` должен быть не меньше 0",
        "`{}` 的权重必须不小于 0",
    ],
    [
        "two axes are called `{}`",
        "две оси называются `{}`",
        "有两条轴都名为 `{}`",
    ],
    [
        "unknown script `{}`",
        "неизвестная письменность `{}`",
        "未知文字 `{}`",
    ],
    [
        "units per em must be greater than 0",
        "UPM должно быть больше 0",
        "每 em 单位数必须大于 0",
    ],
    [
        "width keyframes need t in 0..=1 and a factor greater than 0",
        "ключевым кадрам ширины нужны t в 0..=1 и множитель больше 0",
        "宽度关键帧需要 t 在 0..=1 之间且系数大于 0",
    ],
    ["{} already exists", "{} уже существует", "{} 已存在"],
    [
        "{} glyphs cannot interpolate between the masters",
        "глифы ({}) не интерполируются между мастерами",
        "{} 个字形无法在母版之间插值",
    ],
    [
        "`{}` has {} colour layers; COLR paints at most 255 in one glyph",
        "у `{}` цветных слоёв: {}; COLR рисует не больше 255 в одном глифе",
        "`{}` 有 {} 个彩色图层；COLR 每个字形最多绘制 255 个",
    ],
    [
        "`{}` is a control point",
        "`{}` — управляющая точка",
        "`{}` 是控制点",
    ],
    [
        "`{}` is not a distance axis",
        "`{}` — не ось расстояния",
        "`{}` 不是距离轴",
    ],
    [
        "`{}` is not a language loveletter speaks",
        "loveletter не говорит на `{}`",
        "loveletter 不支持语言 `{}`",
    ],
    [
        "`{}` is not a review tolerance",
        "`{}` — не допуск проверки",
        "`{}` 不是检查容差",
    ],
    [
        "`{}` is not a script a template covers",
        "`{}` — письменность, которую не охватывает ни один шаблон",
        "`{}` 不是模板涵盖的文字",
    ],
    [
        "`{}` is not a valid UFO name: {}",
        "`{}` — некорректное имя UFO: {}",
        "`{}` 不是有效的 UFO 名称：{}",
    ],
    [
        "`{}` is not an optical size",
        "`{}` — не оптический кегль",
        "`{}` 不是视觉尺寸",
    ],
    [
        "`{}` names no letter to join from",
        "в `{}` нет буквы, от которой соединяться",
        "`{}` 中没有可连接的字母",
    ],
    [
        "`{}` paints with a {} at its root, which loveletter does not read; it writes a layer list",
        "`{}` в корне закрашен {}, а loveletter такое не читает; он пишет список слоёв",
        "`{}` 的根部使用 {} 绘制，loveletter 无法读取；它写入图层列表",
    ],
    [
        "`{}` starts its path; no segment ends there",
        "`{}` начинает путь; ни один отрезок там не заканчивается",
        "`{}` 是路径的起点；没有线段止于此处",
    ],
    [
        "`{}` is not a single character or U+XXXX",
        "`{}` — не один символ и не U+XXXX",
        "`{}` 不是单个字符，也不是 U+XXXX",
    ],
    [
        "`{}` is not a code point",
        "`{}` — не кодовая точка",
        "`{}` 不是码位",
    ],
    [
        "Run `font redraw`, then build again.",
        "Выполните `font redraw`, затем соберите шрифт снова.",
        "运行 `font redraw`，然后重新构建。",
    ],
    [
        "the outlines were drawn by drawing engine {} and this tool draws with {}, so the file would ship outlines that the strokes may no longer draw",
        "контуры нарисованы движком версии {}, а эта программа рисует движком версии {}, поэтому в файл попали бы контуры, которые штрихи, возможно, уже не дают",
        "轮廓由绘制引擎 {} 绘制，而本工具使用引擎 {}，因此文件会带上笔画可能已不再绘出的轮廓",
    ],
    [
        "Each line is the code point, the character and its structure, tab separated: `U+6D77<TAB>海<TAB>⿰氵每`. Blank lines and lines starting with # or ; are skipped.",
        "Каждая строка — это кодовая точка, символ и его структура, разделённые табуляцией: `U+6D77<TAB>海<TAB>⿰氵每`. Пустые строки и строки, которые начинаются с # или ;, пропускаются.",
        "每行依次是码位、字符及其结构，用制表符分隔：`U+6D77<TAB>海<TAB>⿰氵每`。空行以及以 # 或 ; 开头的行会被跳过。",
    ],
    [
        "`{}` is not a known category",
        "`{}` — неизвестная категория",
        "`{}` 不是已知的类别",
    ],
    [
        "`{}` is not a known Vox class",
        "`{}` — неизвестный класс Vox",
        "`{}` 不是已知的 Vox 分类",
    ],
    // Aperture and arcs.
    [
        "the aperture change must be a number other than 0",
        "изменение апертуры должно быть числом, отличным от 0",
        "开口变化量必须是非 0 的数值",
    ],
    [
        "name at least one glyph",
        "назовите хотя бы один глиф",
        "请至少指定一个字形",
    ],
    [
        "glyph `{}` is baked; its strokes do not drive it",
        "глиф `{}` запечён; его штрихи им не управляют",
        "字形 `{}` 已烘焙；其笔画不再驱动它",
    ],
    [
        "glyph `{}` has no mouth to open or close",
        "у глифа `{}` нет раствора, который можно открыть или закрыть",
        "字形 `{}` 没有可以打开或收拢的开口",
    ],
    [
        "glyph `{}` has no curved stroke end to move",
        "у глифа `{}` нет изогнутого конца штриха, который можно сдвинуть",
        "字形 `{}` 没有可移动的弯曲笔画末端",
    ],
    [
        "moving the stroke ends of `{}` does not change its mouth",
        "сдвиг концов штрихов `{}` не меняет его раствор",
        "移动 `{}` 的笔画末端不会改变其开口",
    ],
    [
        "an arc in a skeleton {}",
        "дуга в скелете: {}",
        "骨架中的圆弧：{}",
    ],
    // What the review reports about a glyph.
    [
        "has no strokes and no outline",
        "нет ни штрихов, ни контура",
        "既没有笔画也没有轮廓",
    ],
    [
        "still the template's placeholder, not accepted into the font",
        "всё ещё заготовка из шаблона, в шрифт не принят",
        "仍是模板的占位字形，尚未纳入字体",
    ],
    [
        "the figures share one width for tables, and {} pairs of them are kerned (`{}`·`{}` by {}): a column of figures that holds one of those pairs shifts by its kern",
        "у цифр одна ширина для таблиц, и {} пар из них с кернингом (`{}`·`{}` на {}): столбец цифр, где встречается такая пара, сдвигается на величину её кернинга",
        "数字为表格共用同一宽度，其中 {} 对调整了字偶距（`{}`·`{}` 为 {}）：含有这些字偶之一的数字纵列会随其字偶距移动",
    ],
    [
        "kern delete {} {} keeps the columns where tables matter more than text; tabular figures of their own (`{}.tf`), never kerned, keep both",
        "kern delete {} {} сохраняет столбцы, если таблицы важнее текста; отдельные табличные цифры (`{}.tf`) без кернинга сохраняют и то и другое",
        "kern delete {} {} 在表格比正文更重要时保持纵列对齐；单独的等宽数字（`{}.tf`）不调整字偶距，可两者兼顾",
    ],
    [
        "vertical stem reads {} while the pen is {}",
        "вертикальная основа — {}, а перо — {}",
        "竖直主干为 {}，而笔宽为 {}",
    ],
    [
        "a counter closes at the {} master ({} contours against {})",
        "в мастере {} закрывается внутрибуквенный просвет (контуров {} против {})",
        "在 {} 母版中字腔闭合（{} 个轮廓，对比 {} 个）",
    ],
    [
        "the shape breaks apart at the {} master ({} contours against {})",
        "в мастере {} форма распадается (контуров {} против {})",
        "在 {} 母版中形状断开（{} 个轮廓，对比 {} 个）",
    ],
    [
        "stroke `{}` {} {} while the font ends strokes {}",
        "штрих `{}` {} {}, а в шрифте штрихи заканчиваются так: {}",
        "笔画 `{}` {} {}，而字体的笔画结尾为 {}",
    ],
    [
        "sidebearings are {} and {} where the font's spacing rule wants {} and {}",
        "отступы {} и {}, а правило интервалов шрифта требует {} и {}",
        "侧边距为 {} 和 {}，而字体的间距规则要求 {} 和 {}",
    ],
    [
        "the aperture of `{}` is closed: {} x-heights where the font's open letters average {}",
        "апертура `{}` закрыта: {} высоты строчных при среднем {} у открытых букв шрифта",
        "`{}` 的开口过窄：{} 个 x 字高，而字体中开口字母平均为 {}",
    ],
    [
        "the join on the {} stops {} units short of the edge",
        "соединение {} не доходит до края на {} ед.",
        "{} 的连接距边缘还差 {} 个单位",
    ],
    [
        "stroke `{}` pokes {} units past the edge of `{}`",
        "штрих `{}` выступает на {} ед. за край `{}`",
        "笔画 `{0}` 超出 `{2}` 的边缘 {1} 个单位",
    ],
    [
        "the outline steps {} units at ({}, {}) where `{}` meets `{}`",
        "контур ступенькой в {} ед. в точке ({}, {}), где `{}` встречается с `{}`",
        "轮廓在 ({1}, {2}) 处有 {0} 个单位的台阶，即 `{3}` 与 `{4}` 相接处",
    ],
    [
        "the outline steps {} units at ({}, {})",
        "контур ступенькой в {} ед. в точке ({}, {})",
        "轮廓在 ({1}, {2}) 处有 {0} 个单位的台阶",
    ],
    [
        "the corner at ({}, {}) is chipped {} units deep",
        "угол в точке ({}, {}) сколот на глубину {} ед.",
        "({0}, {1}) 处的拐角缺了一块，深 {2} 个单位",
    ],
    [
        "a sliver of ink at ({}, {}), {} units across",
        "осколок краски в точке ({}, {}) шириной {} ед.",
        "({0}, {1}) 处有一丝墨迹，宽 {2} 个单位",
    ],
    [
        "a sliver of white at ({}, {}), {} units across",
        "щель просвета в точке ({}, {}) шириной {} ед.",
        "({0}, {1}) 处有一丝空白，宽 {2} 个单位",
    ],
    [
        "a spike {} units long sticks out at ({}, {})",
        "в точке ({1}, {2}) торчит шип длиной {0} ед.",
        "({1}, {2}) 处伸出一根长 {0} 个单位的尖刺",
    ],
    [
        "the mouth of `{}` opens {} units, less than half the pen's {}",
        "апертура `{}` открыта на {} ед., меньше половины пера ({})",
        "`{}` 的开口仅 {} 个单位，不到笔宽 {} 的一半",
    ],
    [
        "the mouth of `{}` opens {} units where the same letter elsewhere in the font opens {}",
        "апертура `{}` открыта на {} ед., а та же буква в другом месте шрифта — на {}",
        "`{}` 的开口为 {} 个单位，而字体中同一字母在别处的开口为 {}",
    ],
    // What a person sees by eye in a joined hand: a lead-in ending inside the
    // counter, a tail that the join replaces, a ligature behind its letters.
    [
        "stroke `{}` ends {} units inside the counter instead of on `{}`: a join into it ends there, inside the counter",
        "штрих `{}` заканчивается на {} ед. внутри просвета вместо того, чтобы лечь на `{}`: соединение, входящее в букву, заканчивается там же, внутри просвета",
        "笔画 `{}` 在字腔内 {} 个单位处结束，而不是落在 `{}` 上：连入这个字母的连笔也在字腔内的同一处结束",
    ],
    [
        "stroke `{}` starts {} units inside the counter instead of on `{}`: a join out of it starts there, inside the counter",
        "штрих `{}` начинается на {} ед. внутри просвета вместо того, чтобы выйти из `{}`: соединение, выходящее из буквы, начинается там же, внутри просвета",
        "笔画 `{}` 在字腔内 {} 个单位处起笔，而不是从 `{}` 上起笔：连出这个字母的连笔也从字腔内的同一处开始",
    ],
    [
        "stroke `{}` ends {} units inside the counter instead of on `{}`: the end shows inside the counter",
        "штрих `{}` заканчивается на {} ед. внутри просвета вместо того, чтобы лечь на `{}`: конец виден внутри просвета",
        "笔画 `{}` 在字腔内 {} 个单位处结束，而不是落在 `{}` 上：笔画的末端露在字腔里",
    ],
    [
        "stroke `{}` starts {} units inside the counter instead of on `{}`: the end shows inside the counter",
        "штрих `{}` начинается на {} ед. внутри просвета вместо того, чтобы выйти из `{}`: конец виден внутри просвета",
        "笔画 `{}` 在字腔内 {} 个单位处起笔，而不是从 `{}` 上起笔：笔画的末端露在字腔里",
    ],
    [
        "stroke `{}` runs {} units past the right edge: in a word the join replaces that tail, alone it shows",
        "штрих `{}` уходит на {} ед. за правый край: в слове этот хвост заменяет соединение, а отдельно он виден",
        "笔画 `{}` 超出右边缘 {} 个单位：在词中这段尾巴会被连笔取代，单独出现时则会露出来",
    ],
    [
        "its `{}-` strokes were drawn from an older `{}`, or edited since: they match it in {} of {}; a word shows two shapes of the letter",
        "его штрихи `{}-` нарисованы со старой `{}` или с тех пор правлены: совпадают с ней в {} из {}; в слове видны две формы одной буквы",
        "它的 `{0}-` 笔画取自旧的 `{1}`，或此后被改过：{3} 笔中有 {2} 笔与之相符；一个词里会出现同一字母的两种形状",
    ],
    // What comparing glyphs shows.
    [
        "two parts of `{}` come within {} units of each other at ({}, {}), under {}% of the pen: the white reads as a crack",
        "два элемента `{}` сходятся на {} ед. в точке ({}, {}) — меньше {}% пера: просвет читается как трещина",
        "`{0}` 的两个部分在 ({2}, {3}) 处相距仅 {1} 个单位，不到笔宽的 {4}%：留白看起来像一道裂缝",
    ],
    [
        "the foot at x {} of `{}` has no flange where {} of the font's {} lowercase feet have one",
        "у ножки `{1}` на x {0} нет фланца, а у {2} из {3} строчных ножек шрифта он есть",
        "`{1}` 在 x {0} 处的脚没有法兰，而字体 {3} 个小写字母的脚中有 {2} 个带法兰",
    ],
    [
        "the foot at x {} of `{}` has no flange where {} of the font's {} capital feet have one",
        "у ножки `{1}` на x {0} нет фланца, а у {2} из {3} прописных ножек шрифта он есть",
        "`{1}` 在 x {0} 处的脚没有法兰，而字体 {3} 个大写字母的脚中有 {2} 个带法兰",
    ],
    [
        "the foot at x {} of `{}` has a flange where {} of the font's {} lowercase feet have none",
        "у ножки `{1}` на x {0} есть фланец, а у {2} из {3} строчных ножек шрифта его нет",
        "`{1}` 在 x {0} 处的脚带法兰，而字体 {3} 个小写字母的脚中有 {2} 个没有",
    ],
    [
        "the foot at x {} of `{}` has a flange where {} of the font's {} capital feet have none",
        "у ножки `{1}` на x {0} есть фланец, а у {2} из {3} прописных ножек шрифта его нет",
        "`{1}` 在 x {0} 处的脚带法兰，而字体 {3} 个大写字母的脚中有 {2} 个没有",
    ],
    [
        "the mark on `{}` is {}% larger than the same mark on {}",
        "знак над `{}` на {}% больше того же знака на {}",
        "`{0}` 上的符号比 {2} 上的同一符号大 {1}%",
    ],
    [
        "the mark on `{}` is {}% smaller than the same mark on {}",
        "знак над `{}` на {}% меньше того же знака на {}",
        "`{0}` 上的符号比 {2} 上的同一符号小 {1}%",
    ],
    [
        "the mark on `{}` sits {} units above the letter where the same mark sits {} above elsewhere",
        "знак над `{}` стоит на {} ед. выше буквы, а тот же знак в других местах — на {}",
        "`{}` 上的符号距字母顶部 {} 个单位，而同一符号在别处为 {}",
    ],
    [
        "the mark on `{}` sits {} units right of the letter's top",
        "знак над `{}` сдвинут на {} ед. вправо от верха буквы",
        "`{}` 上的符号相对字母顶部偏右 {} 个单位",
    ],
    [
        "the mark on `{}` sits {} units left of the letter's top",
        "знак над `{}` сдвинут на {} ед. влево от верха буквы",
        "`{}` 上的符号相对字母顶部偏左 {} 个单位",
    ],
    [
        "the arch of `{}` is shaped unlike n's: its underside differs by {}% of the x-height across the counter",
        "арка `{}` не похожа на арку n: её нижний край отличается в среднем на {}% высоты строчных",
        "`{}` 的拱形与 n 不同：其下缘在字腔内平均相差 x 字高的 {}%",
    ],
    [
        "`{}` is centred at {} where the figures' middle is {}: it sits low",
        "центр `{}` на {}, а середина цифр — на {}: знак сидит низко",
        "`{}` 的中心在 {}，而数字的中线在 {}：位置偏低",
    ],
    [
        "`{}` is centred at {} where the figures' middle is {}: it sits high",
        "центр `{}` на {}, а середина цифр — на {}: знак сидит высоко",
        "`{}` 的中心在 {}，而数字的中线在 {}：位置偏高",
    ],
    [
        "the upper terminal of `{}` ends {} where {} end {}",
        "верхний конец `{}` оформлен как {}, а у {} — как {}",
        "`{}` 的上端收笔为 {}，而 {} 为 {}",
    ],
    [
        "the lower terminal of `{}` ends {} where {} end {}",
        "нижний конец `{}` оформлен как {}, а у {} — как {}",
        "`{}` 的下端收笔为 {}，而 {} 为 {}",
    ],
    [
        "the upper terminal of `{}` is cut at {}° where its siblings are cut near {}°",
        "верхний конец `{}` срезан под {}°, а у родственных букв — около {}°",
        "`{}` 的上端切角为 {}°，而同类字母约为 {}°",
    ],
    [
        "the lower terminal of `{}` is cut at {}° where its siblings are cut near {}°",
        "нижний конец `{}` срезан под {}°, а у родственных букв — около {}°",
        "`{}` 的下端切角为 {}°，而同类字母约为 {}°",
    ],
    [
        "the bowl of `{}` is {} units across where the bowls of {} are about {}: it reads pinched",
        "чаша `{}` шириной {} единиц, а чаши {} — около {}: она выглядит зажатой",
        "`{}` 的字碗宽 {} 单位，而 {} 的字碗约为 {}：显得被挤窄",
    ],
    [
        "`{}` is {} tall where the figures are {}: it reads small beside them",
        "`{}` высотой {}, а цифры — {}: рядом с ними знак кажется мелким",
        "`{}` 高 {}，而数字高 {}：与数字并排显得太小",
    ],
    [
        "the dot of `{}` hangs below the baseline by {} units",
        "точка `{}` свисает ниже базовой линии на {} ед.",
        "`{}` 的点低于基线 {} 个单位",
    ],
    [
        "the dot of `{}` floats above the baseline by {} units",
        "точка `{}` висит над базовой линией на {} ед.",
        "`{}` 的点悬在基线上方 {} 个单位",
    ],
    [
        "the gap between the dot of `{}` and the mark above is {} units, under a third of the dot's own height of {}",
        "просвет между точкой `{}` и знаком над ней — {} ед., меньше трети высоты самой точки ({})",
        "`{}` 的点与上方笔画之间的间隙为 {} 个单位，不到点自身高度 {} 的三分之一",
    ],
    [
        "the gap between the dot of `{}` and the mark above is {} units, over twice the dot's own height of {}",
        "просвет между точкой `{}` и знаком над ней — {} ед., больше двух высот самой точки ({})",
        "`{}` 的点与上方笔画之间的间隙为 {} 个单位，超过点自身高度 {} 的两倍",
    ],
    [
        "the dot of `{}` sits {} units right of the mark above it",
        "точка `{}` сдвинута на {} ед. вправо от знака над ней",
        "`{}` 的点相对上方笔画偏右 {} 个单位",
    ],
    [
        "the dot of `{}` sits {} units left of the mark above it",
        "точка `{}` сдвинута на {} ед. влево от знака над ней",
        "`{}` 的点相对上方笔画偏左 {} 个单位",
    ],
    [
        "`{}` tops out at {} where `?` tops out at {}",
        "`{}` поднимается до {}, а `?` — до {}",
        "`{}` 的顶端在 {}，而 `?` 的顶端在 {}",
    ],
    // Joined (cursive) letters.
    [
        "`{}` and `{}` do not join: no ink meets at the seam; redraw where `{}`'s last stroke ends or `{}`'s first starts (`glyph set-skeleton`), then run `font join on` again",
        "`{}` и `{}` не соединяются: на стыке нет общего штриха; перерисуйте конец последнего штриха `{}` или начало первого штриха `{}` (`glyph set-skeleton`), затем снова выполните `font join on`",
        "`{}` 与 `{}` 没有连上：接缝处没有笔画相接；重画 `{}` 最后一笔的终点或 `{}` 第一笔的起点（`glyph set-skeleton`），然后再次运行 `font join on`",
    ],
    [
        "the join from `{}` into `{}` runs through ink: redraw where `{}`'s first stroke starts or `{}`'s last ends (`glyph set-skeleton`), then run `font join on` again",
        "соединение `{}` с `{}` проходит по штрихам: перерисуйте начало первого штриха `{}` или конец последнего штриха `{}` (`glyph set-skeleton`), затем снова выполните `font join on`",
        "从 `{}` 到 `{}` 的连写穿过了笔画：重画 `{}` 第一笔的起点或 `{}` 最后一笔的终点（`glyph set-skeleton`），然后再次运行 `font join on`",
    ],
    [
        "`{}` and `{}` meet with different pens: let both follow the font's pen (`glyph clear-pen`)",
        "`{}` и `{}` встречаются разными перьями: пусть оба следуют перу шрифта (`glyph clear-pen`)",
        "`{}` 与 `{}` 以不同的笔相接：让两者都使用字体的笔（`glyph clear-pen`）",
    ],
    [
        "`{}` and `{}` stand {} than joined letters usually do: space them (`glyph set-sidebearings`)",
        "`{}` и `{}` стоят {}, чем обычно соединённые буквы: поправьте их отступы (`glyph set-sidebearings`)",
        "`{}` 与 `{}` 的间距{}于通常连写的字母：调整它们的边距（`glyph set-sidebearings`）",
    ],
    [
        "the join between `{}` and `{}` bends sharply where its halves meet: set a gentler angle (`font join style --low-angle` or `--high-angle`)",
        "соединение `{}` и `{}` резко изгибается там, где встречаются половины: задайте более мягкий угол (`font join style --low-angle` или `--high-angle`)",
        "`{}` 与 `{}` 之间的连写在两半相接处急弯：设置更平缓的角度（`font join style --low-angle` 或 `--high-angle`）",
    ],
    [
        "the halves of the join between `{}` and `{}` meet at different angles or heights: run `font join on` again so both follow the join style",
        "половины соединения `{}` и `{}` встречаются под разными углами или на разной высоте: снова выполните `font join on`, чтобы обе следовали стилю соединений",
        "`{}` 与 `{}` 之间连写的两半以不同角度或高度相接：再次运行 `font join on` 使两者遵循连写样式",
    ],
    [
        "`{}` and `{}` crowd each other at the join: the strokes run too close and the seam darkens; space them further apart (`glyph set-sidebearings`) or redraw where `{}`'s first stroke starts (`glyph set-skeleton`)",
        "`{}` и `{}` теснят друг друга в соединении: штрихи идут слишком близко и стык темнеет; раздвиньте их (`glyph set-sidebearings`) или перерисуйте начало первого штриха `{}` (`glyph set-skeleton`)",
        "`{}` 与 `{}` 在连写处相互拥挤：笔画靠得太近，接缝发暗；把它们拉开（`glyph set-sidebearings`）或重画 `{}` 第一笔的起点（`glyph set-skeleton`）",
    ],
    [
        "the join from `{}` into `{}` runs flat along the baseline and reads as an underline: let `{}`'s last stroke leave rising (`glyph set-skeleton`), or set a steeper low angle (`font join style --low-angle`)",
        "соединение `{}` с `{}` идёт плоско по базовой линии и читается как подчёркивание: пусть последний штрих `{}` уходит вверх (`glyph set-skeleton`) или задайте нижний угол круче (`font join style --low-angle`)",
        "从 `{}` 到 `{}` 的连写沿基线平直延伸，看起来像下划线：让 `{}` 的最后一笔向上离开（`glyph set-skeleton`），或设置更陡的低处角度（`font join style --low-angle`）",
    ],
    [
        "the font's letters do not join, so there is no join to mark",
        "буквы шрифта не соединяются, отмечать нечего",
        "字体的字母不连写，没有可标记的连写",
    ],
    [
        "the font has no letter `{}`",
        "в шрифте нет буквы `{}`",
        "字体中没有字母 `{}`",
    ],
    [
        "Name a joined letter by its glyph name or its character, as `font join check` lists them.",
        "Назовите соединяемую букву по имени глифа или символом, как их перечисляет `font join check`.",
        "按字形名或字符指定连写字母，与 `font join check` 列出的一致。",
    ],
    [
        "`{}`·`{}` carries no mark",
        "у пары `{}`·`{}` нет отметки",
        "`{}`·`{}` 没有标记",
    ],
    [
        "Run `font join marks` to see the marked pairs.",
        "Выполните `font join marks`, чтобы увидеть отмеченные пары.",
        "运行 `font join marks` 查看已标记的字母对。",
    ],
    [
        "learning needs at least one pair marked good and one marked bad that join; there are {} good and {} bad",
        "для обучения нужна хотя бы одна соединённая пара с отметкой «хорошо» и одна с отметкой «плохо»; сейчас хороших {}, плохих {}",
        "学习至少需要一对标为好、一对标为差的连写字母对；现在有 {} 对好、{} 对差",
    ],
    [
        "Mark pairs with `font join mark <left> <right> good|bad`, then run `font join learn` again. A pair redrawn since it was marked counts once it is marked again.",
        "Отметьте пары командой `font join mark <left> <right> good|bad`, затем снова выполните `font join learn`. Пара, перерисованная после отметки, учитывается, когда её отметят снова.",
        "用 `font join mark <left> <right> good|bad` 标记字母对，然后再次运行 `font join learn`。标记后重画过的字母对需重新标记才会计入。",
    ],
    [
        "a join weight must be a number from 0 up",
        "вес соединения должен быть числом не меньше 0",
        "连写权重必须是不小于 0 的数",
    ],
    [
        "Run `font join learn` to fit the weights to your marks.",
        "Выполните `font join learn`, чтобы подобрать веса по вашим отметкам.",
        "运行 `font join learn` 按你的标记拟合权重。",
    ],
    // One change of the history (`history --id`).
    [
        "the font's history holds no change {}",
        "в истории шрифта нет изменения {}",
        "字体的历史记录中没有更改 {}",
    ],
    // A date that `history --since` or `--until` cannot read.
    [
        "loveletter does not read `{}` as a date for {}",
        "loveletter не понимает `{}` как дату для {}",
        "loveletter 无法将 `{}` 读作 {} 的日期",
    ],
    [
        "Give a date such as 2026-11-14 (the whole day, in this machine's time zone), or a date and time such as 2026-11-14T18:48 or 2026-11-14T18:48:05+03:00.",
        "Укажите дату, например 2026-11-14 (весь день в часовом поясе этого компьютера), или дату и время, например 2026-11-14T18:48 или 2026-11-14T18:48:05+03:00.",
        "请给出日期，例如 2026-11-14（按本机时区的一整天），或日期和时间，例如 2026-11-14T18:48 或 2026-11-14T18:48:05+03:00。",
    ],
    [
        "Run `history` to list the changes with their ids.",
        "Выполните `history`, чтобы увидеть список изменений с их номерами.",
        "运行 `history` 列出各项更改及其编号。",
    ],
    // The join measure's features, as `font join learn` names them.
    [
        "the halves meet at an angle",
        "половины встречаются под углом",
        "两半以一定角度相接",
    ],
    [
        "the halves meet off each other's line",
        "половины встречаются не на одной линии",
        "两半不在同一条线上相接",
    ],
    [
        "the bend changes at the seam",
        "изгиб меняется на стыке",
        "接缝处弯曲突变",
    ],
    [
        "the pen changes at the seam",
        "перо меняется на стыке",
        "接缝处笔宽突变",
    ],
    [
        "the join runs through ink",
        "соединение проходит по штрихам",
        "连写穿过笔画",
    ],
    [
        "the join runs close beside ink",
        "соединение идёт вплотную к штрихам",
        "连写紧贴笔画",
    ],
    [
        "the letters stand closer than usual",
        "буквы стоят теснее обычного",
        "字母比平常靠得更近",
    ],
    [
        "the letters stand further apart than usual",
        "буквы стоят дальше обычного",
        "字母比平常离得更远",
    ],
    [
        "more ink at the seam than in the letters",
        "на стыке больше краски, чем в буквах",
        "接缝处的墨比字母里多",
    ],
    [
        "less ink at the seam than in the letters",
        "на стыке меньше краски, чем в буквах",
        "接缝处的墨比字母里少",
    ],
    [
        "two strokes run side by side within a pen",
        "два штриха идут рядом ближе ширины пера",
        "两笔并行，相距不到一个笔宽",
    ],
    [
        "the join runs flat along the baseline",
        "соединение идёт плоско по базовой линии",
        "连写沿基线平直延伸",
    ],
    [
        "the connecting stroke turns a long way",
        "соединительный штрих сильно поворачивает",
        "连接笔画转向很大",
    ],
    [
        "the join is long for the space it crosses",
        "соединение длинное для промежутка, который пересекает",
        "相对跨越的空白，连写过长",
    ],
    [
        "the stroke thins along the join",
        "штрих истончается на соединении",
        "笔画在连写处变细",
    ],
    [
        "where `{}` meets `{}` the ink steps or spurs instead of running on as one stroke: redraw where `{}`'s last stroke ends or `{}`'s first starts so both run the same way (`glyph set-skeleton`), then run `font join on` again",
        "там, где `{}` встречается с `{}`, штрих ступенькой или шпорой вместо одного плавного: перерисуйте конец последнего штриха `{}` или начало первого штриха `{}`, чтобы они шли одним ходом (`glyph set-skeleton`), затем снова выполните `font join on`",
        "`{}` 与 `{}` 相接处的笔画出现台阶或毛刺，而不是连成一笔：重画 `{}` 最后一笔的终点或 `{}` 第一笔的起点，使两者走向一致（`glyph set-skeleton`），然后再次运行 `font join on`",
    ],
    [
        "the ink steps or spurs where the halves meet",
        "штрих ступенькой или шпорой там, где встречаются половины",
        "两半相接处笔画有台阶或毛刺",
    ],
    [
        "the font's letters do not join, so there is no join to check",
        "буквы шрифта не соединяются, проверять нечего",
        "字体的字母不连写，没有可检查的连写",
    ],
    [
        "a join style needs low under high, angles between -80 and 80 degrees and an overlap of 0 or more",
        "стилю соединений нужны нижняя высота ниже верхней, углы от -80 до 80 градусов и перекрытие не меньше 0",
        "连写样式需要低处低于高处、角度在 -80 到 80 度之间且重叠不小于 0",
    ],
    [
        "Run `font join style` to see the style the font uses now.",
        "Выполните `font join style`, чтобы увидеть стиль, который шрифт использует сейчас.",
        "运行 `font join style` 查看字体当前使用的样式。",
    ],
    [
        "glyph `{}` has no strokes to join from",
        "у глифа `{}` нет штрихов, от которых соединять",
        "字形 `{}` 没有可用来连写的笔画",
    ],
    [
        "no letter of the font can vary",
        "ни одна буква шрифта не может варьироваться",
        "字体中没有可以变化的字母",
    ],
    [
        "Variants are drawn from lowercase letters drawn with strokes: run `glyph derive --all`, then turn variants on again.",
        "Варианты рисуются из строчных букв со штрихами: выполните `glyph derive --all`, затем снова включите варианты.",
        "变体由以笔画绘制的小写字母生成：请运行 `glyph derive --all`，然后再次开启变体。",
    ],
    [
        "natural variation cycles through 2 or 3 forms of a letter, not {}",
        "естественная вариативность чередует 2 или 3 формы буквы, а не {}",
        "自然变化在字母的 2 或 3 个字形间轮换，而不是 {}",
    ],
    [
        "Pass `--count 2` or `--count 3`.",
        "Укажите `--count 2` или `--count 3`.",
        "请传入 `--count 2` 或 `--count 3`。",
    ],
    [
        "the variation amount must be between 0 and 1",
        "сила вариативности должна быть от 0 до 1",
        "变化幅度必须介于 0 与 1 之间",
    ],
    [
        "Pass `--amount 0.6`: 0 draws every variant as the letter, 1 strays the furthest.",
        "Укажите `--amount 0.6`: при 0 каждый вариант совпадает с буквой, при 1 отходит от неё сильнее всего.",
        "请传入 `--amount 0.6`：0 时每个变体与字母相同，1 时偏离最大。",
    ],
    [
        "no letter of the font can be joined",
        "ни одну букву шрифта нельзя соединить",
        "字体中没有可以连写的字母",
    ],
    [
        "Draw its strokes, or run `glyph extract-strokes` on it, then join again.",
        "Нарисуйте его штрихи или выполните для него `glyph extract-strokes`, затем соедините снова.",
        "绘制它的笔画，或对它运行 `glyph extract-strokes`，然后再次连写。",
    ],
    [
        "Joining needs lowercase letters drawn with strokes: run `glyph derive --all`, then join again.",
        "Для соединения нужны строчные буквы, нарисованные штрихами: выполните `glyph derive --all`, затем соедините снова.",
        "连写需要用笔画绘制的小写字母：运行 `glyph derive --all`，然后再次连写。",
    ],
    // Parts and look-alikes.
    [
        "glyph `{}` cannot be built from itself",
        "глиф `{}` нельзя собрать из него самого",
        "字形 `{}` 不能由自身构成",
    ],
    [
        "Name another glyph as the part.",
        "Назовите частью другой глиф.",
        "请指定另一个字形作为部件。",
    ],
    [
        "`{}` is already built from `{}`, so it cannot be a part of it",
        "`{}` уже собран из `{}`, поэтому не может быть его частью",
        "`{}` 已由 `{}` 构成，因此不能成为它的部件",
    ],
    [
        "Run `loveletter glyph detach {}` first, or build `{}` from another glyph.",
        "Сначала запустите `loveletter glyph detach {}` или соберите `{}` из другого глифа.",
        "请先运行 `loveletter glyph detach {}`，或用另一个字形构建 `{}`。",
    ],
    [
        "glyph `{}` has no part `{}`",
        "в глифе `{}` нет части `{}`",
        "字形 `{}` 没有部件 `{}`",
    ],
    ["Its parts are: {}.", "Его части: {}.", "它的部件有：{}。"],
    [
        "`{}` is built from no other glyph; `loveletter glyph add-part {} <glyph>` adds one.",
        "`{}` не собран из других глифов; `loveletter glyph add-part {} <glyph>` добавит часть.",
        "`{}` 不由其他字形构成；`loveletter glyph add-part {} <glyph>` 可添加部件。",
    ],
    [
        "glyph `{}` is built from no other glyph; nothing to detach",
        "глиф `{}` не собран из других глифов; отделять нечего",
        "字形 `{}` 不由其他字形构成；没有可分离的",
    ],
    [
        "Its strokes are already its own; edit them directly.",
        "Его штрихи уже его собственные; правьте их напрямую.",
        "它的笔画已属于自己；请直接编辑。",
    ],
    [
        "`{}` is a mark; a glyph is linked to a letter",
        "`{}` — метка; глиф связывают с буквой",
        "`{}` 是标记；字形应链接到字母",
    ],
    [
        "--scale must be greater than 0, and --at and --rotate numbers",
        "--scale должен быть больше 0, а --at и --rotate — числами",
        "--scale 必须大于 0，--at 和 --rotate 必须是数字",
    ],
    [
        "`{}` draws exact shapes, which cannot be copied scaled, turned or raised",
        "`{}` рисует точные фигуры, их нельзя скопировать с масштабом, поворотом или сдвигом вверх",
        "`{}` 绘制精确形状，不能在缩放、旋转或抬高后复制",
    ],
    [
        "Leave it as a part, or place it upright on the baseline first.",
        "Оставьте его частью или сначала поставьте прямо на базовую линию.",
        "请保留为部件，或先将其正放在基线上。",
    ],
    [
        "Run `loveletter glyph unbake {}` first, so its strokes and parts draw it.",
        "Сначала запустите `loveletter glyph unbake {}`, чтобы его рисовали штрихи и части.",
        "请先运行 `loveletter glyph unbake {}`，让笔画和部件来绘制它。",
    ],
    // Composed ligatures and borrowed glyphs.
    [
        "glyph `{}` has no strokes to compose ligatures from",
        "у глифа `{}` нет штрихов, из которых собрать лигатуры",
        "字形 `{}` 没有可用来组合连字的笔画",
    ],
    [
        "no ligature of `{}` could be composed",
        "ни одну лигатуру с `{}` собрать не удалось",
        "无法组合 `{}` 的任何连字",
    ],
    [
        "a ligature needs letters",
        "лигатуре нужны буквы",
        "连字需要字母",
    ],
    [
        "the font has no `{}` to compose from",
        "в шрифте нет `{}`, из которого можно собрать",
        "字体中没有可用于组合的 `{}`",
    ],
    [
        "glyph `{}` has no strokes to compose from",
        "у глифа `{}` нет штрихов, из которых собрать",
        "字形 `{}` 没有可用于组合的笔画",
    ],
    [
        "{} has no glyph `{}`",
        "в {} нет глифа `{}`",
        "{} 中没有字形 `{}`",
    ],
    [
        "glyph `{}` in {} has only an outline, no strokes to borrow",
        "у глифа `{}` в {} есть только контур, штрихов для заимствования нет",
        "{1} 中的字形 `{0}` 只有轮廓，没有可借用的笔画",
    ],
    [
        "could not open the font to copy from at {}",
        "не удалось открыть шрифт для копирования: {}",
        "无法打开要从中复制的字体：{}",
    ],
    [
        "a circle needs a radius greater than 0",
        "кругу нужен радиус больше 0",
        "圆的半径必须大于 0",
    ],
    [
        "an ellipse needs two radii greater than 0",
        "эллипсу нужны два радиуса больше 0",
        "椭圆需要两个大于 0 的半径",
    ],
    [
        "an arc needs a width greater than 0 and narrower than twice its radius",
        "дуге нужна ширина больше 0 и меньше двух её радиусов",
        "弧的宽度必须大于 0 且小于其半径的两倍",
    ],
    [
        "an arc needs different start and end angles",
        "дуге нужны разные начальный и конечный углы",
        "弧的起始角和终止角必须不同",
    ],
    [
        "a drop needs a radius greater than 0",
        "капле нужен радиус больше 0",
        "水滴的半径必须大于 0",
    ],
    [
        "a drop's apex must lie outside its circle (apex greater than 1)",
        "вершина капли должна лежать вне её круга (apex больше 1)",
        "水滴的尖端必须位于其圆之外（apex 大于 1）",
    ],
    [
        "a flame needs a radius greater than 0",
        "пламени нужен радиус больше 0",
        "火焰的半径必须大于 0",
    ],
    [
        "a flame's tip must rise above its base (height greater than 1)",
        "кончик пламени должен подниматься над основанием (height больше 1)",
        "火焰的尖端必须高于其底部（height 大于 1）",
    ],
    [
        "a flame's tongue must be between 0 and 0.8 of the flame",
        "язычок пламени должен быть от 0 до 0,8 пламени",
        "火焰的内舌必须在火焰的 0 到 0.8 之间",
    ],
    [
        "shape {} ({}): {}",
        "фигура {} ({}): {}",
        "形状 {}（{}）：{}",
    ],
    [
        "{} is not a shape: {}",
        "{} — не фигура: {}",
        "{} 不是形状：{}",
    ],
    [
        "--at `{}` is not a point",
        "--at `{}` — не точка",
        "--at `{}` 不是一个点",
    ],
    [
        "there is no mark `{}`",
        "метки `{}` нет",
        "没有名为 `{}` 的标记",
    ],
    [
        "mark `{}` is still placed in {}",
        "метка `{}` всё ещё стоит в {}",
        "标记 `{}` 仍放置在 {} 中",
    ],
    [
        "glyph `{}` does not place the mark `{}`",
        "в глифе `{}` нет метки `{}`",
        "字形 `{}` 没有放置标记 `{}`",
    ],
    [
        "--scale must be greater than 0 and --rotate a number",
        "--scale должен быть больше 0, а --rotate — числом",
        "--scale 必须大于 0，--rotate 必须是数字",
    ],
    [
        "glyph `{}` has no placed mark number {}",
        "в глифе `{}` нет поставленной метки номер {}",
        "字形 `{}` 没有第 {} 个放置的标记",
    ],
    [
        "the {} needs its {}",
        "фигуре {} нужен параметр: {}",
        "{} 需要其 {}",
    ],
    [
        "there is no shape kind `{}`",
        "вида фигуры `{}` нет",
        "没有形状类型 `{}`",
    ],
    // Next steps.
    [
        "Give it a code point, or set its own pen with `glyph set-pen`.",
        "Задайте ему кодовую точку или собственное перо через `glyph set-pen`.",
        "请为它指定码位，或用 `glyph set-pen` 设置它自己的笔。",
    ],
    [
        "Draw its strokes, or run `glyph extract-strokes` on it, then compose again.",
        "Нарисуйте его штрихи или выполните для него `glyph extract-strokes`, затем соберите снова.",
        "请绘制其笔画，或对其运行 `glyph extract-strokes`，然后重新组合。",
    ],
    [
        "Add the letters they are made of (i, l, t, b, h, k, j), then compose again.",
        "Добавьте буквы, из которых они состоят (i, l, t, b, h, k, j), затем соберите снова.",
        "请添加组成它们的字母（i、l、t、b、h、k、j），然后重新组合。",
    ],
    [
        "Run `font glyphs` on that font to see the names it has.",
        "Выполните `font glyphs` для того шрифта, чтобы увидеть его имена.",
        "对该字体运行 `font glyphs` 查看其中的名称。",
    ],
    [
        "Run `glyph extract-strokes` on it in that font first, so it has a skeleton to lend.",
        "Сначала выполните для него `glyph extract-strokes` в том шрифте, чтобы у него появился скелет.",
        "请先在该字体中对其运行 `glyph extract-strokes`，使其有可借出的骨架。",
    ],
    [
        "Give the path of a loveletter font (.designspace or .ufo); a compiled font has no skeletons to lend.",
        "Укажите путь к шрифту loveletter (.designspace или .ufo); у скомпилированного шрифта нет скелетов.",
        "请给出 loveletter 字体的路径（.designspace 或 .ufo）；已编译的字体没有可借出的骨架。",
    ],
    [
        "Give `--by` in x-heights: positive opens the mouth, negative closes it, for example `--by -0.05`.",
        "Укажите `--by` в высотах строчных: положительное число открывает раствор, отрицательное закрывает, например `--by -0.05`.",
        "以 x 字高为单位给出 `--by`：正数打开开口，负数收拢，例如 `--by -0.05`。",
    ],
    [
        "For example `glyph aperture c e a s --by 0.05`.",
        "Например, `glyph aperture c e a s --by 0.05`.",
        "例如 `glyph aperture c e a s --by 0.05`。",
    ],
    [
        "Run `glyph unbake` (or `glyph extract-strokes`) first.",
        "Сначала выполните `glyph unbake` (или `glyph extract-strokes`).",
        "请先运行 `glyph unbake`（或 `glyph extract-strokes`）。",
    ],
    [
        "The aperture belongs to open letters such as c, e, a and s; `glyph measure` shows it.",
        "Апертура есть у открытых букв, таких как c, e, a и s; её показывает `glyph measure`.",
        "开口属于 c、e、a、s 这类开放字母；`glyph measure` 会显示它。",
    ],
    [
        "Its mouth is drawn by stroke ends that meet other strokes; move them with `glyph set-skeleton`.",
        "Его раствор образуют концы штрихов, которые сходятся с другими штрихами; сдвиньте их через `glyph set-skeleton`.",
        "它的开口由与其他笔画相接的笔画末端构成；请用 `glyph set-skeleton` 移动它们。",
    ],
    [
        "Draw its terminals with `glyph set-skeleton`, or try a smaller `--by`.",
        "Нарисуйте его окончания через `glyph set-skeleton` или попробуйте меньшее `--by`.",
        "请用 `glyph set-skeleton` 绘制其末端，或尝试更小的 `--by`。",
    ],
    [
        "Write `arc(cx,cy,rx,ry,a0,a1)`: centre, radii, and start and end angles in degrees, for example `arc(250,250,200,200,45,315)`.",
        "Пишите `arc(cx,cy,rx,ry,a0,a1)`: центр, радиусы, начальный и конечный углы в градусах, например `arc(250,250,200,200,45,315)`.",
        "写作 `arc(cx,cy,rx,ry,a0,a1)`：圆心、半径，以及以度为单位的起止角，例如 `arc(250,250,200,200,45,315)`。",
    ],
    [
        "Use absolute or relative M, L, C, Q, Z commands, for example `M 0 0 L 100 500`, or `arc(cx,cy,rx,ry,a0,a1)`.",
        "Используйте абсолютные или относительные команды M, L, C, Q, Z, например `M 0 0 L 100 500`, или `arc(cx,cy,rx,ry,a0,a1)`.",
        "请使用绝对或相对的 M、L、C、Q、Z 命令，例如 `M 0 0 L 100 500`，或 `arc(cx,cy,rx,ry,a0,a1)`。",
    ],
    [
        "Known scripts: {}.",
        "Известные письменности: {}.",
        "已知文字：{}。",
    ],
    [
        "Did you mean `{}`?",
        "Возможно, вы имели в виду `{}`?",
        "您是否想输入 `{}`？",
    ],
    [
        "A glyph is a conjunct, a reduced form or a reph; keep the one that is true of it.",
        "Глиф — это лигатура, сокращённая форма или реф; оставьте то, что верно.",
        "字形可以是合体字、简化形式或 reph；保留符合实际的一种。",
    ],
    [
        "Bake or import an outline first.",
        "Сначала запеките или импортируйте контур.",
        "请先烘焙或导入轮廓。",
    ],
    [
        "Both fonts need drawn glyphs: run `glyph derive --all` first.",
        "В обоих шрифтах нужны нарисованные глифы: сначала выполните `glyph derive --all`.",
        "两个字体都需要已绘制的字形：请先运行 `glyph derive --all`。",
    ],
    [
        "Choose another directory or family name.",
        "Выберите другую папку или название семейства.",
        "请选择其他目录或字族名称。",
    ],
    [
        "Compare against a font that covers this font's script.",
        "Сравнивайте со шрифтом, который охватывает эту письменность.",
        "请与涵盖此字体文字的字体进行对比。",
    ],
    [
        "Derive or draw it first.",
        "Сначала выведите или нарисуйте его.",
        "请先派生或绘制它。",
    ],
    [
        "Give the glyph an outline first: `font import --against`, `glyph autotrace`, or `glyph set-outline`.",
        "Сначала дайте глифу контур: `font import --against`, `glyph autotrace` или `glyph set-outline`.",
        "请先为字形提供轮廓：`font import --against`、`glyph autotrace` 或 `glyph set-outline`。",
    ],
    [
        "Give the gradient a start and an end that differ, in glyph units.",
        "Задайте градиенту разные начало и конец в единицах глифа.",
        "请为渐变指定不同的起点与终点（以字形单位计）。",
    ],
    [
        "Give those glyphs a shape that keeps its contours at every weight, or lighten the master: {}",
        "Дайте этим глифам форму, которая сохраняет контуры при любом весе, или облегчите мастер: {}",
        "请让这些字形在各字重下都保持轮廓，或减轻母版：{}",
    ],
    [
        "List every consonant the conjunct is built from, at least two.",
        "Перечислите все согласные лигатуры, не меньше двух.",
        "请列出构成合体字的所有辅音，至少两个。",
    ],
    [
        "Move the point instead, or delete the whole stroke.",
        "Лучше сдвиньте точку или удалите весь штрих.",
        "请改为移动该点，或删除整个笔画。",
    ],
    [
        "Name a built font file (.ttf, .otf or .ttc) to compare against.",
        "Укажите собранный файл шрифта (.ttf, .otf или .ttc) для сравнения.",
        "请指定用于对比的已构建字体文件（.ttf、.otf 或 .ttc）。",
    ],
    [
        "Name a form after its letter: `ka.half`, `ra.reph`.",
        "Называйте форму по её букве: `ka.half`, `ra.reph`.",
        "请以字母命名形式：`ka.half`、`ra.reph`。",
    ],
    [
        "Name a form for the letter it belongs to: `beh.init`, `beh.medi`, `beh.fina` or `beh.isol`.",
        "Называйте форму по её букве: `beh.init`, `beh.medi`, `beh.fina` или `beh.isol`.",
        "请以所属字母命名形式：`beh.init`、`beh.medi`、`beh.fina` 或 `beh.isol`。",
    ],
    [
        "Name the form `<letter>.init`, `<letter>.medi`, `<letter>.fina` or `<letter>.isol`, or leave it off.",
        "Назовите форму `<буква>.init`, `<буква>.medi`, `<буква>.fina` или `<буква>.isol` либо уберите её.",
        "请将形式命名为 `<字母>.init`、`<字母>.medi`、`<字母>.fina` 或 `<字母>.isol`，或将其去掉。",
    ],
    [
        "Name two or more glyphs, or none to make it an ordinary glyph.",
        "Назовите два глифа или больше, либо ни одного, чтобы глиф стал обычным.",
        "请写出两个或更多字形，或不写以使其成为普通字形。",
    ],
    [
        "Name the word's glyphs in order, as in `glyph set-ligature {} --of ge-cy,a-cy,ze-cy --whole-word`.",
        "Назовите глифы слова по порядку, например `glyph set-ligature {} --of ge-cy,a-cy,ze-cy --whole-word`.",
        "请按顺序写出这个词的字形，例如 `glyph set-ligature {} --of ge-cy,a-cy,ze-cy --whole-word`。",
    ],
    [
        "Pass a .designspace, a .ufo, or a directory that holds one designspace.",
        "Укажите .designspace, .ufo или папку с одним designspace.",
        "请提供 .designspace、.ufo 或包含一个 designspace 的目录。",
    ],
    [
        "Pick an on-curve point whose outgoing segment has the other shape.",
        "Выберите точку на кривой, у которой следующий отрезок другой формы.",
        "请选择一个曲线上的点，其后续线段为另一种形状。",
    ],
    [
        "Pick an on-curve point; its controls go with it.",
        "Выберите точку на кривой; её управляющие точки уйдут вместе с ней.",
        "请选择一个曲线上的点；其控制点会随之移动。",
    ],
    [
        "Pick an on-curve point; the segment that ends there is split at its middle.",
        "Выберите точку на кривой; отрезок, который там заканчивается, разделится посередине.",
        "请选择一个曲线上的点；止于该点的线段会从中间拆分。",
    ],
    [
        "Pick the next point along the path.",
        "Выберите следующую точку на пути.",
        "请选择路径上的下一个点。",
    ],
    [
        "Points are added and deleted on one subpath at a time.",
        "Точки добавляются и удаляются в одном подпути за раз.",
        "每次只能在一个子路径上添加或删除点。",
    ],
    [
        "Registered tags include wght, wdth, opsz, ital, slnt.",
        "Зарегистрированные теги: wght, wdth, opsz, ital, slnt.",
        "已注册的标签包括 wght、wdth、opsz、ital、slnt。",
    ],
    [
        "Run `check` and fix what it reports, then build again.",
        "Выполните `check`, исправьте найденное и соберите снова.",
        "请运行 `check` 并修复其报告的问题，然后重新构建。",
    ],
    [
        "Run `font masters` to see them.",
        "Выполните `font masters`, чтобы их увидеть.",
        "运行 `font masters` 查看它们。",
    ],
    [
        "Run `font set-axes` and `font set-master` first, or build a static font.",
        "Сначала выполните `font set-axes` и `font set-master` или соберите статический шрифт.",
        "请先运行 `font set-axes` 与 `font set-master`，或构建静态字体。",
    ],
    [
        "Run `font set-axes` first.",
        "Сначала выполните `font set-axes`.",
        "请先运行 `font set-axes`。",
    ],
    [
        "To keep the cell of {}, this glyph's sides add up to {}: left {} goes with right {}. Or run `font set-monospace --off` first.",
        "Чтобы сохранить ячейку {}, поля этого глифа в сумме должны давать {}: левому {} соответствует правое {}. Или сначала выполните `font set-monospace --off`.",
        "要保持 {} 的单元宽度，此字形两侧边距之和须为 {}：左边距 {} 对应右边距 {}。或先运行 `font set-monospace --off`。",
    ],
    [
        "Run `font set-monospace --off` first.",
        "Сначала выполните `font set-monospace --off`.",
        "请先运行 `font set-monospace --off`。",
    ],
    [
        "Run `font set-monospace --off` to change advances one by one, or `font set-monospace --advance <width>` to change all of them.",
        "Выполните `font set-monospace --off`, чтобы менять ширины по одной, или `font set-monospace --advance <width>`, чтобы изменить все.",
        "运行 `font set-monospace --off` 以逐个更改字宽，或运行 `font set-monospace --advance <width>` 以全部更改。",
    ],
    [
        "Run `glyph bake` first if the outline is what you mean to learn from.",
        "Сначала выполните `glyph bake`, если учиться нужно у контура.",
        "如果要以轮廓为学习对象，请先运行 `glyph bake`。",
    ],
    [
        "Run `glyph bake` first, or edit the strokes instead.",
        "Сначала выполните `glyph bake` или правьте штрихи.",
        "请先运行 `glyph bake`，或改为编辑笔画。",
    ],
    [
        "Run `glyph derive --all` or draw glyphs with `glyph set-skeleton`.",
        "Выполните `glyph derive --all` или нарисуйте глифы через `glyph set-skeleton`.",
        "运行 `glyph derive --all`，或用 `glyph set-skeleton` 绘制字形。",
    ],
    [
        "Run `glyph list` to see the glyphs in this font.",
        "Выполните `glyph list`, чтобы увидеть глифы шрифта.",
        "运行 `glyph list` 查看此字体中的字形。",
    ],
    [
        "Run `glyph set-skeleton` to draw it, or `glyph set-components` to build it from other glyphs.",
        "Выполните `glyph set-skeleton`, чтобы нарисовать его, или `glyph set-components`, чтобы собрать его из других глифов.",
        "运行 `glyph set-skeleton` 绘制它，或运行 `glyph set-components` 用其他字形组合它。",
    ],
    [
        "Run `glyph unbake` first to edit strokes again.",
        "Сначала выполните `glyph unbake`, чтобы снова править штрихи.",
        "请先运行 `glyph unbake` 以重新编辑笔画。",
    ],
    [
        "Run `glyph unbake` first.",
        "Сначала выполните `glyph unbake`.",
        "请先运行 `glyph unbake`。",
    ],
    [
        "Say which form it is: a `conjunct_of`, a `half_form` position or `reph`.",
        "Скажите, какая это форма: `conjunct_of`, положение `half_form` или `reph`.",
        "请说明它是哪种形式：`conjunct_of`、`half_form` 位置或 `reph`。",
    ],
    [
        "The ink is thinner than a cell of the raster; check the outline's scale.",
        "Краска тоньше клетки растра; проверьте масштаб контура.",
        "墨迹比栅格单元还细；请检查轮廓的缩放。",
    ],
    ["The masters are: {}.", "Мастеры: {}.", "母版有：{}。"],
    [
        "Use none (no remark), low, medium or high (the worst remark still allowed).",
        "Используйте none (без замечаний), low, medium или high (худшее допустимое замечание).",
        "请使用 none（无备注）、low、medium 或 high（仍允许的最严重备注）。",
    ],
    [
        "Use one of: {}.",
        "Используйте одно из: {}.",
        "请使用以下之一：{}。",
    ],
    [
        "Use text or display.",
        "Используйте text или display.",
        "请使用 text 或 display。",
    ],
    [
        "Wait for it to finish, or close the other app.",
        "Подождите, пока он закончит, или закройте другую программу.",
        "请等待其完成，或关闭另一个应用。",
    ],
    [
        "Weigh one of: {}.",
        "Задайте вес одному из: {}.",
        "请为以下之一设置权重：{}。",
    ],
    [
        "Write it as U+ and four hex digits, like U+0061.",
        "Запишите как U+ и четыре шестнадцатеричные цифры, например U+0061.",
        "请写成 U+ 加四位十六进制数字，例如 U+0061。",
    ],
    [
        "Write one letter, like a, or its number, like U+0061.",
        "Напишите одну букву, например a, или её номер, например U+0061.",
        "请写一个字母，例如 a，或其编号，例如 U+0061。",
    ],
    [
        "Use one of: en, ru, zh-Hans.",
        "Используйте одно из: en, ru, zh-Hans.",
        "请使用以下之一：en、ru、zh-Hans。",
    ],
    // Moving glyphs to new lines, new ligatures, and the brief against the pens.
    [
        "the lines are where they were, so there is nothing to move",
        "линии остались на месте, двигать нечего",
        "参考线没有变化，无需移动",
    ],
    [
        "Pass a new --x-height, --cap-height, --ascender or --descender.",
        "Укажите новое значение --x-height, --cap-height, --ascender или --descender.",
        "请传入新的 --x-height、--cap-height、--ascender 或 --descender。",
    ],
    [
        "a ligature is made of two or more glyphs",
        "лигатура состоит из двух или более глифов",
        "连字由两个或更多字形组成",
    ],
    [
        "Pass the glyphs it replaces in order, e.g. `--ligature-of f,i`.",
        "Перечислите заменяемые глифы по порядку, например `--ligature-of f,i`.",
        "按顺序传入它替换的字形，例如 `--ligature-of f,i`。",
    ],
    [
        "Pick another name, or `glyph set-ligature` to make the existing glyph one.",
        "Выберите другое имя или сделайте лигатурой существующий глиф: `glyph set-ligature`.",
        "请换一个名称，或用 `glyph set-ligature` 把已有字形设为连字。",
    ],
    [
        "the brief says `{}` but the drawn glyphs' pens are {} units wide on average",
        "в описании сказано `{}`, но перья нарисованных глифов в среднем шириной {} единиц",
        "设计说明写着 `{}`，但已绘制字形的笔宽平均为 {} 单位",
    ],
    [
        "the brief says `{}` but the drawn glyphs' pens have a contrast of {} on average",
        "в описании сказано `{}`, но контраст перьев нарисованных глифов в среднем {}",
        "设计说明写着 `{}`，但已绘制字形的笔画对比度平均为 {}",
    ],
    // `font release-web --the-rest`.
    [
        "Pass a short word, such as `--the-rest rest`.",
        "Передайте короткое слово, например `--the-rest rest`.",
        "请写一个短词，例如 `--the-rest rest`。",
    ],
    // A release that ran out of disk.
    [
        "The disk is full. Free space where the folder is written (`du -sh` on what grew, the build folder and a session's temporary folders are the usual ones) and run the release again; nothing that was written so far is needed.",
        "Диск заполнен. Освободите место там, куда пишется папка (`du -sh` покажет, что выросло; обычно это папка сборки и временные папки сеанса) и запустите выпуск снова; уже записанное не нужно.",
        "磁盘已满。请释放写入文件夹所在磁盘的空间（用 `du -sh` 查看增长的内容，通常是构建文件夹和会话的临时文件夹），然后重新运行发布；已经写出的文件都不再需要。",
    ],
    // `render rows` (the Compare Text window).
    [
        "the font's history holds no change to go back to",
        "в истории шрифта нет изменений, к которым можно вернуться",
        "字体的历史中没有可以回退的更改",
    ],
    [
        "no font file and no installed font is named `{}`",
        "нет ни файла шрифта, ни установленного шрифта с именем `{}`",
        "没有名为 `{}` 的字体文件或已安装字体",
    ],
    [
        "Name the face as `render rows` does: `font:<path>` for a built font file or another loveletter font (`font:<path>#<style>` for its style), or `font:<name>` for an installed font, as in `--against 'font:Hiragino Sans GB'`.",
        "Назовите шрифт так же, как в `render rows`: `font:<path>` — собранный файл шрифта или другой шрифт loveletter (`font:<path>#<style>` — его начертание), `font:<name>` — установленный шрифт, например `--against 'font:Hiragino Sans GB'`.",
        "按 `render rows` 的写法指定字体：`font:<path>` 表示构建好的字体文件或另一个 loveletter 字体（`font:<path>#<style>` 表示其中的样式），`font:<name>` 表示已安装的字体，例如 `--against 'font:Hiragino Sans GB'`。",
    ],
    // Styles of a family.
    [
        "the family has no style called `{}`",
        "в семействе нет начертания `{}`",
        "字体家族中没有名为 `{}` 的样式",
    ],
    [
        "Its styles are: {}. Run `font styles` to list them.",
        "Его начертания: {}. Список покажет `font styles`.",
        "它的样式有：{}。运行 `font styles` 可列出它们。",
    ],
    [
        "a style needs a name",
        "начертанию нужно имя",
        "样式需要一个名称",
    ],
    [
        "Pass a name such as Bold, Italic or Bold Italic.",
        "Укажите имя, например Bold, Italic или Bold Italic.",
        "请提供名称，例如 Bold、Italic 或 Bold Italic。",
    ],
    [
        "the family already has a style called `{}`",
        "в семействе уже есть начертание `{}`",
        "字体家族中已有名为 `{}` 的样式",
    ],
    [
        "Choose another name, or work in it with --in-style.",
        "Выберите другое имя или работайте в нём через --in-style.",
        "请换一个名称，或使用 --in-style 处理它。",
    ],
    [
        "Move it away or choose another style name.",
        "Уберите его или выберите другое имя начертания.",
        "请移走它，或换一个样式名称。",
    ],
    [
        "`{}` is the family's first style; the others are drawn from it",
        "`{}` — первое начертание семейства; остальные нарисованы по нему",
        "`{}` 是字体家族的第一个样式；其他样式都由它绘制而来",
    ],
    [
        "Remove the other styles instead, or start a new family.",
        "Удалите вместо него другие начертания или начните новое семейство.",
        "请改为删除其他样式，或新建一个字体家族。",
    ],
    [
        "glyph `{}` is a baked outline in the family's first style; there is no skeleton to follow",
        "глиф `{}` в первом начертании семейства — запечённый контур; следовать нечему",
        "字形 `{}` 在字体家族的第一个样式中是烘焙轮廓，没有可遵循的骨架",
    ],
    [
        "Draw it with strokes in the first style (`glyph extract-strokes`), then match the family.",
        "Нарисуйте его штрихами в первом начертании (`glyph extract-strokes`), затем верните к семейству.",
        "请先在第一个样式中用笔画绘制它（`glyph extract-strokes`），再与家族保持一致。",
    ],
    [
        "glyph `{}` already follows the family",
        "глиф `{}` уже следует семейству",
        "字形 `{}` 已与家族一致",
    ],
    [
        "Nothing to do; `glyph show --in-style <name>` says `overridden: false`.",
        "Делать нечего: `glyph show --in-style <name>` показывает `overridden: false`.",
        "无需操作；`glyph show --in-style <name>` 显示 `overridden: false`。",
    ],
    [
        "`{}` is a master drawn from the family's glyphs, not a style of its own",
        "`{}` — мастер, нарисованный по глифам семейства, а не отдельное начертание",
        "`{}` 是由家族字形绘制的母版，而不是独立的样式",
    ],
    [
        "Read it with `layout <text> --master {}` or `render … --master {}`; to edit it glyph by glyph, make it a designspace source.",
        "Смотрите его через `layout <text> --master {}` или `render … --master {}`; чтобы править его по глифам, сделайте его источником в designspace.",
        "请用 `layout <text> --master {}` 或 `render … --master {}` 查看；若要逐个字形编辑，请把它设为 designspace 源。",
    ],
    [
        "say which style to bring back to the family",
        "скажите, какое начертание вернуть к семейству",
        "请说明要与家族保持一致的样式",
    ],
    [
        "Pass --in-style <name>, e.g. `glyph match-family {} --in-style Bold`; `font styles` lists the styles.",
        "Укажите --in-style <name>, например `glyph match-family {} --in-style Bold`; список начертаний покажет `font styles`.",
        "请传入 --in-style <name>，例如 `glyph match-family {} --in-style Bold`；`font styles` 会列出所有样式。",
    ],
    [
        "the family has {} styles; each builds to a file of its own",
        "в семействе {} начертаний; каждое собирается в свой файл",
        "字体家族有 {} 个样式；每个样式生成各自的文件",
    ],
    [
        "Pass --out <folder> to build every style, or --in-style <name> --out <file.ttf> for one.",
        "Укажите --out <папка>, чтобы собрать все начертания, или --in-style <name> --out <файл.ttf> для одного.",
        "传入 --out <文件夹> 以生成所有样式，或用 --in-style <name> --out <file.ttf> 生成一个。",
    ],
    [
        "a lone UFO has no family to add a style to",
        "у отдельного UFO нет семейства, в которое можно добавить начертание",
        "单独的 UFO 没有可添加样式的字体家族",
    ],
    [
        "Open the font through its .designspace (`font new` makes one).",
        "Откройте шрифт через его .designspace (его создаёт `font new`).",
        "请通过其 .designspace 打开字体（`font new` 会创建一个）。",
    ],
    [
        "a lone UFO has no family to remove a style from",
        "у отдельного UFO нет семейства, из которого можно убрать начертание",
        "单独的 UFO 没有可删除样式的字体家族",
    ],
    [
        "this style draws the glyph its own way",
        "это начертание рисует глиф по-своему",
        "该样式以自己的方式绘制此字形",
    ],
    [
        "this style has a baked outline of its own",
        "у этого начертания свой запечённый контур",
        "该样式有自己的烘焙轮廓",
    ],
    [
        "this style gives the mark its own shape",
        "в этом начертании у метки своя форма",
        "该样式为此标记设定了自己的形状",
    ],
    [
        "this style has no such glyph",
        "в этом начертании нет такого глифа",
        "该样式中没有这个字形",
    ],
    [
        "this style places its anchors its own way",
        "это начертание расставляет якоря по-своему",
        "该样式以自己的方式放置锚点",
    ],
    // Why an outline override moves nothing (`glyph override list`'s
    // `stale`), as the editor's marker of a stale correction says it.
    [
        "its stroke is not in the drawing any more",
        "её штриха больше нет в рисунке",
        "其笔画已不在绘图中",
    ],
    [
        "its stroke was redrawn since the override was made",
        "её штрих перерисован после того, как правку сделали",
        "修正之后其笔画已被重新绘制",
    ],
    [
        "no outline point lies near its place",
        "рядом с её местом нет точки контура",
        "其位置附近没有轮廓点",
    ],
    [
        "its point has no such handle: the outline runs straight there",
        "у её точки нет такого рычага: контур там идёт прямо",
        "其点没有该控制柄：轮廓在此处是直的",
    ],
    [
        "another override moves the same point",
        "ту же точку сдвигает другая правка",
        "另一处修正移动了同一个点",
    ],
    [
        "this style overrides the outline its own way",
        "это начертание правит контур по-своему",
        "该样式以自己的方式修正轮廓",
    ],
    [
        "the new skeleton would move this style's drawing past the tolerance",
        "новый скелет сдвинул бы рисунок этого начертания дальше допуска",
        "新骨架会使该样式的字形偏移超出容差",
    ],
    [
        "this style places the parts its own way",
        "это начертание расставляет части по-своему",
        "该样式以自己的方式放置部件",
    ],
    [
        "this style draws the glyph with parts of its own",
        "это начертание рисует глиф своими частями",
        "该样式用自己的部件绘制此字形",
    ],
    [
        "the font was likely written by a newer Loveletter: this build does not know the member `{}` in {}",
        "шрифт, вероятно, записан более новой версией Loveletter: эта сборка не знает элемент `{}` в {}",
        "此字体可能由较新的 Loveletter 写入：此版本不认识 {1} 中的成员 `{0}`",
    ],
    [
        "this font's joined forms were drawn by an older Loveletter than this one: the joins may no longer match the code that picks them",
        "соединительные формы этого шрифта нарисованы более старой версией Loveletter: соединения могут больше не соответствовать коду, который их выбирает",
        "此字体的连写形由较旧的 Loveletter 绘制：连写可能已与选择它们的代码不符",
    ],
    [
        "this font's joined forms were drawn by join engine {} and this Loveletter's is {}: the joins may no longer match the code that picks them",
        "соединительные формы этого шрифта нарисованы движком соединений {}, а в этой версии Loveletter — {}: соединения могут больше не соответствовать коду, который их выбирает",
        "此字体的连写形由连写引擎 {} 绘制，而此 Loveletter 的是 {}：连写可能已与选择它们的代码不符",
    ],
    [
        "Run `font join on`: the joined forms were drawn by an older Loveletter.",
        "Выполните `font join on`: соединительные формы нарисованы более старой версией Loveletter.",
        "请运行 `font join on`：连写形由较旧的 Loveletter 绘制。",
    ],
    [
        "the letters are not drawn to join: only {} of the {} ends of the {} lowercase letters plug into a join ({}%; `font join on` joins from 50%)",
        "буквы нарисованы не для соединения: только {} из {} концов {} строчных букв подходят к соединению ({}%; `font join on` соединяет от 50%)",
        "这些字母不是为连写而画的：{2} 个小写字母的 {1} 个端点中只有 {0} 个能接上连笔（{3}%；`font join on` 从 50% 起连写）",
    ],
    [
        "Run `font join convert` to redraw the letters from the cursive skeletons, or start the font from a cursive template (`latin-cursive`, `cyrillic-cursive`). `font join readiness` names every end that does not plug in. `font join on --force` joins the letters as they are.",
        "Выполните `font join convert`, чтобы перерисовать буквы по скелетам рукописного шаблона, или начните шрифт с рукописного шаблона (`latin-cursive`, `cyrillic-cursive`). `font join readiness` называет каждый конец, который не подходит к соединению. `font join on --force` соединяет буквы такими, какие они есть.",
        "请运行 `font join convert`，按连写骨架重画字母，或从连写模板（`latin-cursive`、`cyrillic-cursive`）开始制作字体。`font join readiness` 会列出每个接不上的端点。`font join on --force` 按字母现在的样子连写。",
    ],
    [
        "No cursive skeleton is drawn for this font's scripts, so `font join convert` has nothing to redraw its letters from. Draw the strokes that lead in and out yourself; `font join readiness` names every end that does not plug in. `font join on --force` joins the letters as they are.",
        "Для письменностей этого шрифта рукописные скелеты не нарисованы, поэтому `font join convert` не из чего перерисовать его буквы. Нарисуйте входящие и выходящие штрихи сами; `font join readiness` называет каждый конец, который не подходит к соединению. `font join on --force` соединяет буквы такими, какие они есть.",
        "这款字体的文字没有连写骨架，所以 `font join convert` 没有可用来重画字母的依据。请自己画出引入和引出的笔画；`font join readiness` 会列出每个接不上的端点。`font join on --force` 按字母现在的样子连写。",
    ],
    [
        "this font was saved by a newer Loveletter (format {}); this one reads format {}",
        "этот шрифт сохранён более новой версией Loveletter (формат {}); эта читает формат {}",
        "此字体由较新的 Loveletter 保存（格式 {}）；此版本读取格式 {}",
    ],
    [
        "Update Loveletter, then open the font again.",
        "Обновите Loveletter и откройте шрифт снова.",
        "请更新 Loveletter，然后重新打开字体。",
    ],
    [
        "glyph `{}` holds data this Loveletter cannot read: {}",
        "глиф `{}` содержит данные, которые эта версия Loveletter не может прочитать: {}",
        "字形 `{}` 含有此版本 Loveletter 无法读取的数据：{}",
    ],
    [
        "The font may have been saved by a newer Loveletter: update the app, then open it again.",
        "Возможно, шрифт сохранён более новой версией Loveletter: обновите приложение и откройте шрифт снова.",
        "此字体可能由较新的 Loveletter 保存：请更新应用，然后重新打开。",
    ],
    // Notes.
    [
        "a note needs some text",
        "заметке нужен текст",
        "注释需要文字",
    ],
    [
        "Say what should change, e.g. --text \"too connected\".",
        "Скажите, что нужно изменить, например --text \"слишком слитно\".",
        "说明需要改什么，例如 --text \"太连在一起了\"。",
    ],
    [
        "a note needs an author",
        "у заметки должен быть автор",
        "注释需要作者",
    ],
    [
        "a note's region needs a width and a height greater than 0",
        "у области заметки ширина и высота должны быть больше 0",
        "注释区域的宽度和高度必须大于 0",
    ],
    [
        "Pass --region x,y,width,height in font units.",
        "Передайте --region x,y,ширина,высота в единицах шрифта.",
        "请以字体单位传入 --region x,y,宽,高。",
    ],
    [
        "a note on text needs the text it is about",
        "заметке о тексте нужен сам текст",
        "关于文本的注释需要该文本",
    ],
    [
        "an open note cannot name the change that resolved it",
        "открытая заметка не может называть изменение, которое её закрыло",
        "未解决的注释不能指明解决它的更改",
    ],
    [
        "the note says it is {}, not {}",
        "заметка называет себя {}, а не {}",
        "该注释自称为 {}，而不是 {}",
    ],
    ["there is no note {}", "заметки {} нет", "没有注释 {}"],
    [
        "Run `loveletter note list` to see the notes and their ids.",
        "Выполните `loveletter note list`, чтобы увидеть заметки и их номера.",
        "运行 `loveletter note list` 查看注释及其编号。",
    ],
    [
        "glyph `{}` has no handle `{}`",
        "у глифа `{}` нет точки `{}`",
        "字形 `{}` 没有控制点 `{}`",
    ],
    [
        "Run `loveletter glyph show {}` to see its strokes; handles are named handle-<stroke>-<n>.",
        "Выполните `loveletter glyph show {}`, чтобы увидеть его штрихи; точки называются handle-<штрих>-<n>.",
        "运行 `loveletter glyph show {}` 查看其笔画；控制点命名为 handle-<笔画>-<n>。",
    ],
    [
        "note {} is already open",
        "заметка {} уже открыта",
        "注释 {} 已经是打开状态",
    ],
    [
        "say what the note is about",
        "скажите, к чему относится заметка",
        "请说明注释针对什么",
    ],
    [
        "Pass --glyph <name> (with --region or --handle for a part of it) or --text-run <text>.",
        "Передайте --glyph <имя> (с --region или --handle для его части) или --text-run <текст>.",
        "请传入 --glyph <名称>（用 --region 或 --handle 指定其一部分）或 --text-run <文本>。",
    ],
    [
        "there is no change #{} in the history",
        "в истории нет изменения #{}",
        "历史记录中没有更改 #{}",
    ],
    [
        "Run `loveletter history` and pass the id of the change that answered the note.",
        "Выполните `loveletter history` и передайте номер изменения, которое ответило на заметку.",
        "运行 `loveletter history`，并传入回应该注释的更改编号。",
    ],
    [
        "change #{} “{}” was undone, so it answers nothing now",
        "изменение #{} «{}» отменено, поэтому сейчас оно ни на что не отвечает",
        "更改 #{}“{}”已被撤销，因此现在它不回应任何内容",
    ],
    [
        "Run `loveletter redo --id {}` first, or name the change that is in the font.",
        "Сначала выполните `loveletter redo --id {}` или назовите изменение, которое есть в шрифте.",
        "请先运行 `loveletter redo --id {}`，或指明字体中存在的更改。",
    ],
    [
        "`{}` is not a region",
        "`{}` — не область",
        "`{}` 不是一个区域",
    ],
    [
        "Pass --region x,y,width,height in font units, e.g. --region 100,0,200,300.",
        "Передайте --region x,y,ширина,высота в единицах шрифта, например --region 100,0,200,300.",
        "请以字体单位传入 --region x,y,宽,高，例如 --region 100,0,200,300。",
    ],
    [
        "the check stopped before it finished",
        "проверка остановилась, не закончив",
        "检查在完成前停止了",
    ],
    [
        "Give `r`, e.g. {\"kind\":\"circle\",\"r\":40}.",
        "Укажите `r`, например {\"kind\":\"circle\",\"r\":40}.",
        "请给出 `r`，例如 {\"kind\":\"circle\",\"r\":40}。",
    ],
    [
        "Give `rx` and `ry`, e.g. {\"kind\":\"ellipse\",\"rx\":60,\"ry\":40}.",
        "Укажите `rx` и `ry`, например {\"kind\":\"ellipse\",\"rx\":60,\"ry\":40}.",
        "请给出 `rx` 和 `ry`，例如 {\"kind\":\"ellipse\",\"rx\":60,\"ry\":40}。",
    ],
    [
        "Give `r` for the centreline and `width` for the band, e.g. {\"kind\":\"arc\",\"r\":100,\"width\":30,\"start_deg\":0,\"end_deg\":180}.",
        "Укажите `r` для средней линии и `width` для полосы, например {\"kind\":\"arc\",\"r\":100,\"width\":30,\"start_deg\":0,\"end_deg\":180}.",
        "请给出中线的 `r` 和带宽 `width`，例如 {\"kind\":\"arc\",\"r\":100,\"width\":30,\"start_deg\":0,\"end_deg\":180}。",
    ],
    [
        "Use end_deg = start_deg + 360 for a full ring.",
        "Для полного кольца используйте end_deg = start_deg + 360.",
        "完整的环请使用 end_deg = start_deg + 360。",
    ],
    [
        "Give `r`, e.g. {\"kind\":\"drop\",\"r\":45}.",
        "Укажите `r`, например {\"kind\":\"drop\",\"r\":45}.",
        "请给出 `r`，例如 {\"kind\":\"drop\",\"r\":45}。",
    ],
    [
        "Use an apex ratio such as 2.2: the tip 2.2 radii from the centre.",
        "Используйте apex, например 2.2: вершина в 2,2 радиуса от центра.",
        "使用 apex 比例，例如 2.2：尖端距圆心 2.2 个半径。",
    ],
    [
        "Give `r`, e.g. {\"kind\":\"flame\",\"r\":40}.",
        "Укажите `r`, например {\"kind\":\"flame\",\"r\":40}.",
        "请给出 `r`，例如 {\"kind\":\"flame\",\"r\":40}。",
    ],
    [
        "Use a height ratio such as 3: the tip 3 radii above the centre.",
        "Используйте height, например 3: кончик в 3 радиусах над центром.",
        "使用 height 比例，例如 3：尖端高于圆心 3 个半径。",
    ],
    [
        "Use a tongue such as 0.42, or leave it out for a solid flame.",
        "Укажите tongue, например 0.42, или не указывайте для сплошного пламени.",
        "使用 tongue，例如 0.42；省略则为实心火焰。",
    ],
    [
        "Check the shape's numbers.",
        "Проверьте числа фигуры.",
        "请检查形状的数值。",
    ],
    [
        "Run `glyph unbake` first, so its strokes and shapes draw it.",
        "Сначала выполните `glyph unbake`, чтобы глиф рисовали его штрихи и фигуры.",
        "请先运行 `glyph unbake`，让笔画和形状来绘制它。",
    ],
    [
        "A shape is an object with a `kind` (circle, ellipse, arc, drop, flame) and its numbers, e.g. {\"kind\":\"drop\",\"r\":45}; `loveletter schema` has every field.",
        "Фигура — объект с `kind` (circle, ellipse, arc, drop, flame) и её числами, например {\"kind\":\"drop\",\"r\":45}; все поля — в `loveletter schema`.",
        "形状是带有 `kind`（circle、ellipse、arc、drop、flame）及其数值的对象，例如 {\"kind\":\"drop\",\"r\":45}；`loveletter schema` 列出所有字段。",
    ],
    [
        "Give x,y in font units, e.g. --at 240,700.",
        "Укажите x,y в единицах шрифта, например --at 240,700.",
        "请以字体单位给出 x,y，例如 --at 240,700。",
    ],
    [
        "Define it first: loveletter font mark set {} --shape '{\"kind\":\"drop\",\"r\":45}'; `font mark list` shows the marks there are.",
        "Сначала задайте её: loveletter font mark set {} --shape '{\"kind\":\"drop\",\"r\":45}'; `font mark list` покажет имеющиеся метки.",
        "请先定义它：loveletter font mark set {} --shape '{\"kind\":\"drop\",\"r\":45}'；`font mark list` 列出现有的标记。",
    ],
    [
        "Take it out first: loveletter glyph remove-mark {} {}",
        "Сначала уберите её: loveletter glyph remove-mark {} {}",
        "请先移除它：loveletter glyph remove-mark {} {}",
    ],
    [
        "Run `loveletter glyph show {}` to see its components.",
        "Выполните `loveletter glyph show {}`, чтобы увидеть его компоненты.",
        "运行 `loveletter glyph show {}` 查看其组件。",
    ],
    [
        "E.g. --scale 0.8 --rotate 15.",
        "Например, --scale 0.8 --rotate 15.",
        "例如 --scale 0.8 --rotate 15。",
    ],
    [
        "`{}` is not an axis and a number",
        "`{}` — это не ось и число",
        "`{}` 不是轴和数值",
    ],
    [
        "Write the style's place as axis=value pairs, e.g. Weight=700, Italic=1.",
        "Запишите место начертания парами ось=значение, например Weight=700, Italic=1.",
        "请用 轴=数值 的形式写出样式的位置，例如 Weight=700, Italic=1。",
    ],
    [
        "Fill in every number the shape uses.",
        "Заполните все числа фигуры.",
        "请填写形状用到的每个数值。",
    ],
    [
        "Use circle, ellipse, arc, drop or flame.",
        "Используйте circle, ellipse, arc, drop или flame.",
        "请使用 circle、ellipse、arc、drop 或 flame。",
    ],
    [
        "no word list covers this font's scripts ({})",
        "ни один список слов не покрывает письменности этого шрифта ({})",
        "没有词表覆盖此字体的文字（{}）",
    ],
    [
        "Pass --words-file <text> with words in the font's script, or run `kern auto` without --words.",
        "Передайте --words-file <текст> со словами на письменности шрифта или запустите `kern auto` без --words.",
        "请用 --words-file <文本> 提供该文字的词语，或不带 --words 运行 `kern auto`。",
    ],
    [
        "--words trims the whole table, so --pairs cannot narrow it",
        "--words прореживает всю таблицу, поэтому --pairs не может её сузить",
        "--words 会精简整个字偶距表，因此 --pairs 无法缩小范围",
    ],
    [
        "Drop --pairs, or drop --words to kern only the pairs in a text.",
        "Уберите --pairs или уберите --words, чтобы задать кернинг только парам из текста.",
        "去掉 --pairs，或去掉 --words 以只为文本中的字偶设置字偶距。",
    ],
    [
        "Pass --words-file with a text file in the font's script.",
        "Передайте --words-file с текстовым файлом на письменности шрифта.",
        "请用 --words-file 提供该文字的文本文件。",
    ],
    // Kerning that follows the shapes.
    [
        "--off only stops kerning following the shapes; it kerns nothing",
        "--off только отключает следование кернинга за формами и сам ничего не кернит",
        "--off 只会让字偶距不再跟随字形，本身不调整任何字偶距",
    ],
    [
        "Run `kern auto --off` on its own, or drop --off to kern.",
        "Запустите `kern auto --off` без других флагов или уберите --off, чтобы задать кернинг.",
        "请单独运行 `kern auto --off`，或去掉 --off 以设置字偶距。",
    ],
    [
        "this font's kerning was made by an earlier measure than this tool's: the table stays as it is",
        "кернинг этого шрифта сделан более ранней мерой, чем у этой версии программы: таблица остаётся как есть",
        "此字体的字偶距由早于本工具的度量生成：字偶距表保持原样",
    ],
    [
        "this font's kerning was made by measure {} and this tool's is {}: the table stays as it is",
        "кернинг этого шрифта сделан мерой {}, а у этой версии программы мера {}: таблица остаётся как есть",
        "此字体的字偶距由度量 {} 生成，而本工具的度量为 {}：字偶距表保持原样",
    ],
    [
        "Run `kern auto` to kern the font by this tool's measure; its kerning then follows its shapes again.",
        "Запустите `kern auto`, чтобы задать кернинг мерой этой версии программы; после этого кернинг снова следует за формами.",
        "请运行 `kern auto`，用本工具的度量重新设置字偶距；此后字偶距会再次跟随字形。",
    ],
    [
        "Look at each changed glyph before and after: run again with --sheet redraw.png.",
        "Посмотрите на каждый изменившийся глиф до и после: запустите команду ещё раз с --sheet redraw.png.",
        "查看每个改变的字形在重绘前后的样子：加上 --sheet redraw.png 再运行一次。",
    ],
    [
        "Look at the sheet. Run `font redraw` without --dry-run to keep the change.",
        "Посмотрите на лист. Запустите `font redraw` без --dry-run, чтобы сохранить изменение.",
        "请查看对照图。要保留这次更改，请不带 --dry-run 运行 `font redraw`。",
    ],
    [
        "Name a file in a folder that exists and that you can write to.",
        "Укажите файл в папке, которая существует и в которую можно записывать.",
        "请指定一个文件，其所在文件夹须已存在并且可以写入。",
    ],
    [
        "kerning tightness must be a number above 0",
        "плотность кернинга должна быть числом больше 0",
        "字偶距的紧密度必须是大于 0 的数",
    ],
    [
        "Pass how many pen widths apart two flat stems stand, each side: 0.6 is the default spacing.",
        "Укажите, на сколько толщин пера отстоят друг от друга два прямых штамба, с каждой стороны: 0.6 — обычная разрядка.",
        "请给出两条直笔画相隔多少个笔宽（每侧）：默认间距为 0.6。",
    ],
    // The kerning voice and importing a built font.
    [
        "voice {} must be between 0 and 4",
        "число голоса {} должно быть от 0 до 4",
        "风格数值 {} 必须在 0 到 4 之间",
    ],
    [
        "1 is the measure's own; 1.3 kerns a third tighter, 0.7 a third looser, 0 leaves that kind of pair alone.",
        "1 — как у самого измерения; 1.3 сдвигает пары на треть плотнее, 0.7 — на треть свободнее, 0 оставляет пары этого вида без кернинга.",
        "1 表示测量本身的取值；1.3 收紧三分之一，0.7 放松三分之一，0 表示这类字偶不调整。",
    ],
    [
        "say which number of the voice to set",
        "укажите, какое число голоса задать",
        "请指明要设置风格的哪个数值",
    ],
    [
        "Pass --capitals, --capital-lower, --lowercase, --lower-capital or --punctuation; 1 is the measure's own.",
        "Передайте --capitals, --capital-lower, --lowercase, --lower-capital или --punctuation; 1 — как у самого измерения.",
        "请传入 --capitals、--capital-lower、--lowercase、--lower-capital 或 --punctuation；1 表示测量本身的取值。",
    ],
    [
        "no pairs set by hand to fit a voice from",
        "нет пар, заданных вручную, по которым можно подобрать голос",
        "没有可用于拟合风格的手工字偶距",
    ],
    [
        "Set some with `kern set`, or pass --like <ttf> to fit from a reference font.",
        "Задайте несколько через `kern set` или передайте --like <ttf>, чтобы подобрать голос по шрифту-образцу.",
        "请用 `kern set` 设置几对，或传入 --like <ttf> 按参照字体拟合。",
    ],
    [
        "the reference font kerns none of the characters this font has",
        "в шрифте-образце нет кернинга ни для одного знака этого шрифта",
        "参照字体没有为本字体已有的任何字符设置字偶距",
    ],
    [
        "Choose a reference with kerning for the same letters, or set the voice by hand with `kern voice set`.",
        "Выберите образец с кернингом для тех же букв или задайте голос вручную через `kern voice set`.",
        "请选择为相同字母设置了字偶距的参照字体，或用 `kern voice set` 手动设置风格。",
    ],
    [
        "Name a built font file to fit the voice from: .ttf, .otf or .ttc.",
        "Укажите файл готового шрифта, по которому подобрать голос: .ttf, .otf или .ttc.",
        "请指定用于拟合风格的成品字体文件：.ttf、.otf 或 .ttc。",
    ],
    [
        "Name a built font file to kern like: .ttf, .otf or .ttc.",
        "Укажите файл готового шрифта, по образцу которого задать кернинг: .ttf, .otf или .ttc.",
        "请指定作为字偶距范本的成品字体文件：.ttf、.otf 或 .ttc。",
    ],
    [
        "not a font this reader can open: {}",
        "это не шрифт, который можно открыть: {}",
        "无法作为字体打开：{}",
    ],
    [
        "Pass a .ttf, .otf or .ttc file; for a .ttc, --face picks the face (0 first).",
        "Передайте файл .ttf, .otf или .ttc; для .ttc начертание выбирает --face (первое — 0).",
        "请传入 .ttf、.otf 或 .ttc 文件；对于 .ttc，用 --face 选择字体（从 0 开始）。",
    ],
    [
        "the font maps none of the characters asked for",
        "в шрифте нет ни одного из запрошенных знаков",
        "该字体不包含所要求的任何字符",
    ],
    [
        "Import without a character set, or name characters the font has.",
        "Импортируйте без набора знаков или назовите знаки, которые есть в шрифте.",
        "请不指定字符集导入，或指定字体中已有的字符。",
    ],
    [
        "Name a built font file to import: .ttf, .otf or .ttc.",
        "Укажите файл готового шрифта для импорта: .ttf, .otf или .ttc.",
        "请指定要导入的成品字体文件：.ttf、.otf 或 .ttc。",
    ],
    [
        "the imported font was written without a designspace",
        "импортированный шрифт записан без файла designspace",
        "导入的字体写入时没有 designspace 文件",
    ],
    // Why a pair is kerned as it is (`kern explain`): the steps of the
    // measure, then what the font contains beside it.
    [
        "`{}`·`{}` is not kerned: the two sides' extremes face each other, so there is no room to close up ({} units of slack, {} needed); the sidebearings set this distance",
        "у `{}`·`{}` нет кернинга: крайние точки двух сторон стоят друг против друга, сближать некуда (запас хода {} ед., нужно {}); это расстояние задают отступы",
        "`{}`·`{}` 不调整字偶距：两侧的最外点正相对，没有可收紧的空间（余量 {} 个单位，需要 {}）；这一距离由侧边距决定",
    ],
    [
        "`{}`·`{}` is not kerned: it has {} units of slack, under the {} two letters need before they close up; the sidebearings set this distance",
        "у `{}`·`{}` нет кернинга: запас хода {} ед., меньше {}, нужных двум буквам, чтобы сблизиться; это расстояние задают отступы",
        "`{}`·`{}` 不调整字偶距：有 {} 个单位的余量，少于两个字母收紧所需的 {}；这一距离由侧边距决定",
    ],
    [
        "`{}`·`{}` is not kerned: the mark has {} units of slack, under the {} it needs before it closes up; the sidebearings set this distance",
        "у `{}`·`{}` нет кернинга: у знака запас хода {} ед., меньше {}, нужных ему, чтобы сблизиться; это расстояние задают отступы",
        "`{}`·`{}` 不调整字偶距：标点有 {} 个单位的余量，少于其收紧所需的 {}；这一距离由侧边距决定",
    ],
    [
        "`{}`·`{}` is not kerned: the mark has nothing to tuck under or over; the sidebearings set this distance",
        "у `{}`·`{}` нет кернинга: знаку не под что и не над что зайти; это расстояние задают отступы",
        "`{}`·`{}` 不调整字偶距：标点没有可以探入的上方或下方空间；这一距离由侧边距决定",
    ],
    [
        "`{}`·`{}` is not kerned: it has {} units of slack but shows no more white than two of the font's stems",
        "у `{}`·`{}` нет кернинга: запас хода {} ед., но белого между ними не больше, чем между двумя штамбами шрифта",
        "`{}`·`{}` 不调整字偶距：有 {} 个单位的余量，但露出的空白不比字体的两条直笔画之间更多",
    ],
    [
        "`{}`·`{}` is not kerned: it shows the white two of the font's stems show",
        "у `{}`·`{}` нет кернинга: белого между ними столько же, сколько между двумя штамбами шрифта",
        "`{}`·`{}` 不调整字偶距：露出的空白与字体的两条直笔画之间相同",
    ],
    [
        "`{}`·`{}` is not kerned: the font's voice gives this kind of pair a share of 0, whatever its pull ({}); `kern voice set` changes the share",
        "у `{}`·`{}` нет кернинга: голос шрифта даёт парам этого вида долю 0, каким бы ни было притяжение ({}); долю меняет `kern voice set`",
        "`{}`·`{}` 不调整字偶距：字体的风格给这类字偶的份额为 0，无论其拉力多大（{}）；用 `kern voice set` 可更改份额",
    ],
    [
        "`{}`·`{}` is kerned {}: it wants {}, but ink would come nearer than {} units, so it gets what that leaves",
        "кернинг `{}`·`{}` равен {}: пара просит {}, но тогда краска сошлась бы ближе {} ед., поэтому она получает столько, сколько это оставляет",
        "`{}`·`{}` 的字偶距为 {}：它需要 {}，但那样墨迹会近于 {} 个单位，因此只取余下可用的量",
    ],
    [
        "`{}`·`{}` is not kerned: it wants {}, but ink would come nearer than {} units, and what that leaves is under {}, the smallest kern kept",
        "у `{}`·`{}` нет кернинга: пара просит {}, но тогда краска сошлась бы ближе {} ед., а то, что остаётся, меньше {} — наименьшего сохраняемого кернинга",
        "`{}`·`{}` 不调整字偶距：它需要 {}，但那样墨迹会近于 {} 个单位，而余下的量小于 {}（保留的最小字偶距）",
    ],
    [
        "`{}`·`{}` is kerned {}: unkerned, their ink comes within {} units, so they are pushed apart",
        "кернинг `{}`·`{}` равен {}: без кернинга их краска сходится ближе {} ед., поэтому они раздвинуты",
        "`{}`·`{}` 的字偶距为 {}：不调整时两者墨迹相距不足 {} 个单位，因此被推开",
    ],
    [
        "`{}`·`{}` is kerned {}: as tabular figures they stand {} units further apart than the figures' own spacing, and {} of that is closed; a column of figures holding the pair shifts by as much",
        "кернинг `{}`·`{}` равен {}: как табличные цифры они стоят на {} ед. дальше друг от друга, чем дают собственные отступы цифр, и доля {} этого закрыта; столбец цифр с этой парой сдвигается на столько же",
        "`{}`·`{}` 的字偶距为 {}：作为等宽数字，它们比数字自身间距多分开 {} 个单位，其中 {} 的份额被收紧；含有这对数字的数字纵列会移动同样的量",
    ],
    [
        "`{}`·`{}` is not kerned: tabular figures keep their common width so columns line up, and only two figures both padded beyond the figures' own spacing (two 1s) close up",
        "у `{}`·`{}` нет кернинга: табличные цифры сохраняют общую ширину, чтобы столбцы стояли ровно, и сближаются только две цифры, у обеих из которых есть запас сверх собственных отступов цифр (две единицы)",
        "`{}`·`{}` 不调整字偶距：等宽数字保持共同宽度以便纵列对齐，只有两个都带有超出数字自身间距的余白的数字（两个 1）才会收紧",
    ],
    [
        "`{}`·`{}` is not kerned: it wants {}, which is under {}, the smallest kern kept",
        "у `{}`·`{}` нет кернинга: пара просит {}, а это меньше {} — наименьшего сохраняемого кернинга",
        "`{}`·`{}` 不调整字偶距：它需要 {}，小于 {}（保留的最小字偶距）",
    ],
    [
        "`{}`·`{}` is kerned {}: it wants {}, under {}, the smallest kern kept, so it is kept shrunk rather than dropped and does not stand unkerned beside pairs that want a little more",
        "кернинг `{}`·`{}` равен {}: пара просит {}, это меньше {} — наименьшего сохраняемого кернинга, поэтому кернинг не отброшен, а уменьшен, и пара не остаётся без кернинга рядом с парами, которые просят чуть больше",
        "`{}`·`{}` 的字偶距为 {}：它需要 {}，小于 {}（保留的最小字偶距），因此按比例缩小保留而不舍弃，不会在需要稍多的字偶旁边毫无调整",
    ],
    [
        "`{}`·`{}` is kerned {}: it wants {}, but ink would come nearer than {} units, and what that leaves is under {}, the smallest kern kept, so it is kept shrunk rather than dropped",
        "кернинг `{}`·`{}` равен {}: пара просит {}, но тогда краска сошлась бы ближе {} ед., а то, что остаётся, меньше {} — наименьшего сохраняемого кернинга, поэтому кернинг не отброшен, а уменьшен",
        "`{}`·`{}` 的字偶距为 {}：它需要 {}，但那样墨迹会近于 {} 个单位，而余下的量小于 {}（保留的最小字偶距），因此按比例缩小保留而不舍弃",
    ],
    [
        "`{}`·`{}` is kerned {}: {} of the {} the white asks, the empty half of the mark's em",
        "кернинг `{}`·`{}` равен {}: доля {} от {}, которых просит белое, — пустая половина кегельной площадки знака",
        "`{}`·`{}` 的字偶距为 {}：取份额 {} 乘以空白所需的 {}，即标点字框中空着的一半",
    ],
    [
        "`{}`·`{}` is kerned {}: a pull of {} (slack {}, the white asks {}) by this kind of pair's share of {}",
        "кернинг `{}`·`{}` равен {}: притяжение {} (запас хода {}, белое просит {}), умноженное на долю {} для пар этого вида",
        "`{}`·`{}` 的字偶距为 {}：拉力 {}（余量 {}，空白需要 {}）乘以这类字偶的份额 {}",
    ],
    [
        "`{}`·`{}` is kerned {}: the mark has {} units to tuck in, by this kind of pair's share of {}",
        "кернинг `{}`·`{}` равен {}: знаку есть куда зайти на {} ед., умноженные на долю {} для пар этого вида",
        "`{}`·`{}` 的字偶距为 {}：标点可探入 {} 个单位，乘以这类字偶的份额 {}",
    ],
    [
        "`{}` has no outline, so there is nothing to measure",
        "у `{}` нет контура, измерять нечего",
        "`{}` 没有轮廓，无可测量",
    ],
    [
        "`{}`·`{}` is never kerned: one of them has no outline to measure",
        "у `{}`·`{}` не бывает кернинга: у одного из них нет контура для измерения",
        "`{}`·`{}` 从不调整字偶距：其中一个没有可测量的轮廓",
    ],
    [
        "`{}` is a numeral outside the ten figures of text (a superior, a fraction, a numeral of another script): it keeps its spacing and is never kerned",
        "`{}` — числовой знак вне десяти цифр текста (надстрочная цифра, дробь, цифра другой письменности): он сохраняет свои отступы, и кернинга у него не бывает",
        "`{}` 是正文十个数字之外的数字符号（上标、分数、其他文字的数字）：它保持自身间距，从不调整字偶距",
    ],
    [
        "`{}` is a figure of the tabular set: it keeps its width so the columns it sets line up, and is never kerned",
        "`{}` — цифра табличного набора: она сохраняет свою ширину, чтобы столбцы стояли ровно, и кернинга у неё не бывает",
        "`{}` 是等宽数字组中的数字：它保持宽度以便纵列对齐，从不调整字偶距",
    ],
    [
        "`{}`·`{}` is never kerned: a figure of the tabular set keeps its width beside a mark, so the columns it sets line up",
        "у `{}`·`{}` не бывает кернинга: цифра табличного набора сохраняет свою ширину рядом со знаком, чтобы столбцы стояли ровно",
        "`{}`·`{}` 从不调整字偶距：等宽数字组中的数字在标点旁保持宽度，以便纵列对齐",
    ],
    [
        "`{}`·`{}` is never kerned: a figure beside a letter is left to its spacing",
        "у `{}`·`{}` не бывает кернинга: цифра рядом с буквой остаётся на своих отступах",
        "`{}`·`{}` 从不调整字偶距：字母旁的数字保持自身间距",
    ],
    [
        "`{}` is a combining mark: it sits on its anchor and is never kerned",
        "`{}` — комбинируемый знак: он стоит на своём якоре, и кернинга у него не бывает",
        "`{}` 是组合符号：它位于自己的锚点上，从不调整字偶距",
    ],
    [
        "`{}` is a joined form: it carries a join a kern would break, and is never kerned",
        "`{}` — соединяемая форма: у неё есть соединение, которое кернинг разорвал бы, и кернинга у неё не бывает",
        "`{}` 是连写形式：它带有连接，字偶距会将其断开，因此从不调整",
    ],
    [
        "`{}` is an emoji: emoji are never kerned",
        "`{}` — эмодзи: у эмодзи кернинга не бывает",
        "`{}` 是表情符号：表情符号从不调整字偶距",
    ],
    [
        "`{}` is neither a letter nor a mark of punctuation: symbols keep their spacing and are never kerned",
        "`{}` — не буква и не знак препинания: символы сохраняют свои отступы, и кернинга у них не бывает",
        "`{}` 既不是字母也不是标点：符号保持自身间距，从不调整字偶距",
    ],
    [
        "`{}` is a letter of a script whose headline joins its letters: it is left to its spacing",
        "`{}` — буква письменности, где буквы соединяет верхняя черта: она остаётся на своих отступах",
        "`{}` 属于以顶线连接字母的文字：它保持自身间距",
    ],
    [
        "`{}`·`{}` is never kerned: a headline joins the letters of this script, so they are left to their spacing",
        "у `{}`·`{}` не бывает кернинга: буквы этой письменности соединяет верхняя черта, поэтому они остаются на своих отступах",
        "`{}`·`{}` 从不调整字偶距：这种文字以顶线连接字母，因此保持各自间距",
    ],
    [
        "`{}`·`{}` is never kerned: two marks of punctuation are left to their spacing",
        "у `{}`·`{}` не бывает кернинга: два знака препинания остаются на своих отступах",
        "`{}`·`{}` 从不调整字偶距：两个标点保持各自间距",
    ],
    [
        "`{}`·`{}` is never kerned: an ideograph fills its em, and only its own punctuation moves beside it",
        "у `{}`·`{}` не бывает кернинга: иероглиф занимает всю кегельную площадку, и рядом с ним сдвигается только его собственная пунктуация",
        "`{}`·`{}` 从不调整字偶距：表意文字占满字框，只有它自己的标点会在旁边移动",
    ],
    [
        "`{}`·`{}` is never kerned: the gap between two scripts is the layout's, not kerning's",
        "у `{}`·`{}` не бывает кернинга: промежуток между двумя письменностями — дело вёрстки, а не кернинга",
        "`{}`·`{}` 从不调整字偶距：两种文字之间的间隔由排版决定，而非字偶距",
    ],
    [
        "`{}`·`{}` is never kerned: the mark does not tuck under or over a letter",
        "у `{}`·`{}` не бывает кернинга: этот знак не заходит под букву или над неё",
        "`{}`·`{}` 从不调整字偶距：这个标点不会探入字母的上方或下方",
    ],
    [
        "`{}`·`{}` is never kerned: one of them is a glyph the policy never kerns",
        "у `{}`·`{}` не бывает кернинга: один из них — глиф, которому кернинг не положен",
        "`{}`·`{}` 从不调整字偶距：其中一个是按规则从不调整的字形",
    ],
    [
        "the font holds {} set by hand, and the measure agrees",
        "в шрифте стоит {}, заданное вручную, и измерение с этим согласно",
        "字体中为手工设置的 {}，测量结果与之一致",
    ],
    [
        "the font holds {} set by hand where the measure gives {}",
        "в шрифте стоит {}, заданное вручную, а измерение даёт {}",
        "字体中为手工设置的 {}，而测量给出 {}",
    ],
    [
        "the font holds {} set by hand where the measure leaves the pair alone",
        "в шрифте стоит {}, заданное вручную, а измерение оставляет пару без кернинга",
        "字体中为手工设置的 {}，而测量不调整这个字偶",
    ],
    [
        "the font agrees: text shows {} through `{}`·`{}`",
        "шрифт согласен: в тексте стоит {} через `{}`·`{}`",
        "字体一致：文本中显示 {}，来自 `{}`·`{}`",
    ],
    [
        "the font agrees: the pair has no kern",
        "шрифт согласен: у пары нет кернинга",
        "字体一致：这个字偶没有字偶距",
    ],
    [
        "text shows {} where the measure gives {}",
        "в тексте стоит {}, а измерение даёт {}",
        "文本中显示 {}，而测量给出 {}",
    ],
    [
        "text shows {} where the measure leaves the pair alone",
        "в тексте стоит {}, а измерение оставляет пару без кернинга",
        "文本中显示 {}，而测量不调整这个字偶",
    ],
    [
        "the font holds {} set by hand where no word holds the pair, so the font's kerning leaves it out",
        "в шрифте стоит {}, заданное вручную, а ни одно слово эту пару не содержит, поэтому кернинг шрифта её пропускает",
        "字体中为手工设置的 {}，而没有词语包含这个字偶，因此字体的字偶距将其略去",
    ],
    [
        "the font agrees: no word holds the pair, so the font's kerning leaves it out",
        "шрифт согласен: ни одно слово эту пару не содержит, поэтому кернинг шрифта её пропускает",
        "字体一致：没有词语包含这个字偶，因此字体的字偶距将其略去",
    ],
    [
        "text shows {} where no word holds the pair, so the font's kerning leaves it out",
        "в тексте стоит {}, а ни одно слово эту пару не содержит, поэтому кернинг шрифта её пропускает",
        "文本中显示 {}，而没有词语包含这个字偶，因此字体的字偶距将其略去",
    ],
    [
        "Run `kern delete {} {}` to hand the pair back to the measure.",
        "Запустите `kern delete {} {}`, чтобы вернуть пару измерению.",
        "请运行 `kern delete {} {}`，把这个字偶交还给测量。",
    ],
    [
        "Run `kern delete {} {}`, then `{}`, to go back to the measure.",
        "Запустите `kern delete {} {}`, а затем `{}`, чтобы вернуться к измерению.",
        "请先运行 `kern delete {} {}`，再运行 `{}`，以回到测量值。",
    ],
    [
        "Run `{}` to kern the font again.",
        "Запустите `{}`, чтобы задать кернинг шрифта заново.",
        "请运行 `{}` 重新设置字体的字偶距。",
    ],
    [
        "Run `kern auto` to kern the font.",
        "Запустите `kern auto`, чтобы задать кернинг шрифта.",
        "请运行 `kern auto` 设置字体的字偶距。",
    ],
    [
        "the font has no kerning class `{}`",
        "в шрифте нет класса кернинга `{}`",
        "字体中没有字偶距类 `{}`",
    ],
    [
        "Run `kern list` to see the sides the font kerns on, or name a glyph.",
        "Запустите `kern list`, чтобы увидеть стороны, по которым шрифт задаёт кернинг, или назовите глиф.",
        "请运行 `kern list` 查看字体设置字偶距的各侧，或指定一个字形。",
    ],
    // Neighbours and plugs in the editor.
    [
        "the context `{}` has no `_` where the glyph goes",
        "в окружении `{}` нет `_` на месте глифа",
        "上下文 `{}` 中没有表示字形位置的 `_`",
    ],
    [
        "Write the letters around the glyph with `_` standing for it, as in `n_n`.",
        "Напишите буквы вокруг глифа, поставив `_` на его место, например `n_n`.",
        "请写出字形两侧的字母，用 `_` 代表字形本身，例如 `n_n`。",
    ],
    [
        "`{}` is not where `{}` is entered or leaves",
        "`{}` — не то место, где `{}` начинается или заканчивается",
        "`{}` 不是 `{}` 的入笔处或出笔处",
    ],
    [
        "Plug in one of the letter's ends: {}.",
        "Подключите один из концов буквы: {}.",
        "请连接字母的一个端点：{}。",
    ],
    [
        "Only a letter of a joined font that is written with open strokes plugs in; run `font join on` first.",
        "Подключается только буква связного шрифта, написанная открытыми штрихами; сначала запустите `font join on`.",
        "只有连写字体中由开放笔画写成的字母才能连接；请先运行 `font join on`。",
    ],
    [
        "the letter has no plug",
        "у буквы нет точки соединения",
        "这个字母没有连接点",
    ],
    // Alternates (`glyph alternate`, Glyph › Make Alternate…).
    [
        "only a stylistic set carries a name of its own, and `{}` is not one",
        "имя может быть только у стилистического набора, а `{}` не набор",
        "只有风格集才有自己的名称，而 `{}` 不是风格集",
    ],
    [
        "a stylistic set's name is a short line of text",
        "имя стилистического набора — короткая строка текста",
        "风格集的名称是一行简短的文字",
    ],
    [
        "Use one to 64 characters on one line, as in \"Swash capitals\".",
        "Используйте от 1 до 64 символов в одной строке, например «Росчерковые прописные».",
        "请使用一行 1 到 64 个字符，例如“花饰大写”。",
    ],
    [
        "glyph `{}` cannot be an alternate of itself",
        "глиф `{}` не может быть альтернативой самому себе",
        "字形 `{}` 不能是自身的替代字形",
    ],
    [
        "`{}` is an alternate itself, so it cannot have one",
        "`{}` сам альтернатива, поэтому своей альтернативы у него быть не может",
        "`{}` 本身就是替代字形，因此不能再有替代字形",
    ],
    [
        "Make the glyph an alternate of the glyph the text types, under another feature.",
        "Сделайте глиф альтернативой того глифа, который набирается в тексте, под другой функцией.",
        "请把此字形设为文本中实际输入的字形的替代字形，并使用另一个特性。",
    ],
    [
        "`{}` has an alternate of its own (`{}`), so it cannot be one",
        "у `{}` есть своя альтернатива (`{}`), поэтому он не может быть альтернативой",
        "`{}` 有自己的替代字形（`{}`），因此不能成为替代字形",
    ],
    [
        "`{}` already has an alternate under {}: `{}`",
        "у `{}` уже есть альтернатива в {}: `{}`",
        "`{}` 在 {} 下已有替代字形：`{}`",
    ],
    [
        "A feature switches one glyph in for each glyph: put this one in a stylistic set (ss01 to ss20) instead.",
        "Функция подставляет по одному глифу вместо каждого: поместите этот в стилистический набор (ss01–ss20).",
        "一个特性只为每个字形换入一个字形：请改把这个放进风格集（ss01 到 ss20）。",
    ],
    [
        "`{}` is not an alternate",
        "`{}` не альтернатива",
        "`{}` 不是替代字形",
    ],
    [
        "`{}` is not a feature an alternate can ship in",
        "`{}` — не функция, в которой может быть альтернатива",
        "`{}` 不是替代字形可以使用的特性",
    ],
    [
        "Use salt, ss01 to ss20, swsh, init, fina or case.",
        "Используйте salt, ss01–ss20, swsh, init, fina или case.",
        "请使用 salt、ss01 到 ss20、swsh、init、fina 或 case。",
    ],
    [
        "`locl` follows the language of the text rather than a switch",
        "`locl` следует языку текста, а не переключателю",
        "`locl` 跟随文本的语言，而不是开关",
    ],
    [
        "`{}` is a rule over {}, so no glyph is an alternate under it",
        "`{}` — правило над {}, поэтому ни один глиф не бывает под ним альтернативой",
        "`{}` 是作用于 {} 的规则，因此没有字形是它下面的替代字形",
    ],
    [
        "a language's own form needs the language",
        "языковой форме нужен язык",
        "语言自己的形式需要指定语言",
    ],
    [
        "only `locl` takes a language, and `{}` is not it",
        "язык принимает только `locl`, а `{}` — не он",
        "只有 `locl` 接受语言，而 `{}` 不是",
    ],
    [
        "`{}` is not a language whose forms `locl` carries here",
        "`{}` — не язык, формы которого здесь несёт `locl`",
        "`{}` 不是这里的 `locl` 所支持其形式的语言",
    ],
    [
        "Use a language tag, BCP 47 or OpenType: ja (JAN), zh-Hans (ZHS), zh-Hant (ZHT), zh-HK (ZHH), ko (KOR), bg (BGR), sr (SRB), mk (MKD), ru (RUS), uk (UKR), be (BEL), tr (TRK), az (AZE), crh (CRT), kk (KAZ), tt (TAT), ro (ROM), mo (MOL), ca (CAT), nl (NLD), pl (PLK).",
        "Используйте тег языка, BCP 47 или OpenType: ja (JAN), zh-Hans (ZHS), zh-Hant (ZHT), zh-HK (ZHH), ko (KOR), bg (BGR), sr (SRB), mk (MKD), ru (RUS), uk (UKR), be (BEL), tr (TRK), az (AZE), crh (CRT), kk (KAZ), tt (TAT), ro (ROM), mo (MOL), ca (CAT), nl (NLD), pl (PLK).",
        "请使用语言标签（BCP 47 或 OpenType）：ja (JAN)、zh-Hans (ZHS)、zh-Hant (ZHT)、zh-HK (ZHH)、ko (KOR)、bg (BGR)、sr (SRB)、mk (MKD)、ru (RUS)、uk (UKR)、be (BEL)、tr (TRK)、az (AZE)、crh (CRT)、kk (KAZ)、tt (TAT)、ro (ROM)、mo (MOL)、ca (CAT)、nl (NLD)、pl (PLK)。",
    ],
    [
        "Use salt, ss01 to ss20, swsh, init, fina, case, zero, numr, dnom, frac, sups, subs, ordn, tnum, pnum, smcp, c2sc or locl.",
        "Используйте salt, ss01–ss20, swsh, init, fina, case, zero, numr, dnom, frac, sups, subs, ordn, tnum, pnum, smcp, c2sc или locl.",
        "请使用 salt、ss01 到 ss20、swsh、init、fina、case、zero、numr、dnom、frac、sups、subs、ordn、tnum、pnum、smcp、c2sc 或 locl。",
    ],
    [
        "name the features to make",
        "назовите функции, которые нужно сделать",
        "请指明要制作的特性",
    ],
    [
        "`{}` is drawn by hand, not made from the font's own glyphs",
        "`{}` рисуется вручную, а не делается из глифов самого шрифта",
        "`{}` 需要手工绘制，不能用字体自己的字形制作",
    ],
    // Pen advice and rebuild (the Pen Advice and Rebuild sheets).
    [
        "the font has no lowercase letters drawn with its pen to read",
        "в шрифте нет строчных букв, нарисованных его пером, которые можно прочитать",
        "字体中没有用它的笔绘制、可供读取的小写字母",
    ],
    [
        "the font has no recorded changes to replay",
        "в шрифте нет записанных изменений, которые можно воспроизвести",
        "字体没有可重放的已记录更改",
    ],
    [
        "the font cannot be rebuilt onto itself",
        "шрифт нельзя пересобрать на самого себя",
        "字体不能在自身之上重建",
    ],
    [
        "no font at `{}`",
        "по пути `{}` шрифта нет",
        "`{}` 处没有字体",
    ],
    [
        "Name a .designspace, a .ufo or a folder holding one.",
        "Укажите .designspace, .ufo или папку с ними.",
        "请指定 .designspace、.ufo 或包含它们的文件夹。",
    ],
    [
        "To rebuild it on a fresh copy of its template, choose the template under Onto.",
        "Чтобы пересобрать его на свежей копии шаблона, выберите шаблон в поле «На основу».",
        "要在其模板的新副本上重建，请在“基于”中选择该模板。",
    ],
    // Vertical kerning (the Set Kern Pair sheet's Vertical mode).
    [
        "the font is not set vertically, so no column sets these pairs",
        "шрифт не настроен вертикально, поэтому столбец не кернит такие пары",
        "字体未设置为竖排，因此竖列不会调整这些字偶距",
    ],
    [
        "no glyph called {}, nor one for that character",
        "нет глифа с именем {} и ни одного для такого знака",
        "没有名为 {} 的字形，也没有该字符对应的字形",
    ],
    [
        "a vertical kern is a finite number of font units",
        "вертикальный кернинг — конечное число в единицах шрифта",
        "竖排字偶距必须是有限的字体单位数值",
    ],
    // The printed sample page (File › Print Sample Page…, Sample Page Phrases…).
    [
        "The font draws no Han, kana or Hangul, the scripts that are read in columns. The columns hold its other phrases, each letter standing upright under the one before.",
        "Шрифт не содержит ни ханьских иероглифов, ни каны, ни хангыля — письменностей, которые читают столбцами. В столбцах стоят другие его фразы, каждая буква прямо под предыдущей.",
        "该字体不含汉字、假名或韩文这些竖排阅读的文字。各列改排它的其他短语，每个字母直立排在前一个之下。",
    ],
    [
        "the font draws none of the sample phrases",
        "в шрифте нет ни одной фразы для образца",
        "该字体不包含任何样张短语",
    ],
    [
        "a sample phrase is one line of text",
        "фраза для образца — одна строка текста",
        "样张短语只能是一行文字",
    ],
    [
        "Give each phrase on a line of its own, without tabs or line breaks.",
        "Пишите каждую фразу на отдельной строке, без табуляций и переносов строк.",
        "每个短语单独占一行，不要包含制表符或换行。",
    ],
    [
        "a sample phrase holds at most {} characters",
        "в фразе для образца не больше {} знаков",
        "样张短语最多 {} 个字符",
    ],
    [
        "Split the text into shorter phrases.",
        "Разбейте текст на более короткие фразы.",
        "请把文字拆成较短的短语。",
    ],
    [
        "a font keeps at most {} sample phrases",
        "шрифт хранит не больше {} фраз для образца",
        "字体最多保存 {} 个样张短语",
    ],
    [
        "Keep the phrases that show the font best, and leave the rest out.",
        "Оставьте фразы, которые лучше всего показывают шрифт, а остальные уберите.",
        "保留最能展示字体的短语，其余删去。",
    ],
    // What `font release-web` reports while it runs, and what it refuses.
    ["building {}", "сборка: {}", "正在构建：{}"],
    [
        "cutting every style",
        "урезание всех начертаний",
        "正在裁剪所有样式",
    ],
    ["writing the files", "запись файлов", "正在写入文件"],
    [
        "the web release was stopped; nothing was written",
        "выпуск для веба остановлен; ничего не записано",
        "网页发布已停止；未写入任何内容",
    ],
    [
        "Run it again to write the folder.",
        "Запустите снова, чтобы записать папку.",
        "再次运行即可写入该文件夹。",
    ],
    [
        "the reading of the reference fonts was stopped",
        "чтение шрифтов-образцов остановлено",
        "参考字体的读取已停止",
    ],
    [
        "Open Reference Fonts again to read the rest; the fonts read so far are kept.",
        "Откройте «Шрифты-образцы» снова, чтобы прочитать остальные; уже прочитанные шрифты сохранены.",
        "再次打开“参考字体”即可读取其余字体；已读取的字体会保留。",
    ],
    [
        "{} cannot be cut down for the web: it is a colour font",
        "{} нельзя урезать для веба: это цветной шрифт",
        "{} 无法为网页裁剪：这是彩色字体",
    ],
    [
        "the font cannot be cut down for the web: {}",
        "шрифт нельзя урезать для веба: {}",
        "该字体无法为网页裁剪：{}",
    ],
    [
        "`font release` writes the whole font as WOFF2; serve that file instead.",
        "`font release` записывает весь шрифт в WOFF2; выложите этот файл.",
        "`font release` 会把完整字体写成 WOFF2；请改用该文件。",
    ],
    [
        "the web release was asked for no characters",
        "для выпуска для веба не выбрано ни одного знака",
        "网页发布没有指定任何字符",
    ],
    [
        "`{}` is not a language that the web release knows",
        "выпуск для веба не знает язык `{}`",
        "网页发布不认识语言 `{}`",
    ],
    [
        "{} is neither a file nor a folder",
        "{} — не файл и не папка",
        "{} 既不是文件也不是文件夹",
    ],
    [
        "Name the site's folder, or the pages to read, as they are on disk.",
        "Укажите папку сайта или страницы так, как они лежат на диске.",
        "请按磁盘上的路径指定网站的文件夹或要读取的网页。",
    ],
    // `glyph flourish` (Glyph › Add Flourish, Remove Flourish).
    [
        "the reach must be a factor between {} and {}",
        "охват должен быть множителем от {} до {}",
        "伸展量必须是 {} 到 {} 之间的倍数",
    ],
    [
        "Give a factor between 0.25 and 2: 1 is the usual size, 0.5 reaches half as far, 1.5 half as far again. A flourish twice the usual size already crowds the words.",
        "Укажите множитель от 0.25 до 2: 1 — обычный размер, 0.5 — вдвое короче, 1.5 — в полтора раза длиннее. Росчерк вдвое больше обычного уже теснит слова.",
        "请给出 0.25 到 2 之间的倍数：1 为通常大小，0.5 伸展一半，1.5 再多一半。两倍于通常大小的花饰已经会挤占单词。",
    ],
    [
        "no glyph was named to flourish",
        "не указан глиф для росчерка",
        "没有指定要添加花饰的字形",
    ],
    [
        "Name the glyphs (`glyph flourish B K`), or pass `--all-capitals` to give every capital a canopy.",
        "Назовите глифы (`glyph flourish B K`) или передайте `--all-capitals`, чтобы дать навес каждой прописной.",
        "请指定字形（`glyph flourish B K`），或传入 `--all-capitals` 为每个大写字母添加上方弧线。",
    ],
    [
        "`{}` is not drawn with strokes, so it has no stroke to flourish",
        "`{}` нарисован не штрихами, поэтому росчерк не к чему добавить",
        "`{}` 不是用笔画绘制的，因此没有可添加花饰的笔画",
    ],
    [
        "Draw the glyph with strokes first: `glyph set-skeleton`, or `glyph fit-skeleton` for a baked outline.",
        "Сначала нарисуйте глиф штрихами: `glyph set-skeleton`, а для запечённого контура — `glyph fit-skeleton`.",
        "请先用笔画绘制该字形：`glyph set-skeleton`；已烘焙的轮廓用 `glyph fit-skeleton`。",
    ],
    [
        "`{}` is built on `{}` and follows its drawing",
        "`{}` построен на `{}` и следует его рисунку",
        "`{}` 以 `{}` 为基础并跟随其绘图",
    ],
    [
        "`{}` is a joined form, which `font join on` draws from `{}`",
        "`{}` — соединённая форма, которую `font join on` рисует из `{}`",
        "`{}` 是连写形式，由 `font join on` 根据 `{}` 绘制",
    ],
    [
        "Give the flourish to that letter. Every glyph that is built on the letter then takes the flourish too.",
        "Дайте росчерк этой букве. Тогда его получит и каждый глиф, построенный на ней.",
        "请为那个字母添加花饰。以它为基础的每个字形也会随之带上花饰。",
    ],
    [
        "`{}` has no turn under the baseline that an under-sweep could widen",
        "у `{}` нет поворота под базовой линией, который можно расширить в петлю",
        "`{}` 在基线下方没有可以加宽成回环的转弯",
    ],
    [
        "An under-sweep fits a letter whose last stroke comes down a stem, turns left under the baseline and rises to its exit, as in g, j and y.",
        "Петля под строкой подходит букве, чей последний штрих спускается по основному штриху, поворачивает влево под базовой линией и поднимается к выходу, как в g, j и y.",
        "下方回环适合这样的字母：最后一笔沿主笔向下，在基线下方向左转，再上升到出口，如 g、j 和 y。",
    ],
    [
        "`{}` turns to the right under the baseline; swept to the left it would read as `{}`",
        "`{}` под базовой линией поворачивает вправо; с петлёй влево он читался бы как `{}`",
        "`{}` 在基线下方向右转；若改为向左回环，它会被读成 `{}`",
    ],
    [
        "Leave this letter plain: the direction of its turn is what tells the two letters apart.",
        "Оставьте эту букву без росчерка: эти две буквы различает именно направление поворота.",
        "请让这个字母保持原样：这两个字母正是靠转弯的方向来区分的。",
    ],
    [
        "`{}` has no crossbar with free ends that could be made longer",
        "у `{}` нет перекладины со свободными концами, которую можно удлинить",
        "`{}` 没有两端自由、可以加长的横杠",
    ],
    [
        "A longer bar fits a letter whose crossbar touches no other stroke at its ends, as in t.",
        "Длинная перекладина подходит букве, чья перекладина не касается концами других штрихов, как в t.",
        "加长横杠适合横杠两端不接触其他笔画的字母，如 t。",
    ],
    [
        "`{}` is not a capital, and it has neither a turn under the baseline nor a crossbar with free ends",
        "`{}` — не прописная буква, и у него нет ни поворота под базовой линией, ни перекладины со свободными концами",
        "`{}` 不是大写字母，也没有基线下方的转弯或两端自由的横杠",
    ],
    [
        "Name the kind yourself: `--kind canopy` fits any glyph that is drawn with strokes.",
        "Назовите вид сами: `--kind canopy` подходит любому глифу, нарисованному штрихами.",
        "请自行指定种类：`--kind canopy` 适用于任何用笔画绘制的字形。",
    ],
];

/// The next step that a font-crate error suggests, in the apps' words. The
/// font crates name CLI flags and commands, which is right for the CLI and
/// for agents. In a window, the same step is a field, a button or a menu
/// item. These are matched like [`MESSAGES`], before them, and in every
/// language including English. Column 0 is the CLI's English template,
/// followed by the apps' text in English, Russian and Simplified Chinese. The
/// apps' text may leave out a hole that the CLI's text fills, or refer to one
/// by number (`{0}`).
pub(crate) const APP_MESSAGES: &[[&str; 4]] = &[
    // Even the Colour in a font that draws every ideograph with one pen.
    [
        "the font draws every ideograph with one pen (`font weight-policy`), and levelling the colour would undo that choice",
        "the font draws every ideograph with one pen (Font › One Pen for Ideographs), and levelling the colour would undo that choice",
        "шрифт рисует все иероглифы одним пером (Шрифт › Одно перо для всех иероглифов), и выравнивание насыщенности отменило бы этот выбор",
        "此字体用同一支笔绘制所有汉字（字体 › 汉字统一用笔），匀化灰度会撤销这一选择",
    ],
    [
        "Run `font weight-policy even-colour` first if the set should have an even colour instead.",
        "Turn off Font › One Pen for Ideographs first if the set should have an even colour instead.",
        "Если набору нужна ровная насыщенность, сначала выключите «Шрифт › Одно перо для всех иероглифов».",
        "如果字符集应当灰度均匀，请先关闭“字体 › 汉字统一用笔”。",
    ],
    // Alternates (Glyph › Make Alternate…, the preview's Features popover).
    [
        "Name a set ss01 to ss20, or leave --name out.",
        "Choose Stylistic set 1–20 to name a set, or leave Set name empty.",
        "Чтобы дать имя набору, выберите стилистический набор 1–20, или оставьте «Имя набора» пустым.",
        "要命名集，请选择风格集 1–20，或将“集名称”留空。",
    ],
    [
        "Name the glyph it stands in for with --of.",
        "Choose the glyph it stands in for in Alternate of.",
        "Укажите в поле «Альтернатива для» глиф, который он заменяет.",
        "请在“替代对象”中选择它所替代的字形。",
    ],
    [
        "Remove that first: `glyph alternate {} --remove`.",
        "Select {0} and use Remove Alternate on it first.",
        "Сначала выберите {0} и нажмите «Убрать альтернативу».",
        "请先选中 {0}，对它使用“移除替代字形”。",
    ],
    [
        "`font features` lists the alternates the font has.",
        "The Features button over the preview lists the alternates the font has.",
        "Альтернативы шрифта перечислены под кнопкой «Функции» над просмотром.",
        "预览上方的“特性”按钮列出了字体中的替代字形。",
    ],
    [
        "Pass the language instead, as in --language BGR.",
        "Choose the language in the Features popover over the preview instead.",
        "Вместо этого выберите язык во всплывающем окне «Функции» над просмотром.",
        "请改在预览上方的“特性”弹出窗口中选择语言。",
    ],
    [
        "Name features the font's alternates ship in (`font features` lists them): salt, ss01 to ss20, swsh, init, fina, case, zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp or c2sc.",
        "Choose features from the Features popover over the preview.",
        "Выберите функции во всплывающем окне «Функции» над просмотром.",
        "请在预览上方的“特性”弹出窗口中选择特性。",
    ],
    [
        "`font features add {}` makes what it needs from the font's own glyphs.",
        "Add Standard Features makes what it needs from the font's own glyphs.",
        "«Добавить стандартные функции» сделает всё нужное из глифов самого шрифта.",
        "“添加标准特性”会用字体自己的字形制作所需的内容。",
    ],
    [
        "Pass it, as in `glyph alternate {} --of {} --feature locl --language BGR`.",
        "Choose the language for Language forms in Language.",
        "Для языковых форм выберите язык в списке «Язык».",
        "请在“语言”中为语言形式选择语言。",
    ],
    [
        "Leave --language out, or use --feature locl.",
        "Leave Language empty, or choose Language forms (locl).",
        "Оставьте «Язык» пустым или выберите «Языковые формы (locl)».",
        "请将“语言”留空，或选择“语言形式 (locl)”。",
    ],
    // Add Standard Features (Font › Add Standard Features…).
    [
        "For example `font features add smcp c2sc frac tnum zero`.",
        "Tick at least one feature, such as Small capitals.",
        "Отметьте хотя бы одну функцию, например капитель.",
        "请至少勾选一个特性，例如小型大写字母。",
    ],
    [
        "Draw the form and run `glyph alternate <glyph> --of <base> --feature {}`; `font features add` makes zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp, c2sc and locl.",
        "Draw the form, then make it an alternate with Make Alternate\u{2026} under {0}. Add Standard Features makes zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp, c2sc and locl.",
        "Нарисуйте форму, затем сделайте её альтернативой командой «Сделать альтернативой…» в функции {0}. «Добавить стандартные функции» делает zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp, c2sc и locl.",
        "请绘制该形式，然后用“设为替代字形…”把它设为 {0} 下的替代字形。“添加标准特性”可制作 zero、frac、numr、dnom、sups、subs、ordn、tnum、pnum、smcp、c2sc 和 locl。",
    ],
    [
        "Draw the figures and letters first (`glyph derive --all` accepts the template's).",
        "Draw the figures and letters first (Derive All Glyphs accepts the template's).",
        "Сначала нарисуйте цифры и буквы («Вывести все глифы» примет шаблонные).",
        "请先绘制数字和字母（“派生全部字形”会采用模板中的）。",
    ],
    [
        "the fraction slash: draw `slash` (/) or `fraction` (U+2044), then make frac again",
        "the fraction slash: draw slash (/) or fraction (U+2044), then add Fractions again",
        "дробная черта: нарисуйте slash (/) или fraction (U+2044), затем снова добавьте дроби",
        "分数斜线：先绘制 slash（/）或 fraction（U+2044），再重新添加分数",
    ],
    [
        "the Bulgarian forms of в г д ж з и й л п т ц ш щ ю: draw each, then `glyph alternate <name> --of <letter> --feature locl --language BGR`",
        "the Bulgarian forms of в г д ж з и й л п т ц ш щ ю: draw each, then make it an alternate of its letter with Make Alternate\u{2026} under Language forms, language BGR",
        "болгарские формы в г д ж з и й л п т ц ш щ ю: нарисуйте каждую, затем сделайте её альтернативой своей буквы командой «Сделать альтернативой…» в языковых формах, язык BGR",
        "в г д ж з и й л п т ц ш щ ю 的保加利亚形式：逐个绘制，然后用“设为替代字形…”把它设为对应字母在语言形式下的替代字形，语言 BGR",
    ],
    // Pen advice and rebuild (the Pen Advice and Rebuild sheets).
    [
        "Draw or accept some letters first (`glyph derive --all` accepts a template's), then ask again.",
        "Draw or accept some letters first (Derive All Glyphs accepts a template's), then ask again.",
        "Сначала нарисуйте или примите несколько букв («Вывести все глифы» принимает буквы шаблона), затем спросите снова.",
        "请先绘制或采用一些字母（“派生全部字形”会采用模板中的），然后再询问。",
    ],
    [
        "Its recipe is its history (`loveletter history`): make the changes first, then rebuild.",
        "Its recipe is its history: make the changes first, then rebuild.",
        "Его рецепт — его история: сначала внесите изменения, затем пересоберите.",
        "它的配方就是它的历史：先做出更改，再重建。",
    ],
    // Vertical kerning (the Set Kern Pair sheet's Vertical mode).
    [
        "Run `font vertical on` first: it derives the vertical forms the pairs are read with.",
        "Set the font vertically first (Font › Vertical Text): it derives the vertical forms the pairs are read with.",
        "Сначала настройте шрифт вертикально («Шрифт › Вертикальный текст»): он выведет вертикальные формы, по которым читаются пары.",
        "请先将字体设为竖排（“字体 › 竖排”）：它会派生读取字偶距所用的竖排字形。",
    ],
    [
        "Name a glyph (`glyph list`) or type one character the font has.",
        "Name a glyph, or type one character the font has.",
        "Укажите имя глифа или введите один знак, который есть в шрифте.",
        "请输入字形名称，或输入一个字体中已有的字符。",
    ],
    [
        "Give it phrases of its own with `print phrases --set <phrase>`, or add a script with `font add-template <name>`.",
        "Give it phrases of its own (File › Sample Page Phrases…), or add a script (Font › Add Glyphs from Template…).",
        "Задайте ему свои фразы («Файл › Фразы для образца…») или добавьте письменность («Шрифт › Добавить глифы из шаблона…»).",
        "请为它设置短语（“文件 › 样张短语…”），或添加一种文字（“字体 › 从模板添加字形…”）。",
    ],
    // `render rows` (the Compare Text window).
    [
        "Make a change first, or leave the `before` row out; `history` lists the changes.",
        "Make a change first, or remove the Changes ago row.",
        "Сначала внесите изменение или уберите строку «Изменений назад».",
        "请先做一次更改，或移除“之前的更改数”这一行。",
    ],
    [
        "Give a font file's path, a loveletter font (a .designspace, a .ufo, or a folder that holds one), or an installed font's family name as Font Book or fc-list shows it (`Hiragino Sans GB`).",
        "Choose a font file with Choose…, or type an installed font's family name as the system's font list shows it (Hiragino Sans GB).",
        "Выберите файл шрифта кнопкой «Выбрать…» или введите имя семейства установленного шрифта так, как его показывает список шрифтов системы (Hiragino Sans GB).",
        "请用“选择…”选取字体文件，或按系统字体列表中的写法输入已安装字体的家族名称（Hiragino Sans GB）。",
    ],
];
