//! Legibility: whether a reader can tell the letters apart. Test words that
//! are rich in easily confused letters (`m` and `rn`, `cl` and `d`, `ш` and
//! `щ`) are set in the font. The platform's own text recogniser reads them
//! back. The score is the fraction read as written. Where a word was
//! misread, the reply names the letters at fault with the glyph that draws
//! them, so a person or an agent knows which drawing to open.
//!
//! The recogniser itself is outside this crate (it is platform code, and a
//! separate process). This module chooses the words and compares what was
//! read with what was set.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::JoinForm;
use crate::look_alikes::source_of;
use crate::model::Font;

/// Latin test words: minims (`i m n u`) in runs where `m` and `rn`, `ri`
/// and `n`, `ii` and `u` blur together, `cl` against `d`, `vv` against `w`,
/// `a o u e c` against each other, and a pangram so every letter is tried.
pub const LATIN_WORDS: &[&str] = &[
    "minimum",
    "illumination",
    "rumination",
    "aluminium",
    "modern",
    "clearly",
    "willow",
    "barn",
    "hillside",
    "quaint",
    "cognac",
    "jumping",
    "vowel",
    "the quick brown fox jumps over the lazy dog",
];

/// Cyrillic test words: `и ш щ л м` in runs, `ь ъ ы`, `ц щ` with their
/// tails, and the pangram that contains every letter.
pub const CYRILLIC_WORDS: &[&str] = &[
    "интерфейс",
    "лишний",
    "шиншилла",
    "тишина",
    "иллюминация",
    "щипцы",
    "жизнь",
    "мышь",
    "Съешь же ещё этих мягких французских булок",
];

/// Greek test words: `ν ρ χ ω ι` that a reader may take for Latin `v p x
/// w i`, the tonos and the dialytika (`ά ώ ϊ ΐ`), final `ς`, capitals,
/// and the pangram that contains every letter.
pub const GREEK_WORDS: &[&str] = &[
    "καλημέρα",
    "ευχαριστώ",
    "θάλασσα",
    "νύχτα",
    "ψυχή",
    "προϊόν",
    "Ταΐζω",
    "ΑΘΗΝΑ",
    "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία",
];

/// Vietnamese test words: a tone mark stacked on a circumflex or a breve
/// (`ế ầ ẳ`), the horned `ơ ư` with their tones, `đ`, and a dot under a
/// letter (`ệ ợ`).
pub const VI_WORDS: &[&str] = &[
    "Tiếng Việt",
    "người",
    "những",
    "đường",
    "nghiêng",
    "cảm ơn",
    "phượng",
    "khuỷu tay",
    "Bầu trời xanh thẳm",
];

/// Han test words: everyday words and short sentences, and words that
/// contain the characters that a reader most often confuses (己 已, 土 士,
/// 未 末, 人 入 八, 天 夫, 千 干 于). A font is tested on the ones that it can set.
pub const HAN_WORDS: &[&str] = &[
    "中国",
    "时间",
    "明天",
    "人口",
    "大小",
    "上下",
    "山水",
    "工人",
    "好人",
    "日月",
    "自己",
    "已经",
    "土地",
    "士兵",
    "未来",
    "末日",
    "出入",
    "八十",
    "天下",
    "大夫",
    "千万",
    "干净",
    "关于",
    "今天天气很好",
    "我们的生活",
    "他是我的朋友",
    "这个问题很重要",
];

/// Japanese test words: kana alone and kana with kanji, with the pairs that a
/// reader confuses (シ ツ, ン ソ, ぬ め, わ ね れ, る ろ, は ほ)
/// in words, the small kana after their full forms, and the voicing marks.
pub const JA_WORDS: &[&str] = &[
    "ひらがな",
    "カタカナ",
    "こんにちは",
    "ありがとう",
    "さようなら",
    "おはようございます",
    "わたしは学生です",
    "今日はいい天気ですね",
    "日本のやま",
    "大きいねこ",
    "小さいいぬ",
    "シャツ",
    "シーツ",
    "ツイン",
    "コンソール",
    "ニュース",
    "ソフト",
    "ぬめり",
    "めがね",
    "われわれ",
    "わかれ",
    "ところ",
    "ふるい",
    "ほしとはな",
    "はは",
    "ほほ",
    "ちょっと",
    "きゅうり",
    "しゅっぱつ",
    "ペンギン",
    "パンとバター",
    "ぎんが",
];

/// Arabic test words: the letters told apart only by their dots (ب ت ث ن ي,
/// ج ح خ, د ذ, ر ز, س ش, ص ض, ط ظ, ع غ, ف ق), in every position in a word,
/// the lam-alef, heh against teh marbuta, and the pangram that contains
/// every letter. Unvoweled, as text is written.
pub const ARABIC_WORDS: &[&str] = &[
    "مرحبا",
    "العربية",
    "كتاب",
    "مدرسة",
    "بيت",
    "ثلاثة",
    "نجمة",
    "حديقة",
    "خبز",
    "ذهب",
    "زيت",
    "شمس",
    "صديق",
    "ضوء",
    "طالب",
    "ظلام",
    "غرفة",
    "قلم",
    "فيل",
    "صف خلق خود كمثل الشمس إذ بزغت يحظى الضجيع بها نجلاء معطار",
];

/// Korean test words. They include syllables whose vowels a reader confuses
/// (ㅏ ㅓ, ㅗ ㅜ, ㅐ ㅔ, ㅚ ㅙ ㅞ) and whose initials differ by a stroke (ㄱ ㅋ,
/// ㄷ ㅌ, ㅂ ㅍ, ㅈ ㅊ). They also include finals and their clusters (닭 값 앉 많
/// 훑), all six layouts, ㅎ over a level vowel (홍 활), and the pangram. These
/// are real words, which a reader's language model reads as words (the
/// confusable sets are read alone). Every syllable is one of KS X 1001's, so
/// a font composed with `font compose --hangul` can set them all.
pub const KO_WORDS: &[&str] = &[
    "한국어",
    "대한민국",
    "안녕하세요",
    "감사합니다",
    "사랑해요",
    "읽기 쉬운 글꼴",
    "고구마",
    "거기",
    "네 개",
    "왜요",
    "외국인",
    "웨이터",
    "의자",
    "타다",
    "파다",
    "차다",
    "밤밥",
    "홍차",
    "활짝",
    "닭과 값",
    "앉다",
    "많다",
    "훑다",
    "맑은 하늘",
    "다람쥐 헌 쳇바퀴에 타고파",
];

/// Hindi test words: the letters told apart by one stroke or a gap in the
/// headline (घ ध, म भ, ब व, प ष, ड ङ, र स), the half forms (नमस्ते,
/// पुस्तक), the conjuncts (क्षत्रिय, विद्या, मित्र), the reph (कर्म, धर्म),
/// the rakar (प्रेम), the i-matra drawn before its consonant (हिंदी, किताब),
/// the vowel signs above and below (पुस्तक, फूल, कृपा), and a sentence.
pub const HINDI_WORDS: &[&str] = &[
    "नमस्ते",
    "हिंदी",
    "भारत",
    "किताब",
    "पानी",
    "प्रेम",
    "कर्म",
    "धर्म",
    "क्षत्रिय",
    "विद्या",
    "मित्र",
    "घर",
    "धन",
    "भाषा",
    "बहुत",
    "पुस्तक",
    "फूल",
    "कृपा",
    "समय",
    "मेरा नाम राम है",
];

/// Characters that a reader confuses, per script: each string is one set.
/// They are read alone, like every other character. The reply shows each set
/// side by side, so a fix to one is seen against the others.
pub const CONFUSABLES: &[(&str, &[&str])] = &[
    (
        "han",
        &[
            "己已巳",
            "土士",
            "未末",
            "日曰",
            "人入八",
            "天夫",
            "千干于",
            "戊戌戍",
            "鸟乌",
        ],
    ),
    ("cyrillic", &["шщ", "ьъ", "ий", "еёэ", "лп"]),
    ("latin", &["il", "ce", "ao", "nu", "vy", "hb"]),
    (
        "kana",
        &[
            "シツ",
            "ンソ",
            "ぬめ",
            "わねれ",
            "るろ",
            "はほ",
            "クタ",
            "さき",
        ],
    ),
    (
        "hangul",
        &[
            "가거고구",
            "내네",
            "왜웨외",
            "다타",
            "바파",
            "자차",
            "을울",
            "밤밥",
        ],
    ),
    ("devanagari", &["घध", "मभ", "बव", "पष", "डङ", "रस"]),
];

/// One word to set and read back, with the language in which the recogniser
/// is told to read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestWord {
    pub text: String,
    /// A BCP 47 tag for the script of its letters: `zh-Hans` for Han,
    /// `ja-JP` for kana, `ru-RU` for Cyrillic, `en-US` for Latin (see
    /// [`language_of`]).
    pub language: String,
}

/// A script that the recogniser cannot read, and the language that it was
/// asked for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct NotReadable {
    pub script: String,
    pub language: String,
}

/// A word the font cannot set yet, and the characters it lacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Unset {
    pub word: String,
    pub missing: Vec<char>,
}

/// The words to test: the built-in lists and the person's own words, each
/// kept only where the font draws every letter of it. Words that the font
/// cannot set are returned separately, with what they lack, so the reply can
/// explain why they were not tested.
pub fn test_words(font: &Font, extra: &[String]) -> (Vec<TestWord>, Vec<Unset>) {
    let mut words = Vec::new();
    let mut unset = Vec::new();
    let builtin = LATIN_WORDS
        .iter()
        .chain(CYRILLIC_WORDS)
        .chain(HAN_WORDS)
        .chain(JA_WORDS)
        .chain(KO_WORDS)
        .chain(GREEK_WORDS)
        .chain(VI_WORDS)
        .chain(ARABIC_WORDS)
        .chain(HINDI_WORDS)
        .map(|w| (*w, true));
    let theirs = extra.iter().map(|w| (w.as_str(), false));
    let mut asked: Vec<(&str, bool)> = Vec::new();
    for (word, is_builtin) in builtin.chain(theirs) {
        let word = word.trim();
        if !word.is_empty() && !asked.iter().any(|(w, _)| *w == word) {
            asked.push((word, is_builtin));
        }
    }
    // Laid out together: the font is read once for every word.
    let texts: Vec<&str> = asked.iter().map(|(w, _)| *w).collect();
    let layouts = crate::layout::layout_texts(font, &texts);
    for ((word, is_builtin), layout) in asked.into_iter().zip(layouts) {
        if layout.missing.is_empty() {
            words.push(TestWord {
                text: word.to_owned(),
                language: language_in(font, word).to_owned(),
            });
        } else if !is_builtin || layout.missing.len() < distinct_letters(word) {
            // A built-in word in a script that the font does not draw at all
            // is not worth a line in the reply. A word that it nearly sets is.
            unset.push(Unset {
                word: word.to_owned(),
                missing: layout.missing,
            });
        }
    }
    (words, unset)
}

/// How many different characters a word contains, ignoring spaces.
fn distinct_letters(word: &str) -> usize {
    let mut seen: Vec<char> = word.chars().filter(|c| !c.is_whitespace()).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// The language in which a recogniser should read a word: that of the script
/// in which most of its letters are written. So Han is read as Chinese and
/// Cyrillic as Russian. A word with kana in it is Japanese whatever else it
/// contains, since Japanese is written in kana and kanji together. A word of
/// no known script is read as English.
pub fn language_of(word: &str) -> &'static str {
    if word.chars().any(is_kana) {
        return language_of_script("kana");
    }
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for script in word.chars().filter_map(crate::score::script_of_char) {
        match counts.iter_mut().find(|(s, _)| *s == script) {
            Some((_, n)) => *n += 1,
            None => counts.push((script, 1)),
        }
    }
    // The first of the most common, so a tie keeps the word's own order.
    let mut most: Option<(&'static str, usize)> = None;
    for (script, n) in counts {
        if most.is_none_or(|(_, m)| n > m) {
            most = Some((script, n));
        }
    }
    // Latin written with the letters that only Vietnamese uses (`ơ ư`, a tone on
    // a circumflex or under a vowel) is read as Vietnamese.
    if most.is_some_and(|(script, _)| script == "latin") && word.chars().any(is_vietnamese) {
        return "vi-VN";
    }
    most.map_or("en-US", |(script, _)| language_of_script(script))
}

/// Whether `c` is a letter that only Vietnamese uses: `ơ ư` and the vowels
/// that carry a tone mark with or under another mark (U+1EA0 to U+1EF9).
fn is_vietnamese(c: char) -> bool {
    matches!(c, 'Ơ' | 'ơ' | 'Ư' | 'ư' | '\u{1EA0}'..='\u{1EF9}')
}

/// [`language_of`] in `font`: a font that draws kana is Japanese, so its
/// ideographs are read as Japanese kanji, not as Chinese.
pub fn language_in(font: &Font, word: &str) -> &'static str {
    let language = language_of(word);
    if language == language_of_script("han") && writes_kana(font) {
        return language_of_script("kana");
    }
    language
}

/// Whether `c` is a kana (a letter of hiragana or katakana).
fn is_kana(c: char) -> bool {
    crate::score::script_of_char(c) == Some("kana")
}

/// Whether the font draws any kana: then it is a Japanese font, and its
/// ideographs are kanji.
pub fn writes_kana(font: &Font) -> bool {
    font.ordered_glyphs()
        .flat_map(|g| g.unicodes.iter())
        .any(|c| is_kana(*c) && c.is_alphabetic())
}

/// The recogniser's language for a script, in the template vocabulary
/// (`score::script_of_char`): a BCP 47 tag that Apple Vision knows, which
/// `loveletter-ocr` turns into Tesseract's own name on Linux. Hangul is read
/// as South Korean by default. North Korean (`ko-KP`) text uses the same
/// jamo and is read the same way, so it is read as Korean too. (The reader
/// is told `ko-KP`, and the OCR reads it with its Korean model.)
pub fn language_of_script(script: &str) -> &'static str {
    match script {
        "han" => "zh-Hans",
        "kana" => "ja-JP",
        "hangul" => "ko-KR",
        "cyrillic" => "ru-RU",
        "greek" => "el-GR",
        "arabic" => "ar-SA",
        "hebrew" => "he-IL",
        "thai" => "th-TH",
        "devanagari" => "hi-IN",
        "bengali" => "bn-IN",
        "gurmukhi" => "pa-IN",
        "gujarati" => "gu-IN",
        "tamil" => "ta-IN",
        "telugu" => "te-IN",
        "kannada" => "kn-IN",
        "malayalam" => "ml-IN",
        "armenian" => "hy-AM",
        "georgian" => "ka-GE",
        _ => "en-US",
    }
}

/// One stretch of a word that was read as something else: the letters set,
/// what the reader saw there, and the glyphs that drew those letters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fault {
    /// The letters as set.
    pub letters: String,
    /// What the reader saw in their place; empty when it saw nothing there.
    pub read_as: String,
    /// The glyph to fix for each letter, one per letter: the letter's own
    /// glyph, which every joined form of it follows.
    pub glyphs: Vec<String>,
    /// The glyph actually drawn for each letter, joined forms included.
    pub drawn: Vec<String>,
    /// In words: `m read as rn in minimum`.
    pub said: String,
}

/// A test word the reader did not read as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Misread {
    pub word: String,
    /// What the reader read; empty when it found no text at all.
    pub read: String,
    pub faults: Vec<Fault>,
}

/// A letter that was misread, with how often and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LetterAtFault {
    pub letter: char,
    /// The glyph to open and fix.
    pub glyph: String,
    /// The forms of it that were drawn where it was misread.
    pub drawn: Vec<String>,
    /// How many misreadings it took part in.
    pub times: usize,
    /// Each misreading, in words.
    pub examples: Vec<String>,
}

/// What one character was read as, and how often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadAs {
    /// What the reader saw; empty when it saw nothing there.
    pub text: String,
    pub times: usize,
}

/// A character read alone that the reader did not always read as itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CharacterMisread {
    pub character: char,
    /// The glyph to open and fix.
    pub glyph: String,
    /// How many of its readings were right, of how many.
    pub right: usize,
    pub of: usize,
    /// What it was read as instead, most often first.
    pub read_as: Vec<ReadAs>,
    /// In words: `巳 read as 已 2 of 3 times`.
    pub said: String,
}

/// The characters read alone: every letter that the font draws, in lines of
/// characters in no particular order, so the reader cannot guess one from
/// the word around it. Running text scores near the ceiling for every font,
/// because the reader's language model fills the gaps. This measure still
/// tells two fonts apart.
///
/// Read alone, some characters cannot be told from a look-alike of another
/// kind: б from 6, З from 3, l from 1. A person tells them apart by the
/// script around them. So a character misread alone is read once more
/// inside a word that makes no sense, between two letters of its script
/// that read right alone. The word gives the script
/// and no hint of the letter. A character read right there counts as read,
/// and the reply lists it in `read_in_context`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct CharacterReading {
    /// The fraction of readings that were right, 0 to 1, with the characters
    /// read in context counted as read.
    pub score: f64,
    /// The fraction of readings that were right alone, before any character
    /// was read in context.
    #[serde(default)]
    pub alone_score: f64,
    /// How many different characters were read.
    pub characters_tested: usize,
    /// How many readings there were: each character once per pixel phase.
    pub readings: usize,
    /// Characters drawn by the font that were not read, to keep the reading
    /// short (a font of thousands of ideographs is sampled).
    pub left_out: usize,
    /// The characters not always read as themselves, worst first.
    pub misread: Vec<CharacterMisread>,
    /// The characters misread alone that the reader read right inside a
    /// word of their script. Each one says how it was read alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_in_context: Vec<CharacterMisread>,
    /// The characters still misread that the reader also misreads in the
    /// system's own font for their script, set the same way. The reader
    /// cannot read them in any font, so they say nothing about this one,
    /// and the score leaves them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reader_cannot_tell: Vec<CharacterMisread>,
}

/// One character of a confusable set, as it was read alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfusableMember {
    pub character: char,
    pub right: usize,
    pub of: usize,
    /// What it was read as instead.
    pub read_as: Vec<ReadAs>,
}

/// A set of characters that readers confuse (己 已 巳), each as it was read
/// alone, side by side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfusableSet {
    pub characters: String,
    pub members: Vec<ConfusableMember>,
}

/// What `font legibility` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Legibility {
    /// The font read: its family and style, or the file it came from.
    #[serde(default)]
    pub font: String,
    /// The size at which the text was drawn, in pixels per em.
    #[serde(default)]
    pub size: u32,
    /// The languages the recogniser was told to read, one per script.
    #[serde(default)]
    pub languages: Vec<String>,
    /// The features the text was set with (`ss01`, `salt`…): their
    /// alternates are what was drawn and read. Empty for the default forms.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// The fraction of test words read exactly as written, 0 to 1.
    pub score: f64,
    /// The fraction of letters read as written, 0 to 1. It is finer than
    /// `score`: one wrong letter costs a long word one letter, not the whole
    /// word.
    pub letter_score: f64,
    pub words_tested: usize,
    pub words_read: usize,
    /// The words in which the reader found no text at all. This is not a
    /// letter taken for another, but a picture that the reader gave up on. A
    /// reader under load does that, and so does a drawing that no reader takes
    /// for text. These words are left out of the scores. Reading them again
    /// on a quiet machine shows which of the two it was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
    /// The words read wrongly, with what was read and where.
    pub misread: Vec<Misread>,
    /// The letters most often at fault, worst first.
    pub letters_at_fault: Vec<LetterAtFault>,
    /// Words the font could not set, so not tested.
    pub not_set: Vec<Unset>,
    /// The scripts left out because the recogniser has no model for their
    /// language. Apple Vision, for one, has none for Greek: it reads Greek
    /// as Cyrillic or Latin and does not say so, so no reading of it could
    /// judge the drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_readable: Vec<NotReadable>,
    /// The characters read alone, with no word around them.
    #[serde(default)]
    pub characters: CharacterReading,
    /// The confusable sets of which the font draws two or more characters,
    /// each character as it was read alone.
    #[serde(default)]
    pub confusables: Vec<ConfusableSet>,
    /// The same words and characters, drawn the same way and read by the
    /// same reader, in the font given with `--against`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<Box<Legibility>>,
    /// What to do next, in words.
    pub next_step: String,
}

/// Judge what the reader read against what was set: one `(word, read)` per
/// test word, `read` empty when the reader found nothing. Case is ignored,
/// as are spaces, and a Latin letter read for its Cyrillic look-alike (`o`
/// for `о`) counts as read: no reader can tell those apart by shape.
pub fn judge(font: &Font, readings: &[(String, String)], not_set: Vec<Unset>) -> Legibility {
    judge_with(font, readings, not_set, &[])
}

/// [`judge`] for text set with `features` on: the reply names the alternate
/// that drew a misread letter, and says which features were on.
pub fn judge_with(
    font: &Font,
    readings: &[(String, String)],
    not_set: Vec<Unset>,
    features: &[crate::model::AlternateFeature],
) -> Legibility {
    let mut misread = Vec::new();
    let mut unread = Vec::new();
    let mut letters = 0usize;
    let mut wrong_letters = 0usize;
    for (word, read) in readings {
        let set: Vec<char> = word.chars().filter(|c| !c.is_whitespace()).collect();
        let seen: Vec<char> = read.chars().filter(|c| !c.is_whitespace()).collect();
        if seen.is_empty() {
            unread.push(word.clone());
            continue;
        }
        letters += set.len();
        let ops = align(&set, &seen);
        let edits = ops.iter().filter(|o| !matches!(o, Step::Same)).count();
        wrong_letters += edits.min(set.len());
        if edits == 0 {
            continue;
        }
        let drawn = drawn_glyphs(font, word, &set, features);
        let faults = faults(font, word, &set, &seen, &ops, &drawn);
        misread.push(Misread {
            word: word.clone(),
            read: read.clone(),
            faults,
        });
    }
    let words_tested = readings.len();
    let words_read = words_tested - misread.len() - unread.len();
    let letters_at_fault = letters_at_fault(&misread);
    let next_step = next_step(words_tested, &misread, &unread, &letters_at_fault);
    Legibility {
        font: format!("{} {}", font.info.family, font.info.style_name),
        size: 0,
        languages: Vec::new(),
        features: features.iter().map(|f| f.tag()).collect(),
        characters: CharacterReading::default(),
        confusables: Vec::new(),
        against: None,
        score: ratio(words_read, words_tested - unread.len()),
        letter_score: ratio(letters - wrong_letters, letters),
        words_tested,
        words_read,
        unread,
        misread,
        letters_at_fault,
        not_set,
        not_readable: Vec::new(),
        next_step,
    }
}

/// `good` of `all` as a fraction, to three places; 0 when there is nothing.
fn ratio(good: usize, all: usize) -> f64 {
    if all == 0 {
        0.0
    } else {
        (good as f64 / all as f64 * 1000.0).round() / 1000.0
    }
}

/// The most characters read alone: enough for every letter of an alphabet
/// and a font's worth of everyday ideographs, few enough that a reading
/// stays a matter of seconds.
pub const MOST_CHARACTERS: usize = 1200;

/// Radicals in their side forms (亻 氵 扌 …): coded as ideographs, but parts
/// of characters, never read on their own, so not read alone.
const RADICAL_FORMS: &str = "亻氵扌忄讠钅纟艹冫刂礻衤犭饣丬阝宀亠灬罒覀";

/// Whether a letter belongs to the alphabet of its script's reading language.
/// A reader told English reads `a` to `z` and no `ł`; a reader told Russian
/// reads the 33 Russian letters. Accented and national letters are tested in
/// words (`--words`), where their language can be named.
fn in_base_alphabet(script: &str, c: char) -> bool {
    match script {
        "latin" => c.is_ascii_alphabetic(),
        "cyrillic" => matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'),
        "greek" => matches!(c, 'α'..='ω' | 'Α'..='Ω'),
        // The letters of Arabic: the tatweel is a stretch of the line, and
        // the dotless and extended letters belong to other languages.
        "arabic" => matches!(c, '\u{621}'..='\u{63A}' | '\u{641}'..='\u{64A}'),
        // The syllables: a jamo alone is a part, not something that Korean
        // text contains.
        "hangul" => crate::hangul::is_syllable(c),
        // The full-size kana: a small kana alone reads as its full form,
        // and the iteration marks and the long vowel mark mean nothing on
        // their own.
        "kana" => {
            !matches!(
                c,
                'ぁ' | 'ぃ'
                    | 'ぅ'
                    | 'ぇ'
                    | 'ぉ'
                    | 'っ'
                    | 'ゃ'
                    | 'ゅ'
                    | 'ょ'
                    | 'ゎ'
                    | 'ゕ'
                    | 'ゖ'
                    | 'ァ'
                    | 'ィ'
                    | 'ゥ'
                    | 'ェ'
                    | 'ォ'
                    | 'ッ'
                    | 'ャ'
                    | 'ュ'
                    | 'ョ'
                    | 'ヮ'
                    | 'ヵ'
                    | 'ヶ'
                    | 'ゝ'
                    | 'ゞ'
                    | 'ヽ'
                    | 'ヾ'
                    | 'ー'
            ) && !('\u{31F0}'..='\u{31FF}').contains(&c)
                && !('\u{FF66}'..='\u{FF9F}').contains(&c)
        }
        _ => true,
    }
}

/// How many characters one line of characters read alone contains.
pub const CHARACTERS_PER_LINE: usize = 12;

/// The characters to read alone, as lines. They are every letter that the
/// font draws in the scripts of `words` (the ones that `drawn` keeps of those
/// asked). Each line is in one script and is read in its language, in an
/// order that no word has. At most `most` characters are read
/// ([`MOST_CHARACTERS`] for a reading of seconds; `usize::MAX` reads them
/// all). The confusable sets come first, so they are still read in a sampled
/// font. Returns the lines and how many characters were left out.
pub fn character_lines(
    font: &Font,
    words: &[TestWord],
    most: usize,
    drawn: impl FnOnce(&[char]) -> Vec<char>,
) -> (Vec<TestWord>, usize) {
    character_lines_in_rounds(font, words, most, 1, drawn)
}

/// [`character_lines`] laid out `rounds` times, each time in another order.
/// A reader takes a character partly by the characters beside it on its
/// line, so one reading can flip with its neighbours. Read in several
/// orders, a character keeps only what it shows itself, and
/// [`judge_characters_by_majority`] counts it misread when most of its
/// readings are wrong.
pub fn character_lines_in_rounds(
    font: &Font,
    words: &[TestWord],
    most: usize,
    rounds: usize,
    drawn: impl FnOnce(&[char]) -> Vec<char>,
) -> (Vec<TestWord>, usize) {
    let scripts: Vec<&'static str> = {
        let mut s: Vec<&'static str> = words
            .iter()
            .flat_map(|w| w.text.chars())
            .filter_map(crate::score::script_of_char)
            .collect();
        s.sort_unstable();
        s.dedup();
        s
    };
    let wanted = |c: char| {
        c.is_alphabetic()
            && !RADICAL_FORMS.contains(c)
            && crate::score::script_of_char(c)
                .is_some_and(|s| scripts.contains(&s) && in_base_alphabet(s, c))
    };
    let mut chars: Vec<char> = font
        .ordered_glyphs()
        .filter(|g| !g.is_mark())
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| wanted(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let chars = drawn(&chars);
    // Confusables first, then the rest; sampled evenly past the limit.
    let confusable: Vec<char> = CONFUSABLES
        .iter()
        .flat_map(|(_, sets)| sets.iter().flat_map(|s| s.chars()))
        .filter(|c| chars.contains(c))
        .collect();
    let rest: Vec<char> = chars
        .iter()
        .copied()
        .filter(|c| !confusable.contains(c))
        .collect();
    let room = most.saturating_sub(confusable.len());
    let kept: Vec<char> = if rest.len() <= room {
        rest.clone()
    } else {
        (0..room).map(|k| rest[k * rest.len() / room]).collect()
    };
    let left_out = rest.len() - kept.len();
    let mut base: Vec<char> = confusable;
    base.extend(kept);
    // A font with kana is Japanese: its ideographs are read as kanji.
    let japanese = writes_kana(font);
    let mut by_language: Vec<(&'static str, Vec<char>)> = Vec::new();
    for round in 0..rounds.max(1) {
        let mut all = base.clone();
        // An order that no word has, the same on every run: shuffled by a fixed
        // sequence, so two readings of one font differ only where the font changed.
        // Each round starts the sequence elsewhere.
        let mut state: u64 =
            0x9E37_79B9_7F4A_7C15 ^ (round as u64).wrapping_mul(0x2545_F491_4F6C_DD1D);
        for i in (1..all.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let j = (state % (i as u64 + 1)) as usize;
            all.swap(i, j);
        }
        for c in all {
            let language = match crate::score::script_of_char(c) {
                Some("han") if japanese => language_of_script("kana"),
                Some(script) => language_of_script(script),
                None => "en-US",
            };
            match by_language.iter_mut().find(|(l, _)| *l == language) {
                Some((_, cs)) => cs.push(c),
                None => by_language.push((language, vec![c])),
            }
        }
    }
    let lines = by_language
        .into_iter()
        .flat_map(|(language, cs)| {
            cs.chunks(CHARACTERS_PER_LINE)
                .map(|line| TestWord {
                    text: line.iter().collect(),
                    language: language.to_owned(),
                })
                .collect::<Vec<_>>()
        })
        .collect();
    (lines, left_out)
}

/// Judge the characters read alone: one `(line, read)` per reading of a
/// line of characters, as [`character_lines`] made them. Each character
/// counts once per reading, right or read as something else, and the
/// confusable sets are shown side by side.
pub fn judge_characters(
    font: &Font,
    readings: &[(String, String)],
    left_out: usize,
) -> (CharacterReading, Vec<ConfusableSet>) {
    judge_characters_as(font, readings, left_out, false)
}

/// [`judge_characters`] for lines read in several orders
/// ([`character_lines_in_rounds`]): a character is misread only when most
/// of its readings are wrong, so one that a neighbour once threw off counts
/// as read.
pub fn judge_characters_by_majority(
    font: &Font,
    readings: &[(String, String)],
    left_out: usize,
) -> (CharacterReading, Vec<ConfusableSet>) {
    judge_characters_as(font, readings, left_out, true)
}

fn judge_characters_as(
    font: &Font,
    readings: &[(String, String)],
    left_out: usize,
    majority: bool,
) -> (CharacterReading, Vec<ConfusableSet>) {
    // Per character: right, of, and what it was read as instead.
    let mut tally: BTreeMap<char, (usize, usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for (line, read) in readings {
        let set: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
        let seen: Vec<char> = read.chars().filter(|c| !c.is_whitespace()).collect();
        let steps = align(&set, &seen);
        let (mut i, mut j) = (0usize, 0usize);
        // The set character a stray read character belongs to: the one
        // before it, when that one was misread.
        let mut last_wrong: Option<(char, String)> = None;
        let close =
            |pending: &mut Option<(char, String)>,
             tally: &mut BTreeMap<char, (usize, usize, BTreeMap<String, usize>)>| {
                if let Some((c, as_)) = pending.take() {
                    *tally.entry(c).or_default().2.entry(as_).or_default() += 1;
                }
            };
        for step in steps {
            match step {
                Step::Same => {
                    close(&mut last_wrong, &mut tally);
                    let entry = tally.entry(set[i]).or_default();
                    entry.0 += 1;
                    entry.1 += 1;
                    i += 1;
                    j += 1;
                }
                Step::Swap => {
                    close(&mut last_wrong, &mut tally);
                    tally.entry(set[i]).or_default().1 += 1;
                    last_wrong = Some((set[i], seen[j].to_string()));
                    i += 1;
                    j += 1;
                }
                Step::Lost => {
                    close(&mut last_wrong, &mut tally);
                    tally.entry(set[i]).or_default().1 += 1;
                    last_wrong = Some((set[i], String::new()));
                    i += 1;
                }
                Step::Extra => {
                    if let Some((_, as_)) = last_wrong.as_mut() {
                        as_.push(seen[j]);
                    }
                    j += 1;
                }
            }
        }
        close(&mut last_wrong, &mut tally);
    }
    let read_as = |wrong: &BTreeMap<String, usize>| {
        let mut v: Vec<ReadAs> = wrong
            .iter()
            .map(|(text, times)| ReadAs {
                text: text.clone(),
                times: *times,
            })
            .collect();
        v.sort_by(|a, b| b.times.cmp(&a.times).then(a.text.cmp(&b.text)));
        v
    };
    let glyph_of = |c: char| {
        font.ordered_glyphs()
            .find(|g| g.unicodes.contains(&c))
            .map_or_else(|| c.to_string(), |g| g.name.clone())
    };
    let mut misread: Vec<CharacterMisread> = tally
        .iter()
        .filter(|(_, (right, of, _))| {
            if majority {
                right * 2 <= *of
            } else {
                right < of
            }
        })
        .map(|(c, (right, of, wrong))| {
            let read_as = read_as(wrong);
            let said = match read_as.first() {
                Some(r) if r.text.is_empty() => {
                    format!("{c} not read {} of {of} times", of - right)
                }
                Some(r) => format!("{c} read as {} {} of {of} times", r.text, r.times),
                None => format!("{c} misread {} of {of} times", of - right),
            };
            CharacterMisread {
                character: *c,
                glyph: glyph_of(*c),
                right: *right,
                of: *of,
                read_as,
                said,
            }
        })
        .collect();
    misread.sort_by(|a, b| {
        let share = |m: &CharacterMisread| m.right as f64 / m.of.max(1) as f64;
        share(a)
            .total_cmp(&share(b))
            .then(b.of.cmp(&a.of))
            .then(a.character.cmp(&b.character))
    });
    let right: usize = tally.values().map(|t| t.0).sum();
    let readings_n: usize = tally.values().map(|t| t.1).sum();
    let confusables = CONFUSABLES
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .filter_map(|set| {
            let members: Vec<ConfusableMember> = set
                .chars()
                .filter_map(|c| {
                    let (right, of, wrong) = tally.get(&c)?;
                    Some(ConfusableMember {
                        character: c,
                        right: *right,
                        of: *of,
                        read_as: read_as(wrong),
                    })
                })
                .collect();
            (members.len() >= 2).then(|| ConfusableSet {
                characters: (*set).to_owned(),
                members,
            })
        })
        .collect();
    (
        CharacterReading {
            score: ratio(right, readings_n),
            alone_score: ratio(right, readings_n),
            characters_tested: tally.len(),
            readings: readings_n,
            left_out,
            misread,
            read_in_context: Vec::new(),
            reader_cannot_tell: Vec::new(),
        },
        confusables,
    )
}

/// A character misread alone, set between two letters of its script that
/// the reader read right alone: `кбр` for б. The word makes no sense, so the
/// reader's language model cannot guess the letter from it. It only tells
/// the reader which script it is reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextWord {
    pub word: TestWord,
    pub character: char,
}

/// The words in which to read again the characters that `reading` found
/// misread alone. `lines` are the lines that were read alone. A character
/// gets a word only where two letters of its line's language, of its case,
/// read right alone and are not its look-alikes. An ideograph gets none:
/// Han is read alone in solid lines, as it is set, so a word would show
/// nothing new.
pub fn context_words(lines: &[TestWord], reading: &CharacterReading) -> Vec<ContextWord> {
    let misread: Vec<char> = reading.misread.iter().map(|m| m.character).collect();
    let alike = |a: char, b: char| {
        CONFUSABLES
            .iter()
            .flat_map(|(_, sets)| sets.iter())
            .any(|set| set.contains(a) && set.contains(b))
    };
    let case = |c: char| (c.is_uppercase(), c.is_lowercase());
    let mut words = Vec::new();
    for &c in &misread {
        if crate::score::script_of_char(c) == Some("han") {
            continue;
        }
        let Some(line) = lines.iter().find(|l| l.text.contains(c)) else {
            continue;
        };
        let mut pool: Vec<char> = lines
            .iter()
            .filter(|l| l.language == line.language)
            .flat_map(|l| l.text.chars())
            .filter(|&n| {
                n != c
                    && !misread.contains(&n)
                    && case(n) == case(c)
                    && crate::score::script_of_char(n) == crate::score::script_of_char(c)
                    && !alike(n, c)
            })
            .collect();
        pool.sort_unstable();
        pool.dedup();
        if pool.len() < 2 {
            continue;
        }
        // The same neighbours on every run, so two readings of one font
        // differ only where the font changed.
        let seed = c as usize;
        let first = seed % pool.len();
        let second = (first + 1 + seed / 7 % (pool.len() - 1)) % pool.len();
        words.push(ContextWord {
            word: TestWord {
                text: [pool[first], c, pool[second]].iter().collect(),
                language: line.language.clone(),
            },
            character: c,
        });
    }
    words
}

/// Count a character misread alone as read when the reader read it right
/// in more than half of its readings in context: one `(word, read)` per
/// reading of a word that [`context_words`] made. Such a character moves
/// from `misread` to `read_in_context`, and `score` counts all its readings
/// as right. `alone_score` keeps the score from before.
pub fn judge_in_context(reading: &mut CharacterReading, readings: &[(ContextWord, String)]) {
    let mut tally: BTreeMap<char, (usize, usize)> = BTreeMap::new();
    for (context, read) in readings {
        let set: Vec<char> = context.word.text.chars().collect();
        let seen: Vec<char> = read.chars().filter(|c| !c.is_whitespace()).collect();
        let entry = tally.entry(context.character).or_default();
        entry.1 += 1;
        let mut i = 0usize;
        for step in align(&set, &seen) {
            match step {
                Step::Same | Step::Swap | Step::Lost if i == 1 => {
                    entry.0 += usize::from(step == Step::Same);
                    break;
                }
                Step::Same | Step::Swap | Step::Lost => i += 1,
                Step::Extra => {}
            }
        }
    }
    let resolved = |c: char| tally.get(&c).is_some_and(|(right, of)| right * 2 > *of);
    let (in_context, still): (Vec<_>, Vec<_>) = std::mem::take(&mut reading.misread)
        .into_iter()
        .partition(|m| resolved(m.character));
    reading.misread = still;
    reading.read_in_context.extend(in_context);
    rescore(reading);
}

/// Move the misread characters of `blind` to `reader_cannot_tell`: the
/// reader misreads them in a reference font as well. The score leaves out
/// all their readings, right and wrong.
pub fn set_aside_blind_spots(reading: &mut CharacterReading, blind: &[char]) {
    let (cannot, still): (Vec<_>, Vec<_>) = std::mem::take(&mut reading.misread)
        .into_iter()
        .partition(|m| blind.contains(&m.character));
    reading.misread = still;
    reading.reader_cannot_tell.extend(cannot);
    rescore(reading);
}

/// The score from the characters still misread, over the readings of every
/// character except those that the reader cannot tell in any font.
fn rescore(reading: &mut CharacterReading) {
    let wrong: usize = reading.misread.iter().map(|m| m.of - m.right).sum();
    let set_aside: usize = reading.reader_cannot_tell.iter().map(|m| m.of).sum();
    let counted = reading.readings.saturating_sub(set_aside);
    reading.score = ratio(counted.saturating_sub(wrong), counted);
}

impl Legibility {
    /// Add the characters read alone, and set the next step with them in
    /// view: the worst word fault first, or else the worst character.
    pub fn with_characters(
        mut self,
        characters: CharacterReading,
        confusables: Vec<ConfusableSet>,
    ) -> Legibility {
        self.characters = characters;
        self.confusables = confusables;
        if self.letters_at_fault.is_empty()
            && let Some(worst) = self.characters.misread.first()
        {
            self.next_step = format!(
                "Redraw glyph `{}` first ({} when read alone), so it cannot be taken for \
                 another character; then run `font legibility` again.",
                worst.glyph, worst.said,
            );
        }
        // A sample read in a minute must not pass for the whole font.
        if self.characters.left_out > 0 {
            self.next_step = format!(
                "{} This read a sample of {} characters and left {} out; add \
                 --all-characters to read every one.",
                self.next_step, self.characters.characters_tested, self.characters.left_out,
            );
        }
        self
    }
}

/// Whether the reader's character counts as the one that was set. Case is
/// ignored, and so is the script of a look-alike: Greek `Α`, Cyrillic `А`
/// and Latin `A` are one drawing, so a reader cannot tell them apart.
fn same(set: char, seen: char) -> bool {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let latin = |c: char| fold(source_of(c).or_else(|| source_of(fold(c))).unwrap_or(c));
    latin(set) == latin(seen)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Same,
    /// A set letter read as another.
    Swap,
    /// A set letter not read at all.
    Lost,
    /// A letter read that was not set.
    Extra,
}

/// The fewest edits that turn what was set into what was read, in order.
fn align(set: &[char], seen: &[char]) -> Vec<Step> {
    let (n, m) = (set.len(), seen.len());
    let mut cost = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in cost.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in cost[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let swap = cost[i - 1][j - 1] + usize::from(!same(set[i - 1], seen[j - 1]));
            cost[i][j] = swap.min(cost[i - 1][j] + 1).min(cost[i][j - 1] + 1);
        }
    }
    let mut steps = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        // For a letter read twice (`barn` as `barnn`), the later one is the
        // extra, so it is attached to the letter that it doubles.
        if j > 0 && cost[i][j] == cost[i][j - 1] + 1 {
            steps.push(Step::Extra);
            j -= 1;
            continue;
        }
        if i > 0 && j > 0 {
            let alike = same(set[i - 1], seen[j - 1]);
            if cost[i][j] == cost[i - 1][j - 1] + usize::from(!alike) {
                steps.push(if alike { Step::Same } else { Step::Swap });
                i -= 1;
                j -= 1;
                continue;
            }
        }
        if i > 0 && cost[i][j] == cost[i - 1][j] + 1 {
            steps.push(Step::Lost);
            i -= 1;
        } else {
            steps.push(Step::Extra);
            j -= 1;
        }
    }
    steps.reverse();
    steps
}

/// The glyph drawn for each set letter (spaces left out), joined forms and
/// ligatures included: a letter that a ligature swallowed shares its glyph.
fn drawn_glyphs(
    font: &Font,
    word: &str,
    set: &[char],
    features: &[crate::model::AlternateFeature],
) -> Vec<String> {
    let layout = crate::layout::layout_text_with(font, word, features);
    let mut drawn: Vec<Option<String>> = vec![None; set.len()];
    let mut at = 0usize;
    for placed in &layout.glyphs {
        let Some(name) = &placed.glyph else {
            continue;
        };
        if font.glyphs.get(name).is_some_and(|g| g.is_mark()) {
            continue;
        }
        if let Some(k) = set[at..].iter().position(|c| *c == placed.ch) {
            drawn[at + k] = Some(name.clone());
            at += k + 1;
        } else if let Some(k) = (0..at).find(|&k| drawn[k].is_none() && set[k] == placed.ch) {
            // A letter drawn before one that is typed ahead of it (the
            // i-matra of हि comes before its consonant). The glyph still
            // belongs to its own letter.
            drawn[k] = Some(name.clone());
        }
    }
    let mut last = String::new();
    drawn
        .into_iter()
        .zip(set)
        .map(|(d, c)| {
            let name = d.unwrap_or_else(|| {
                if last.is_empty() {
                    c.to_string()
                } else {
                    last.clone()
                }
            });
            last.clone_from(&name);
            name
        })
        .collect()
}

/// The glyph that a person fixes for a drawn one: the letter that a joined
/// form follows.
fn glyph_to_fix(font: &Font, drawn: &str) -> String {
    match JoinForm::of_name(drawn) {
        Some((letter, _)) if font.glyphs.contains_key(letter) => letter.to_owned(),
        _ => drawn.to_owned(),
    }
}

/// The stretches of a word read wrongly. Neighbouring edits are merged (`m`
/// read as `rn` is one fault, not a swap and an extra letter). A letter read
/// where none was set is attached to the letter before it.
fn faults(
    font: &Font,
    word: &str,
    set: &[char],
    seen: &[char],
    steps: &[Step],
    drawn: &[String],
) -> Vec<Fault> {
    // (first set letter, past the last; first read letter, past the last)
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let mut open: Option<(usize, usize)> = None;
    for step in steps {
        if *step == Step::Same {
            if let Some((i0, j0)) = open.take() {
                spans.push((i0, i, j0, j));
            }
        } else if open.is_none() {
            open = Some((i, j));
        }
        match step {
            Step::Same | Step::Swap => {
                i += 1;
                j += 1;
            }
            Step::Lost => i += 1,
            Step::Extra => j += 1,
        }
    }
    if let Some((i0, j0)) = open {
        spans.push((i0, i, j0, j));
    }
    spans
        .into_iter()
        .map(|(mut i0, i1, mut j0, j1)| {
            if i0 == i1 {
                // Only extra letters: they came out of a set letter's
                // drawing. That is the letter before them, or the first
                // letter when there is none before.
                if i0 > 0 {
                    i0 -= 1;
                    j0 = j0.saturating_sub(1);
                }
            }
            let i1 = i1.max(i0 + 1).min(set.len());
            let j1 = if i1 > i0 && j0 < j1 { j1 } else { j1.max(j0) };
            let letters: String = set[i0..i1].iter().collect();
            let read_as: String = seen[j0.min(seen.len())..j1.min(seen.len())]
                .iter()
                .collect();
            let drawn_here: Vec<String> = drawn[i0..i1].to_vec();
            let glyphs = drawn_here.iter().map(|d| glyph_to_fix(font, d)).collect();
            // A phrase is reported by the word that contains the fault, not
            // as a whole.
            let in_word = token_at(word, i0);
            let said = if read_as.is_empty() {
                format!("{letters} not read in {in_word}")
            } else {
                format!("{letters} read as {read_as} in {in_word}")
            };
            Fault {
                letters,
                read_as,
                glyphs,
                drawn: drawn_here,
                said,
            }
        })
        .collect()
}

/// The space-separated word of `text` that contains its `index`th letter,
/// not counting spaces.
fn token_at(text: &str, index: usize) -> &str {
    let mut before = 0usize;
    for token in text.split_whitespace() {
        before += token.chars().count();
        if index < before {
            return token;
        }
    }
    text
}

/// Every set letter that took part in a misreading, worst first. A letter
/// alone in a fault (`m` read as `rn`) gets the full blame. One of five
/// letters in a stretch read as nothing like it shares the blame. So a word
/// that fell apart does not put every letter in it at the top of the list.
fn letters_at_fault(misread: &[Misread]) -> Vec<LetterAtFault> {
    let mut by_letter: BTreeMap<char, LetterAtFault> = BTreeMap::new();
    let mut blame: BTreeMap<char, f64> = BTreeMap::new();
    for fault in misread.iter().flat_map(|m| &m.faults) {
        let share = 1.0 / fault.letters.chars().count().max(1) as f64;
        let mut counted: Vec<char> = Vec::new();
        for (k, letter) in fault.letters.chars().enumerate() {
            if counted.contains(&letter) {
                continue;
            }
            counted.push(letter);
            let glyph = fault
                .glyphs
                .get(k)
                .cloned()
                .unwrap_or_else(|| letter.to_string());
            let entry = by_letter.entry(letter).or_insert_with(|| LetterAtFault {
                letter,
                glyph,
                drawn: Vec::new(),
                times: 0,
                examples: Vec::new(),
            });
            entry.times += 1;
            *blame.entry(letter).or_default() += share;
            if let Some(d) = fault.drawn.get(k)
                && !entry.drawn.contains(d)
            {
                entry.drawn.push(d.clone());
            }
            if !entry.examples.contains(&fault.said) {
                entry.examples.push(fault.said.clone());
            }
        }
    }
    let mut out: Vec<LetterAtFault> = by_letter.into_values().collect();
    let blamed = |l: &LetterAtFault| blame.get(&l.letter).copied().unwrap_or(0.0);
    out.sort_by(|a, b| {
        blamed(b)
            .total_cmp(&blamed(a))
            .then(b.times.cmp(&a.times))
            .then(a.letter.cmp(&b.letter))
    });
    out
}

fn next_step(
    tested: usize,
    misread: &[Misread],
    unread: &[String],
    at_fault: &[LetterAtFault],
) -> String {
    if tested == 0 {
        return "No test word could be set in this font. Draw its letters, or give words it can \
                set with --words."
            .to_owned();
    }
    if unread.len() == tested {
        return format!(
            "The reader found no text in any word ({} first): a reader under load gives up, so \
             run `font legibility` again on a quiet machine; if it stays so, the letters may \
             not read as letters at all. Look at them with `render text`.",
            unread[0]
        );
    }
    let mut step = if misread.is_empty() {
        "Every test word the reader read comes back as written. Add words of your own with \
         --words to test more."
            .to_owned()
    } else {
        match at_fault.first() {
            Some(worst) => format!(
                "Redraw glyph `{}` first ({}), so it cannot be taken for another letter; then \
                 run `font legibility` again.",
                worst.glyph,
                worst.examples.first().map_or("", String::as_str),
            ),
            None => format!(
                "{} was read as something else entirely: look at it with `render text`.",
                misread.first().map_or("", |m| m.word.as_str()),
            ),
        }
    };
    if !unread.is_empty() {
        step.push_str(&format!(
            " The reader found no text in {} word{} ({}{}), left out of the score: a reader \
             under load gives up, so read again on a quiet machine before redrawing them.",
            unread.len(),
            if unread.len() == 1 { "" } else { "s" },
            unread[0],
            if unread.len() > 1 { " and more" } else { "" }
        ));
    }
    step
}

/// One test word set with a glyph, and how the reader read it there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WordWithGlyph {
    pub word: String,
    /// What the reader read; empty when it found no text at all.
    pub read: String,
    /// Whether the glyph's letters were read as themselves in it (the rest of
    /// the word may still be misread, by another letter's fault).
    pub right: bool,
}

/// One character that a glyph draws, read alone (no word around it), as `font
/// legibility` reads every letter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CharacterAlone {
    pub character: char,
    /// How many of its readings were right, of how many.
    pub right: usize,
    pub of: usize,
    /// What it was read as instead, most often first.
    pub read_as: Vec<ReadAs>,
}

/// What `glyph review` reports about a glyph's legibility. It gives how the
/// platform's text recogniser read the glyph, in the test words that contain
/// it and alone, as `font legibility` reads the whole font. Both use the
/// same pictures, so the readings of either one are remembered for the
/// other. Otherwise it gives the reason why the glyph was not read.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct GlyphLegibility {
    pub glyph: String,
    /// The verdict in words: `s reads as s in 3 of 3 test words, and alone
    /// 1 of 1 times`, `s read as 3 in hillside`, or why it was not read.
    pub said: String,
    /// Why nothing was read (no reader on this machine, the screen locked,
    /// no test word contains the glyph); absent when it was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// What to do about a skip, when something can be done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The size at which the text was drawn, in pixels per em; 0 when not read.
    #[serde(default)]
    pub size: u32,
    /// The test words that contain the glyph, each as it was read.
    #[serde(default)]
    pub words: Vec<WordWithGlyph>,
    /// Where the glyph's letters were read as something else.
    #[serde(default)]
    pub faults: Vec<Fault>,
    /// Each character it draws, read alone.
    #[serde(default)]
    pub alone: Vec<CharacterAlone>,
}

impl GlyphLegibility {
    /// Nothing read, and why.
    pub fn skipped(glyph: &str, why: impl Into<String>, hint: Option<String>) -> Self {
        let why = why.into();
        GlyphLegibility {
            glyph: glyph.to_owned(),
            said: format!("not read: {why}"),
            skipped: Some(why),
            hint,
            ..Default::default()
        }
    }

    /// The review's findings about it. A misreading in words is a remark that
    /// a reader of text would notice (medium). A misreading only when the
    /// glyph is read alone, where no word helps the reader guess, is polish
    /// (low). Nothing when it is read right or was not read.
    pub fn findings(&self) -> Vec<crate::review::Finding> {
        let name = &self.glyph;
        let fix = format!(
            "glyph set-skeleton {name} drawn apart from what it was read as, then glyph review {name} reads it again; font legibility reads the whole font"
        );
        let mut out = Vec::new();
        let wrong = self.words.iter().filter(|w| !w.right).count();
        if wrong > 0 {
            let mut said: Vec<&str> = self.faults.iter().map(|f| f.said.as_str()).collect();
            said.dedup();
            if said.is_empty() {
                said.push("the reader found no text in them");
            }
            out.push(crate::review::Finding {
                code: "misread_in_words".into(),
                severity: crate::review::Severity::Medium,
                message: format!(
                    "the text recogniser misreads `{name}` in {wrong} of {} test words: {}",
                    self.words.len(),
                    said.join(", ")
                ),
                fix: fix.clone(),
            });
        }
        let alone: Vec<String> = self
            .alone
            .iter()
            .filter(|a| a.right * 2 < a.of)
            .map(|a| match a.read_as.first() {
                Some(r) if r.text.is_empty() => {
                    format!(
                        "{} not read {} of {} times",
                        a.character,
                        a.of - a.right,
                        a.of
                    )
                }
                Some(r) => format!(
                    "{} read as {} {} of {} times",
                    a.character, r.text, r.times, a.of
                ),
                None => format!(
                    "{} misread {} of {} times",
                    a.character,
                    a.of - a.right,
                    a.of
                ),
            })
            .collect();
        if !alone.is_empty() {
            out.push(crate::review::Finding {
                code: "misread_alone".into(),
                severity: crate::review::Severity::Low,
                message: format!(
                    "read alone, with no word to guess from, `{name}` is taken for something else: {}",
                    alone.join(", ")
                ),
                fix,
            });
        }
        out
    }
}

/// The test words in which a glyph is set: those that contain a character it
/// draws, and those whose layout draws it (a joined form, an alternate that
/// a word picks).
pub fn words_with_glyph(font: &Font, glyph: &str, words: &[TestWord]) -> Vec<TestWord> {
    let chars: Vec<char> = font
        .glyphs
        .get(glyph)
        .map(|g| g.unicodes.clone())
        .unwrap_or_default();
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let layouts = crate::layout::layout_texts(font, &texts);
    words
        .iter()
        .zip(layouts)
        .filter(|(w, layout)| {
            w.text.chars().any(|c| chars.contains(&c))
                || layout
                    .glyphs
                    .iter()
                    .any(|g| g.glyph.as_deref() == Some(glyph))
        })
        .map(|(w, _)| w.clone())
        .collect()
}

/// Judge a glyph's readings. `words` holds one `(word, read)` per test word
/// that contains the glyph. `lines` holds one `(line, read)` per reading of a
/// line of characters read alone that contains a character it draws. Only
/// what the glyph drew is judged: a word misread at another letter still
/// counts as right here.
pub fn judge_glyph(
    font: &Font,
    glyph: &str,
    words: &[(String, String)],
    lines: &[(String, String)],
    size: u32,
) -> GlyphLegibility {
    let judged = judge(font, words, Vec::new());
    let at_glyph = |f: &Fault| f.glyphs.iter().chain(&f.drawn).any(|g| g == glyph);
    let mut faults: Vec<Fault> = Vec::new();
    let read: Vec<WordWithGlyph> = words
        .iter()
        .map(|(word, read)| {
            let misread = judged.misread.iter().find(|m| &m.word == word);
            let here: Vec<&Fault> = misread
                .map(|m| m.faults.iter().filter(|f| at_glyph(f)).collect())
                .unwrap_or_default();
            // An empty reading does not count as a reading of this glyph
            // either.
            let nothing = misread.is_some_and(|m| m.read.trim().is_empty());
            faults.extend(here.iter().map(|f| (*f).clone()));
            WordWithGlyph {
                word: word.clone(),
                read: read.clone(),
                right: here.is_empty() && !nothing,
            }
        })
        .collect();
    let chars: Vec<char> = font
        .glyphs
        .get(glyph)
        .map(|g| g.unicodes.clone())
        .unwrap_or_default();
    let (characters, _) = judge_characters(font, lines, 0);
    let alone: Vec<CharacterAlone> = chars
        .iter()
        .filter_map(|c| {
            let of = lines.iter().filter(|(line, _)| line.contains(*c)).count();
            if of == 0 {
                return None;
            }
            Some(
                match characters.misread.iter().find(|m| m.character == *c) {
                    Some(m) => CharacterAlone {
                        character: *c,
                        right: m.right,
                        of: m.of,
                        read_as: m.read_as.clone(),
                    },
                    None => CharacterAlone {
                        character: *c,
                        right: of,
                        of,
                        read_as: Vec::new(),
                    },
                },
            )
        })
        .collect();
    let right_words = read.iter().filter(|w| w.right).count();
    let letters: String = if chars.is_empty() {
        glyph.to_owned()
    } else {
        chars.iter().collect()
    };
    let mut parts: Vec<String> = Vec::new();
    if !read.is_empty() {
        let mut said: Vec<&str> = faults.iter().map(|f| f.said.as_str()).collect();
        said.dedup();
        parts.push(if right_words == read.len() {
            format!(
                "{letters} reads as {letters} in {right_words} of {} test words",
                read.len()
            )
        } else if said.is_empty() {
            format!(
                "{letters} reads as {letters} in {right_words} of {} test words; the reader found no text in the rest",
                read.len()
            )
        } else {
            format!(
                "{}: {letters} reads as {letters} in {right_words} of {} test words",
                said.join(", "),
                read.len()
            )
        });
    }
    for a in &alone {
        let c = a.character;
        parts.push(match a.read_as.first() {
            None => format!("alone, {c} reads as {c} {} of {} times", a.right, a.of),
            Some(r) if r.text.is_empty() => format!(
                "alone, {c} is not read {} of {} times",
                a.of - a.right,
                a.of
            ),
            Some(r) => format!(
                "alone, {c} read as {} {} of {} times",
                r.text, r.times, a.of
            ),
        });
    }
    GlyphLegibility {
        glyph: glyph.to_owned(),
        said: parts.join("; "),
        skipped: None,
        hint: None,
        size,
        words: read,
        faults,
        alone,
    }
}

// Why not the CLI or the UI: moves up to the CLI: the CLI tests' stand-in reader
// (`LOVELETTER_OCR`) can return each of these readings; only some of them run there yet.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn steps(a: &str, b: &str) -> Vec<Step> {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        align(&a, &b)
    }

    #[test]
    fn m_read_as_rn_is_one_fault_on_m() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        let l = judge(&font, &[("minimum".into(), "minirnum".into())], Vec::new());
        assert_eq!(l.score, 0.0);
        let f = &l.misread[0].faults;
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].letters, "m");
        assert_eq!(f[0].read_as, "rn");
        assert_eq!(f[0].said, "m read as rn in minimum");
        assert_eq!(l.letters_at_fault[0].letter, 'm');
        assert!(l.next_step.contains('m'), "{}", l.next_step);
    }

    #[test]
    fn a_sample_says_that_it_is_one() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        let l = judge(&font, &[("minimum".into(), "minimum".into())], Vec::new());
        let sample = CharacterReading {
            characters_tested: 1200,
            left_out: 19_980,
            ..Default::default()
        };
        let next = l.clone().with_characters(sample, Vec::new()).next_step;
        assert!(next.contains("left 19980 out"), "{next}");
        assert!(next.contains("--all-characters"), "{next}");
        let whole = CharacterReading {
            characters_tested: 1200,
            ..Default::default()
        };
        let next = l.with_characters(whole, Vec::new()).next_step;
        assert!(!next.contains("--all-characters"), "{next}");
    }

    #[test]
    fn case_spaces_and_look_alikes_are_not_faults() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        // Latin `o` and `e` for Cyrillic `о` and `е`.
        let l = judge(
            &font,
            &[
                ("the dog".into(), "THEDOG".into()),
                ("он".into(), "oн".into()),
                // Greek `Α` and `ο` read as their Cyrillic look-alikes.
                ("Αο".into(), "Ао".into()),
            ],
            Vec::new(),
        );
        assert_eq!(l.score, 1.0, "{l:?}");
        assert!(steps("abc", "abc").iter().all(|s| *s == Step::Same));
    }

    #[test]
    fn an_extra_letter_is_laid_on_the_one_before() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        let l = judge(&font, &[("barn".into(), "barnn".into())], Vec::new());
        let f = &l.misread[0].faults[0];
        assert_eq!((f.letters.as_str(), f.read_as.as_str()), ("n", "nn"));
    }

    #[test]
    fn a_phrase_names_the_word_and_a_lone_fault_outranks_a_ruin() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        let l = judge(
            &font,
            &[
                ("Съешь же".into(), "Сьешь же".into()),
                ("щипцы".into(), "19hunh".into()),
            ],
            Vec::new(),
        );
        assert_eq!(l.misread[0].faults[0].said, "ъ read as ь in Съешь");
        assert_eq!(l.letters_at_fault[0].letter, 'ъ', "{l:?}");
    }

    #[test]
    fn a_word_is_read_in_its_scripts_language() {
        assert_eq!(language_of("шиншилла"), "ru-RU");
        assert_eq!(language_of("minimum"), "en-US");
        assert_eq!(language_of("καλημέρα"), "el-GR");
        // Latin with letters that only Vietnamese uses is Vietnamese; with
        // accents that French also uses, it is still English.
        assert_eq!(language_of("Tiếng Việt"), "vi-VN");
        assert_eq!(language_of("café"), "en-US");
        assert_eq!(language_of("父亲"), "zh-Hans");
        // Mostly Han with a Latin letter in it is still Chinese.
        assert_eq!(language_of("A型血"), "zh-Hans");
        // Any kana makes a word Japanese, kanji and all.
        assert_eq!(language_of("ひらがな"), "ja-JP");
        assert_eq!(language_of("한국어"), "ko-KR");
        assert_eq!(language_of("今日はいい天気ですね"), "ja-JP");
    }

    // Unit level: the language in which a font's ideographs are read is
    // decided before any picture is drawn. The CLI's stand-in reader sees
    // only the language that it is given, not the reason.
    #[test]
    fn a_font_with_kana_reads_its_ideographs_as_japanese() {
        let mut font = Font::new("T", "R", crate::model::Metrics::default());
        for c in "中国".chars() {
            font.insert_glyph(crate::model::Glyph::new(c.to_string(), vec![c], 1000.0));
        }
        assert_eq!(language_in(&font, "中国"), "zh-Hans");
        font.insert_glyph(crate::model::Glyph::new("uni3042", vec!['あ'], 1000.0));
        assert_eq!(language_in(&font, "中国"), "ja-JP");
        let words = [TestWord {
            text: "中国".into(),
            language: "ja-JP".into(),
        }];
        let (lines, _) = character_lines(&font, &words, MOST_CHARACTERS, |cs| cs.to_vec());
        assert!(lines.iter().all(|l| l.language == "ja-JP"), "{lines:?}");
    }

    #[test]
    fn characters_read_alone_are_counted_one_by_one() {
        let font = Font::new("T", "R", crate::model::Metrics::default());
        let (c, sets) = judge_characters(
            &font,
            &[
                ("己已巳土士".into(), "己已已土士".into()),
                ("己已巳土士".into(), "己已土士".into()),
                ("m".into(), "rn".into()),
            ],
            0,
        );
        assert_eq!(c.readings, 11, "{c:?}");
        assert_eq!(c.characters_tested, 6);
        // 巳 was read as 已 once and not at all once: never right.
        let worst = &c.misread[0];
        assert_eq!(worst.character, '巳', "{c:?}");
        assert_eq!((worst.right, worst.of), (0, 2));
        assert!(worst.read_as.iter().any(|r| r.text == "已"), "{worst:?}");
        // A letter read as two keeps both: `m` read as `rn`.
        let m = c.misread.iter().find(|m| m.character == 'm').unwrap();
        assert_eq!(m.read_as[0].text, "rn", "{m:?}");
        assert_eq!(m.said, "m read as rn 1 of 1 times");
        assert_eq!(c.score, ratio(8, 11));
        let set = sets.iter().find(|s| s.characters == "己已巳").unwrap();
        assert_eq!(set.members.len(), 3);
        assert!(sets.iter().any(|s| s.characters == "土士"));
    }

    #[test]
    fn character_lines_hold_each_letter_once_in_its_language() {
        let mut font = Font::new("T", "R", crate::model::Metrics::default());
        for c in "abcdefghijklmnopqrstuvwxyz土士中国".chars() {
            font.insert_glyph(crate::model::Glyph::new(c.to_string(), vec![c], 500.0));
        }
        let words = [
            TestWord {
                text: "abc".into(),
                language: "en-US".into(),
            },
            TestWord {
                text: "中国".into(),
                language: "zh-Hans".into(),
            },
        ];
        let (lines, left_out) = character_lines(&font, &words, MOST_CHARACTERS, |cs| cs.to_vec());
        assert_eq!(left_out, 0);
        let mut seen: Vec<char> = lines.iter().flat_map(|l| l.text.chars()).collect();
        seen.sort_unstable();
        assert_eq!(seen.len(), 30, "{lines:?}");
        seen.dedup();
        assert_eq!(seen.len(), 30, "{lines:?}");
        for line in &lines {
            assert!(line.text.chars().count() <= CHARACTERS_PER_LINE);
            let han = line.text.chars().all(|c| !c.is_ascii());
            assert_eq!(line.language == "zh-Hans", han, "{line:?}");
        }
        // Not in a word's order: the alphabet does not come back in a row.
        assert!(!lines.iter().any(|l| l.text.contains("abc")), "{lines:?}");
    }
}
