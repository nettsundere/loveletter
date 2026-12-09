//! One function per subcommand. Each returns the `result` half of the envelope.

use std::io::Read;
use std::path::{Path, PathBuf};

use loveletter_compile::web_font::WebFormat;
use loveletter_font::{
    Anchor, Category, Classification, Color, ColorLayer, Component, Contour, Error, ErrorCode,
    FontInfo, FontStore, Glyph, GlyphStatus, InfoEdit, Language, LigatureKind, Metrics, Op, Pen,
    Reordering, Reply, Result, Session, Settings, Shaping, Stroke, StrokeRules, Style, SvgPath,
    VoxClass,
};
use loveletter_format::UfoStore;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::arguments::{GlyphName, plain};
use crate::{
    Cli, Command, FeaturesCommand, FontCommand, GlyphCommand, GroupCommand, JoinCommand,
    KernCommand, MetricsArgs, NoteCommand, PrintCommand, ReadingCommand, RecentCommand,
    ReferenceCommand, ReferenceMarkVerdict, RenderCommand, Setting, SettingsCommand,
    TemplateCommand, VariantsCommand, VerticalState, VoiceCommand, WeightPolicyChoice,
};

/// A row of the command table that `schema` prints, so that an agent can
/// discover the API from the binary alone.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct CommandInfo {
    pub name: &'static str,
    pub description: &'static str,
    pub mutating: bool,
}

/// One ligature from `font add-ligatures`: the glyph's name, the glyphs that it
/// replaces, the kind (`liga`, `calt` or `whole_word`), and the skeletons that
/// draw the fused shape (one stroke each).
#[derive(Debug, serde::Deserialize)]
struct LigatureSpec {
    name: String,
    of: Vec<String>,
    #[serde(default)]
    kind: Option<LigatureKind>,
    #[serde(default)]
    skeletons: Vec<String>,
    #[serde(default)]
    advance: Option<f64>,
}

macro_rules! commands {
    ($($name:literal, $desc:literal, $mutating:literal;)*) => {
        pub const COMMANDS: &[CommandInfo] = &[$(CommandInfo { name: $name, description: $desc, mutating: $mutating },)*];
    };
}

commands! {
    "version", "Report the tool's name, author, repository (the address where the project lives), description and versions — what About shows — with `kern_measure` (the kerning measure's version), `join_engine` (the join engine's: a font whose joined forms were drawn by another one has stale joins, see `font info`), `draw_engine` (the drawing engine's: a font last drawn by another one has stale outlines, which `font review` names with the rebuild that draws them again), `layout_engine` (the Han layout rule's: a composed character laid out by another one is stale, which `font review` counts with `glyph compose --stale`, the command that lays them out again), `templates` (each built-in template's digest as this build ships it) and `sources` (a stamp of the code that makes fonts: the font crate's sources with the locked dependencies as `font`, the file format's as `format`, and the commands' own as `cli`; any change to that code moves it, with no number raised by hand).", false;
    "schema", "Emit the JSON Schema of every operation, reply and error, plus this command table.", false;
    "font new <dir> --family --style --upm --template --monospace --proportions template|script", "Create a designspace and UFO seeded with a template's placeholders (one per script: latin-basic, cyrillic-basic, cjk-basic for Han, kana-basic for Japanese kana, arabic-basic, devanagari-basic, bengali-basic, gurmukhi-basic, gujarati-basic, tamil-basic, telugu-basic, kannada-basic, malayalam-basic, thai-basic, lao-basic, emoji-basic, latin-cursive, cyrillic-cursive; `template list`), or `none`, optionally monospace; --proportions script draws the letters to a script face's lines (x-height 0.35 of the em, capitals and ascenders 0.72 and 0.74, descenders 0.28) before they are joined.", true;
    "template list", "List the built-in skeleton sets.", false;
    "recent list", "Fonts opened lately, most recent first; shared with the apps.", false;
    "recent add <path>", "Put a font at the top of the recent list.", true;
    "recent clear", "Forget every recent font.", true;
    "settings show", "The person's settings and the language the apps speak, with where it came from.", false;
    "settings set language <en|ru|zh-Hans|system>", "Choose the language the apps speak; system follows the system. Open apps follow within a second.", true;
    "settings set reader <command|none>", "Save the command that reads one sheet of a blind read, for `font reading read` when --reader is left out; `none` forgets it. `settings show` gives it as `reader`.", true;
    "settings reset", "Forget every setting; the apps follow the system again.", true;
    "template show <name>", "Show a template: frame and every glyph's strokes.", false;
    "font info", "Names, metrics, style, classification, brief and glyph counts; `han_style` is the face the pen draws the Han stroke kinds in (sans, song or kai), decided by the pen alone (`han_style` in the schema). `joins` says whether the joined forms were drawn by this tool's join engine (`state`: apart, current or stale; stale comes with `drawn_by`, `engine`, why and `next_step`: run `font join on`). `format` names the format the font is written at (`written`) and the one this build reads (`reads`): a font written at a newer one cannot be opened by this build, which says so.", false;
    "font features", "The features the font's alternates ship in, in the order they apply (locl, numr, dnom, frac, sups, subs, ordn, smcp, c2sc, case, zero, tnum, pnum, salt, ss01…ss20, swsh, init, fina), each with the name a person sees (a stylistic set's own name), its language (locl), where it applies (everywhere, word_start, word_end, language, fraction, after_figures) and the alternates it switches in; `aalt` lists them all in the built font.", false;
    "font locales", "What the font covers per locale: each locale that has regional forms (ja, zh-Hant, zh-HK, ko, zh-Hans, bg, tr…) with its OpenType language and script, how many glyphs have a form for it and which; `known` lists every locale a form can be for.", false;
    "font vertical on|off", "Set the font vertically too, or no longer. `on` derives the vertical form of every full-width glyph that takes one, as a part of the glyph it stands for so it follows every edit: brackets, dashes, ellipses, the long vowel mark and the wave dash turned a quarter clockwise about the centre of the em box, the full stop and commas moved to the upper right of the cell (the Unicode vertical forms); each is an alternate under `vert`, named `<glyph>.vert`. The built font then carries `vhea` and `vmtx`: every glyph advances the em down the column from the top of the em box, read off the metrics, nothing set by hand. `off` takes the derived forms and the metrics away; a form drawn by hand stays. One undo step, or none when the font already stands so; replies with the forms made, drawn again, already there, kept and skipped (with why), and the metrics.", true;
    "font proportional on|off", "Give every kana and mark of punctuation that stands on the em a proportional advance, or take them away. `on` derives each from its ink by the style's sidebearing rule (the white a straight stem of the style's pen gets, less the share of the white the shape carries that the rule gives back): on a line its advance and how far the drawing moves (`shift`), down a column the same ink turned a quarter (`height`, `rise`), each its vertical form's own where it has one; ideographs stay on the grid. Stored on the font and derived again whenever the glyph's drawing changes. The built font carries them as `palt` and, set vertically, `vpal`: off by default, so the em grid stays the default and a text engine asks for them (`shape --features palt`, `shape --vertical --features vpal`). One undo step, or none when every glyph already carries what the rule gives; replies with every glyph's advance and what was made, derived again, already there, removed and skipped (with why).", true;
    "font features add <zero,frac,numr,dnom,sups,subs,ordn,tnum,pnum,smcp,c2sc,locl>", "Make standard features from the font's own glyphs, one undo step: superiors, inferiors, numerators and denominators are the figures' skeletons fitted into their zone and drawn a little heavier than their size, so they keep the text's colour; small capitals are the capitals' skeletons fitted to just over the x-height and drawn with the lowercase pen (c2sc places them for the capitals; accented letters follow); tabular figures are the figures centred in the widest one's width, proportional ones (for tabular figures) their ink with the tightest sidebearings; the slashed zero is the zero with a stroke across its counter; frac makes numerators, denominators and the fraction slash; ordn makes superior letters raised after a figure; locl makes the Turkish, Azeri and Crimean Tatar i (kept out of ligatures), the Bulgarian к, and in an italic or cursive font the Serbian and Macedonian г д п т. Making one again draws its forms again. Replies with what each made, drew again, skipped (with why) and leaves to draw.", true;
    "font add-style <name> --location <Weight=700, Italic=1 | json> --from <style> --weight <bold | 700 | keep>", "Add a style to the family: a copy of a style (the first unless --from) in styles/<Name>/ with its own history, listed in the designspace at the location (read off the name when not given: Bold is Weight=700, Italic is Italic=1) and at every other axis's default; axes are added or widened; a style that would sit where another does (a name like Mono that says no place) gets an axis named after it, at 1; the designspace lists every style as a named instance. Its weight is its place on Weight (else its name's, or --weight): when that differs from the weight it starts from, the copy is drawn at it in one undo step of its own history: the pens widen, a glyph whose counters cannot take the full gain (m, w, ш) gains only its share, outlines no pen draws are offset, and every glyph is spaced again keeping its hand-set sidebearings; --weight keep copies the drawing as it is. Adding is one undo step in the family's history (the first style's): the reply's `undo` takes the style out again, its folder waiting in .loveletter/removed-styles/ for redo.", true;
    "font remove-style <name>", "Take a style out of the family as one undo step in the family's history (the first style's, so `undo --id <id>` without --in-style takes it back): its designspace source and instance go, with every axis no other style sits off the default on (the axes the first style names stay), and its folder (UFO and history) moves to .loveletter/removed-styles/ beside the family's history, where it waits until the step can no longer be undone; deleting it there lets the space go for good. The first style cannot be removed.", true;
    "font rename-style <old> <new>", "Rename a style: its style name (in its history), the designspace source and instance, its UFO and folder. Rename back to undo.", true;
    "font styles", "The family's styles (designspace sources, then masters), which is first, and the glyphs each style draws its own way. Any command takes --in-style <name> to work in one style; skeleton, anchor, code point and ligature edits reach every style that draws the glyph the same way unless --only.", false;
    "font set-info --family --style --files --copyright --license --license-url --version --designer --designer-url --manufacturer --manufacturer-url", "Rename the family and style, and set what the built font says about who made it and how it is shared; --files also renames the style's designspace entry, UFO and folder in a family (rename back to undo those). --version is stored as a person reads a number (`1.1` and `1.10` are 1.100; three digits are exact, `1.001`). --designer-url and --manufacturer-url are the makers' own links (name IDs 12 and 11), and --manufacturer names who makes or publishes the font (name ID 8). Each of the three links is a web address that starts with https:// or http://. An empty value clears a statement or a link. The family name, version, copyright, licence, licence URL, designer, designer URL, manufacturer and manufacturer URL are the family's: each one given reaches every style that says another, and only those given (--copyright alone leaves every style's version as it is), unless --only keeps the change to this style; --style is the style's own and stays here. The reply says what was stored (`version`, `name_id_5`), which styles now say what was given (`in_styles`), and in `next_step` which styles took it, which already said it, and which could not be reached.", true;
    "font set-metrics --upm --ascender --descender --x-height --cap-height --italic-angle --remap", "Set vertical metrics; --remap moves every glyph onto the new lines in the same undo step.", true;
    "font set-style --pen <json> --rules <json>", "Set the font-wide pen and stroke rules. Derived glyphs follow. The pen's `speed` (0 to 1, 0 when left out) draws it like a moving hand: thinner on upstrokes and long straight runs, heavier in tight turns and at free stroke ends. A `pointed` pen (a pointed nib or a brush) draws its width from pressure: downstrokes swell to the full width, upstrokes and joins run at its `hairline` (0.05 to 1 of the width, 0.35 when left out), and `shade` (0 to 1, 0.5 when left out) says how quickly the swell follows the direction of travel. The rules' `apex` (`round`, `flat` or `pointed`; left out, as the pen draws it) says how every apex is drawn — where a stroke turns back sharply (A, V, M) or two strokes' ends meet at a point (a д drawn as two legs): rounded over, cut level at the point, or drawn out to a point — with the legs at full weight up to it, so a flat top is a setting, not a redrawn skeleton.", true;
    "font set-script-style <script> --pen <json> --rules <json>", "Give one script its own pen and stroke rules; its glyphs without a pen of their own follow.", true;
    "font pen advice", "Read the pen off the font's own lowercase loops and joins: loops that close up (drawn with round pens from a hairline up to find the loops the skeletons make, then with the pen: under 15% of their white left, or nowhere wider than 0.032 em), joins drawn edge-on (the ink across each entry and exit, square to its way, under 0.3 of the pen: a broad nib travelling along its own thick axis), and letters whose hairlines fall under 15% of their stems. Then pens tried on a copy and measured side by side (a pointed nib, the nib turned so no join runs along it, less contrast, narrower, round), the better ones ranked by fewest problems then smallest change, each with its numbers and the `font set-style` (or `font set-script-style`) command that sets it. Changes nothing.", false;
    "font rebuild --onto <template|font> --from <history-id> --dry-run", "Replay the font's recorded changes (its applied history) onto a new base: a template as this build ships it (the font itself is rebuilt on a fresh copy, at the lines it was made with) or another font (the changes are made there; it keeps its name). Decisions replay as recorded, glyph names mapped by code point where the base spells them another way; whole-font runs run again on the new base instead of being copied (`font join on|off`, `kern auto`, `font variants`, `font add-template`); what a change brought along by itself (kerns measured again, joined forms) is left to those runs; an earlier rebuild is skipped. Replies with `applied`, `changed` (with how) and `skipped` (with why, op by op), the glyphs drawn anew and whether kerning was measured again. One undo step in the font that changes; --dry-run changes nothing.", true;
    "font clear-script-style <script>", "Hand a script back to the font style.", true;
    "font set-classification --category --class --tags", "Set category, Vox class and tags.", true;
    "font set-brief <text>", "Set the free-text brief that steers suggestions.", true;
    "font join on|off --untuned --no-legibility --glyph <name> --redraw --force", "Join the letters as handwriting does: every lowercase letter drawn with strokes, or built on one (é, ё), gets five forms (first of a run, entered low or high, last of a run entered low or high), its first and last strokes carried on to one standard interface (two heights, one angle each, the font's pen) so neighbours simply overlap at the edge; where a letter can meet the interface more than one way, the way whose worst pair scores best by `font join check` is kept. `calt` picks the forms from the neighbours, looking past marks, and `curs` attaches exit to entry; joined forms are never kerned, follow their letter, and a letter added later gets its own; --untuned keeps each letter's first way, what tuning is measured against. A capital leads into the next letter when its way out meets the lowercase letters in ink and scores well, and, where a text recogniser is here (Vision, Tesseract, LOVELETTER_OCR), when its join makes no word misread: each such capital is set joined in a name and a frequent word (Олег, Глеб), read one reader at a time, and where a word misreads joined but reads apart the capital stands apart with the misreading as its reason (`skipped`: \"joined, Глеб read as Плеб\"); `capitals` says how they were judged (`by`: legibility or ink, each word as read, readings made now and kept from earlier runs, keyed by the glyphs drawn, so a second run reads nothing it has read). Without a reader, or with --no-legibility, capitals join by ink and score alone, as before, and `capitals.note` says so. A form you edited by hand after it was drawn (`join_form_by_hand` in `glyph show`) is kept as it is while its letter is drawn as it was then (`kept_by_hand`, with the next step), drawn again once the letter was drawn again since (`redrawn_stale`), and drawn again whatever its letter with --redraw. The run records the join engine's version with the forms (`joins` in `font info`): a font whose forms an older Loveletter drew says its joins are stale until this is run again. Every form remembers what it was drawn from (`joins_drawn_from` in `glyph show`: its letter's drawing and the joins as a whole), so on a font already joined by this engine the run draws again only the forms whose letter was drawn again since (`redrawn` names those letters, `unchanged` counts the rest), each tuned against the others as they stand; with nothing to draw it applies nothing and says so in `next_step`; a change to the joins as a whole (style, pen, lines, learned weights, --untuned, --redraw) draws every form again, tuned together. A font whose letters are not drawn to join is refused before anything is drawn: when fewer than half of the letter ends plug into a join (the score of `font join readiness`), the error gives the counts and the next step (`font join convert`, or a cursive template), and --force joins the letters as they are; a font that already joins is never refused. One undo step, or none when the font is already joined as this would join it; off removes the forms. --glyph <name> draws one letter's forms again alone, tuned against the others as they stand (the engine record is the whole font's and stays). In a family, joining is the family's: every style joins, or stops, with forms drawn from its own letters, unless --only.", true;
    "font join check --top <n> --no-legibility", "Score how every pair of joined letters joins, worst first: where the halves meet (angle, bend, offset, pen width), points that run through ink, and the white between the letters against the font's usual; each pair one score (0 is seamless) and a fix. Also `legibility`: how the joined words read back through the platform's text recogniser (score, letters at fault, misread words, as `font legibility`), or `unavailable` with a hint where no recogniser runs; --no-legibility leaves it out for a quick run. Where the joined forms were drawn by another join engine than this tool's, `joins` says they are stale and that `font join on` draws them again. Changes nothing.", false;
    "font join connect <left> <right>", "Connect a pair of joined letters: lengthen the left letter's exit stroke so its ink overlaps the next letter's bowl mid-thickness, and round a flat-cut exit terminal so a pointed pen's upstroke keeps its ink; the pair is then re-scored with `font join check` to confirm. One undo step.", true;
    "font join mark <left> <right> good|bad|clear --note <text>", "Mark a pair of joined letters good or bad by eye (a glyph name or a character each), with your words if you like; clear takes the mark away. The mark keeps the two letters' drawings: once either is redrawn it is stale until you mark the pair again. `font join check` shows each pair's mark; `font join learn` fits the measure to the marks. Replies with every mark.", true;
    "font join marks --clear", "List the pairs marked by eye: verdict, your words, whether a letter was redrawn since (stale), counts, whether the measure learned from them, and the next step; --clear takes every mark away as one undo step.", true;
    "font join learn --forget", "Fit the join measure to your marks: the weight of each feature (how the halves meet, ink at the seam, doubled strokes, a join running flat along the baseline, ...) so every pair marked bad scores worse than every pair marked good, kept as near the measure's own as that allows; `font join check` then scores with them. Replies with agreement before and after (share of bad/good mark pairs ordered right), the features your eye weighs most, each marked pair's score and rank before and after, and unmarked pairs that now rank with the bad ones (probably bad too: please check). Stale marks are left out. --forget goes back to the measure's own weights, keeping the marks.", true;
    "font join readiness", "Score the font before its letters join: each lowercase letter drawn with strokes of its own is read at both ends (where the pen starts and stops) against the join style; an end plugs in when it sits near a join height at its edge running the join's way. Replies with `score` (share of ends that plug in), letters and ends ready, `mean_reach_pens` (how far joins would have to bridge), `prediction` (clean, tails or retrofit, in words), the style judged against, every end that does not plug in with why (`its last stroke ends moving down (-90°), where a join leaves rising at 35°`; a closed ring has no end) and the next step. In a font already joined by another join engine than this tool's, `joins` says the forms are stale and that `font join on` draws them again. Changes nothing.", false;
    "font join convert --redraw", "Redraw the lowercase letters from the cursive skeletons (latin-cursive, cyrillic-cursive), fitted to this font: carried onto its lines zone by zone, as wide as its own letters run against the print skeletons (`width`), drawn with its pen and leaning by its slant; a letter the template builds on another (й on и) is built the same way, keeping its own mark; the join style the skeletons were drawn to comes along unless one was set by hand. Letters drawn by hand stay unless --redraw; `kept` says why each stayed. One undo step. Replies with `redrawn`, `kept`, `templates`, `width`, readiness `before` and `after`, and the next step (`font join on`).", true;
    "font join style --low --mid --high --low-angle --mid-angle --high-angle --overlap | --reset", "Show the interface joins meet at (read off the font unless set), or set any part of it; the forms are drawn again to it. One undo step.", true;
    "font variants on|off --count <2|3> --amount <0..1>", "Natural variation: every lowercase letter drawn with strokes (or built on one), and each of its joined forms, gets variants drawn from its own skeleton (the loop up to 8% larger or smaller, a lean of up to 2° about the baseline, tails up to 6% longer or shorter, free stroke ends a few units off, all times --amount, 1 unless set); plugs stay exact, so joins still meet. `calt` rotates the forms by position after the joins: a letter after the same letter within 8 letters of a word takes the next form, any other the form its left neighbour points at, so `ll` or `mm` never repeat one form; layout and previews pick the same. --count is how many forms each letter cycles through, the letter as drawn among them (3 unless set). Variants follow their letter, kern as it, and are named `a.v2`, `a.join_out.v3`. One undo step; off removes them. `font info` reports `natural_variation`.", true;
    "font set-monospace --advance <width> | --off", "Every glyph shares one advance (recentred), or advances vary again. Only a glyph that does not stand on the cell yet is fitted: one whose advance is the cell and whose ink is no wider than the cell stays exactly as it is, so the width that the font already has changes nothing (`glyphs` names what moved). A coding ligature, a run piece and a terminal symbol are never narrowed into one cell. A ligature of a word (`--whole-word`) goes onto the grid: its glyph takes one cell and keeps the drawing of the whole word, and a `ligature_spacer` follows for each further letter; `--off` makes it one glyph as wide as its letters again.", true;
    "font build --out <file.ttf|file.woff2|file.woff|folder> --check --variable --no-hint --budget <size>", "Compile static TrueType fonts: one style (--in-style, or a family of one) to a file, or every style of a family, one file each -- into a folder, or, when --out names a .ttf file, from that stem with each style's name added before the extension (out.ttf → out-Bold.ttf), in the family's order; --variable builds every master into one variable font. A static font is hinted from the skeleton (zones and stem widths in `cvt`, rounded per size in `prep`, each glyph's edges anchored and its stems linked); `hinting` in the reply says what was hinted. --no-hint leaves it unhinted. Every font ships a `gasp` table. Only TrueType (glyf) outlines are written: an --out ending in .woff2 or .woff is that web font made from the TrueType (built in the font's .loveletter/web/; the reply's `format`, `bytes`, and `truetype_bytes` for the TrueType), and one ending in .otf (CFF) or .ttc is refused rather than given TrueType under that name. `size` in the reply says how big the file is (and as WOFF, compressed), where the bytes went (letters, join forms, variants, alternates, Han characters, hinting, layout rules) and, over the budget (500KB unless --budget says, nothing stored), a `warning` naming the `cause` with its numbers and a `hint`.", false;
    "font release --out <dir> [--license ofl]", "Build the family for handing out: every style's TrueType into a folder (made if missing), each with the licence, copyright and version a style does not yet say and installable embedding (fsType 0, which every build already writes). --license ofl sets the SIL Open Font License 1.1 (name IDs 13 and 14, version 1.000, and a copyright read off the font's designer or family) where a style does not say it, and records that as one undo step per style; the reply's `undo` is the open style's step. Each style is written as <Family>-<Style>.ttf, its WOFF2 (Brotli) and WOFF (zlib) beside it, and a zip holding that TTF together with OFL.txt; the family's zip (`family_zip`, the family's words lowercased and hyphenated: lords-connected.zip) holds every style's TTF with OFL.txt. Each style's row counts its `characters` (the cmap) and `glyphs`, for a page about the font to quote, and says what the style now says of itself (`info`). The folder describes itself: `release.json` beside the files (`manifest`) lists the family, its version, every file with its size, each style's counts and licence, and the family's zip, so a site or a script reads the folder, not this reply.", true;
    "font release-web --out <dir> --languages <en,ru,zh-Hans> --characters <text> --characters-from <path> --slices", "Build the family for a website. Every style is built and hinted as `font release` builds it, then cut down to the characters that the languages need (en: printable ASCII, the Latin-1 letters and signs, typographic quotes and dashes; ru: А–я with Ё ё, the stress mark, « » „ “ — № ₽; zh-Hans: the 3,500 characters of level 1 of the 通用规范汉字表 from Unihan's kTGH, with CJK punctuation, full-width and vertical forms), the characters of --characters, and those that --characters-from finds in a site's files (the text of HTML pages and the attributes a reader sees, Markdown and text files, and what CSS writes with `content:`; a folder is read whole, except for hidden folders and node_modules). The cut keeps every glyph that a kept character reaches through the font's substitutions (local, vertical and alternate forms, ligatures, small capitals, figures) and the parts that composite glyphs are built from; kerning, mark positions and contextual spacing stay for every pair of kept glyphs, and the names, licence, line metrics and hinting stay as they are. Each style is written into the folder as <Family>-<Style>.woff2, beside a stylesheet named after the family (sea-of-love.css) with one @font-face rule per file: font-weight and font-style read off the style's name, font-display swap, a relative URL and the file's unicode-range. --slices splits the Han characters into files of 200, most frequent first (Unihan's kHanyuPinlu counts), with every other character in one base file, so that a page downloads only the files that hold its characters. Each style's row gives the whole font (`full`: TrueType and WOFF2 bytes, characters, glyphs), the web files together (`web`), each file with its bytes, characters, glyphs and unicode-range, and the characters asked for that the style does not draw (`missing`, and `missing_from_files` for those the site's files use). --dry-run builds nothing and lists what each style lacks and the files it would write. Changes nothing in the font.", false;
    "font release-check", "Check the family as a foundry's gate would before it ships. loveletter builds every style into the font's `.loveletter/release-check/` and reads the built files for what the stores refuse. Each finding names its style, what is wrong and the command that fixes it. It looks for a family name or version that differs between the styles, style bits that say something other than the style name, and a weight class off the style's place on the Weight axis. It also looks for line heights that differ between the tables or the styles, `.notdef` not first, a glyph name that is not a valid name, a mark that `GDEF` does not class as a mark, a kern wider than a quarter of the em, a licence, copyright or version that is not stated, and axes that no `STAT` table names. Replies with the `styles` checked, the `findings`, their `counts` by code and a `next_step`. Changes nothing in the font.", false;
    "font proof --last --against <font> --top <n>", "Proof every style of the family (--in-style: that one): every lowercase pair (in a joined font, every join), every capital before every lowercase letter, the script's other letters and its punctuation in words, per script the font covers (Han: its most frequent characters and pairs), as PNG pages at 16 and 48 px in the font's `.loveletter/proof/pages/`. Against the last proof it names the items (`changed`, each with its cells on every page and its `page`, the picture at 48 px) and glyphs (`glyphs_changed`) that moved, with a picture per changed page in `diffs` (unchanged cells faded, changed ones framed, ink that went red, ink that came blue). Cells whose text, glyphs and places are unchanged are copied, not drawn (`cells_reused`, `millis`). --last prints the last proof's report without drawing. --against <ttf|otf|ttc> sets the same items in that built font (as a text engine sets it: its own kerning, ligatures and joins), beside the style its name table names (--in-style: that one, else the family's first), and ranks them in `changed` by `share`, the share of the item's ink that differs at 48 px, top first (--top <n> keeps that many; `against.changed_count` is the whole); an item differs when more than 3% of its ink does (`against.floor`), twice what rounding to the built font's units comes to (`against.largest_unchanged` says how close the rest came). The pages and pictures are kept in `.loveletter/proof/against/`, captioned: red is ink only the built font has, blue ink only this font has. Items the built font cannot set are `against.missing`, characters only it maps `against.reference_only`; neither is an error. `next_step` says what to open. Changes nothing in the font.", false;
    "font specimen --web <folder> [--style <name>] | --check <site.css|page.html>", "The font as a browser sets it: --web builds and hints the font as `font build` does and writes a folder holding it as WOFF2 (Brotli), WOFF (zlib) and TrueType, `specimen.css` (the @font-face rule, WOFF2 first; font-feature-settings for the features a browser applies itself that the font has, liga, calt, curs, kern; for a joined font a .joined rule with letter-spacing, word-spacing and font-variant-ligatures normal; :lang rules for each language with its own forms; a .vertical rule with vert; a rule per stylistic set and other feature), and `index.html`: per script the font covers its test words (as `font legibility` reads them) and characters, each language's forms, each feature off and on, a vertical column, and a self-check that warns on the page when a joined sample's computed letter-spacing is not normal (or its ligatures, calt, curs, liga are off, or the font did not load). In a family of several styles it writes every style into the folder: one @font-face rule per style with the font-weight and font-style read off its name (Bold 700, Italic italic; what weight and slant cannot tell apart, such as Mono, gets a CSS family of its own, \"<Family> Mono\"), a rule per style (.style-bold), a page per style (<Family>-<Style>.html) and index.html setting the family together (each style's row with the CSS that picks it, and a paragraph where <b> and <i> pick the bold and italic faces), its self-check covering every style; the reply's `styles` holds each style's reply. --style <name> (or --in-style) writes one style alone, as before. Replies with the files, the built font's features, the samples, `joins` (each joined sample shaped from the built file by HarfBuzz and where exit and entry did not meet) and `letter_spacing` (what in the font spaces its joins, as `check` reports it). --check reads a stylesheet or page for what would space joined letters or undo their joins (letter-spacing not normal, ligatures or calt/curs/liga/rlig off, text-justify inter-character, text-rendering optimizeSpeed), each with its line, selector, why and fix. Changes nothing in the font.", false;
    "font hint preview <glyph> --out <file.png>", "Build and hint the font, and draw the glyph's pixels at 11, 12, 13 and 16 px into a PNG: unhinted above, hinted below (the TrueType hints run in full), each pixel blown up 5 times. Changes nothing.", false;
    "font hint check --glyphs <a,b>", "Build the font, hint it from the skeleton, and report per glyph the zones (metric lines its edges sit on) and stems the skeleton gave and whether each was hinted, plus the font's zones, shared stem widths and `gasp` ramp. A glyph with no skeleton (baked, or drawn as an outline only) is listed under `glyphs_without_skeleton`. Changes nothing.", false;
    "font set-axes --axes <json>", "Set the axes of variation.", true;
    "font set-master --name --location <json> --style <json> | --pen <json>", "Add or replace a master drawn from the same skeletons.", true;
    "font remove-master <name>", "Remove a master.", true;
    "font masters", "List axes and masters.", false;
    "font mark set <name> --shape <json>", "Define a mark (one shape or an array) or change it everywhere it is placed, in one undo step.", true;
    "font mark list", "Every mark, its shapes, and the glyphs that place it.", false;
    "font mark delete <name>", "Delete a mark no glyph places any more.", true;
    "glyph list --status --baked", "List glyphs with status and advance.", false;
    "glyph show <name>... | --all --fields <a,b>", "Show glyphs in full: one gives {glyph, terminals, parts, han_style}, several or --all give {glyphs: [...]} (named order, or the font's). A name that is not a glyph goes into `not_found` beside them; only a call that finds none of its names fails. `han_style` (for a glyph with Han kinds) is the face its pen draws them in: sans, song or kai. Every setting an op can store is present, unset ones as null, [] or false (pen_scale, joins, ligature_of…); --fields keeps only those fields of each glyph (name always). `parts` says how each component is drawn (`part_drawing` in the schema). `used_by` lists the glyphs built on it, each with how (`part`, `structure`, `position_form`, `alternate`…), so a person who redraws a part knows which characters to read again. `override_states` (for a glyph with outline overrides) says where each override lands now (`override_state` in the schema). In a family, `overridden` says whether this style (--in-style) draws it its own way.", false;
    "glyph match-family <name> --in-style <name>", "Draw the glyph the family's way again in that style: the first style's skeleton and anchors, the style's own pen. One undo step.", true;
    "glyph measure <name>... | --all --against <font:path or name>", "Stems, counters, sidebearings, overshoot and contrast, in font units: one glyph gives its numbers, several or --all give {glyphs: [...]} (named order, or the font's), a table of the whole font to sort or filter (the glyphs whose ink sits on their advance, say). A glyph named also gives `strokes`: each stroke's narrowest width read off the outline (`at`, the width `drawn` there, the `full` width that its pen draws there, their `fraction`, and `thin_for`, how long a stretch lies below 0.75 of it; the --all table leaves them out). A glyph named that is built from parts also gives `parts` (schema `part_ink`; the --all table leaves them out, because each part is drawn to measure it): each part's ink box as the glyph draws it, in em (`ink`: x, y, width, height from the origin and baseline) and in font units (`ink_units`), with its component number, glyph, and the character and slot that its structure gives it (票, `inner` in ⿸𭤨票). --against names another face as `render rows` does (`font:Hiragino Sans GB`, a font file, another loveletter font): the same character's outline there is split into the same parts, contour by contour, and each part gives `against` (its box there, the contours that fell to it, or `why` there is none: the face draws two parts in one contour); the reply's `against` names the face and its whole ink, and `han` puts the colour numbers of both drawings side by side (face, ink, the centre's white, the narrowest white, boxy), read with the same pen.", false;
    "glyph review <name>... --fix", "What a designer would say about the glyph, from measurement, each remark with a fix, and how it reads; several names give {glyphs: [{glyph, findings, legibility}, ...]} in the order named, measured against the font once. A part that other glyphs place is also drawn as the two of them with the lightest and the heaviest pen draw it (their pen scale and the size they give it, measured on the part's own drawing), and what shows there and not on the part alone is a finding with that glyph and pen, its code the check's own with `_where_used` after it (`self_crowding_where_used`: a crack that shows where the part is used). How it reads: `legibility` (schema `glyph_legibility`) says in words how the platform's text recogniser read it in the test words that set it and alone (`said`: `s reads as s in 3 of 3 test words`), the same pictures `font legibility` draws, so readings either made are remembered and an unchanged glyph asks the reader for nothing; a misreading is a finding (`misread_in_words`, medium; `misread_alone`, low), and where nothing can be read (no reader, the Mac's screen locked, no test word sets the glyph) `skipped` says why and the review goes on. Among them, what shows at display sizes (200–300 px a em) where its strokes meet: `junction_bump` (a knob on an apex, a round end lumping out of the stroke it lands on, the round top of a stroke that doubles back standing proud of the stroke that leaves it), `junction_notch` (the legs pinched under an apex, a dent) and `junction_step` (two strokes' edges a few units off), each with its size in units and pixels and the setting that answers it (`glyph set-apex` or the style's `apex`, `glyph set-end`, or the skeleton moved). Two strokes whose ends were drawn to meet and miss each other show a lump on the corner (`stroke_ends_miss`): one runs a few units past the end of the other, and the fix is the whole `glyph set-skeleton` with that end moved onto the other one. An end that is cut where it lands on another stroke is not held to the font's rule for ends (`terminal_off_rule`).", false;
    "glyph diff <name> --steps <n>", "What moved in the glyph since an earlier change, as numbers, for an agent that reads numbers rather than pictures. --steps says how many changes back to compare with (1, the last change, unless given). Replies with the skeleton points that moved and by how much, the strokes, parts and anchors that were added, removed or changed, the advance before and after, the outline's point count and box before and after, and a one-line `summary`. `steps_back` is smaller than asked when the history is shorter, and `added` is true when the glyph did not exist then. Changes nothing.", false;
    "font measure", "Spread of stems and sidebearings across the font — mean, stddev, median and p10/p90 with the count — the outliers, and the measured terminal shapes (serif share and mean flare).", false;
    "font measure --against <ttf>", "Set the font's numbers beside a shipping font's: vertical metrics, the advance spread, stems, sidebearings, set width, measured overshoot, kerning, the ink's mass-centre and the measured terminal shapes, each with mean, stddev, median and p10/p90. What a built font does not store — the overshoot rule, the declared terminals, pen angle, join thinning — is left out rather than guessed.", false;
    "font qualities", "Ten numbers that express the font's numeric signature, each measured quality as mean, stddev, median and p10/p90, plus the ink's mass-centre and the measured terminal shapes (serif share and mean flare) beside the declared terminals.", false;
    "font qualities --detailed", "The same signature with the full p5/10/25/50/75/90/95 fan for each measured quality and the mass-centre distance.", false;
    "font distance --against <ttf> --weights <json> --size text|display", "How far the font is from a reference, per quality and in total, each axis with the command that moves it.", false;
    "font set-target --distance --against <ttf> --weights <json> --review none|low|medium|high --rhythm --scripts a,b | --clear", "Say what done means: distance to a reference, review tolerance, rhythm, scripts.", true;
    "font score --against <ttf> --weights <json> --frequency-file <path>", "Is the font done? Lints, review, shaping proofs, coverage, distance, then the first blocker and its command. For a Chinese, Japanese or Korean font, `frequency` says how much of the lists its writing is judged on it draws (as `font coverage` counts it) and the first it lacks; it judges on the list saved with the font (`font coverage --save-frequency`) when there is one, and --frequency-file on your own list for this command.", false;
    "font coverage --frequency-file <path> --limit <n>", "How much of each target script the font draws (`scripts`, as `font score` counts it), and `frequency`: the lists the font's writing is judged on, each band with how many the font draws and its missing characters in the list's order (up to --limit, default 100; each with code point, glyph name, rank and, for an ideograph, strokes and radical) and the radicals most of them share. `language` says which writing: a font that draws kana (or targets them) is Japanese, judged on the kana template's kana, the 2,136 常用漢字 (kJoyoKanji) and the 人名用漢字 (kJinmeiyoKanji); one that draws Hangul (or targets it) is Korean, judged on the 2,350 syllables of KS X 1001, all 11,172 and, when it writes Han too, the 1,800 교육용 기초 한자 (kKoreanEducationHanja); any other that targets Han or draws an ideograph is Chinese, judged on the 500, 1000 and 2500 most frequent characters (kHanyuPinlu) and the three levels of the 通用规范汉字表 (kTGH), on its traditional forms when it draws those. Unihan has no Japanese or Korean frequency or school grade, so kanji and hanja come fewest strokes first. A list saved with the font stands in for the built-in ones (`saved` true); --frequency-file takes your own list for this command (one character per line, most frequent first; a count may follow after a tab; `U+7684` works; `#` starts a comment), cut at 500, 1000, 2500 and 3500. The lists ship with the tool under the Unicode License v3. Changes nothing.", false;
    "font coverage --save-frequency <path> | --clear-frequency", "Save your own frequency list with the font, or forget it: `font score`, `font coverage`, `prompt` and the apps' briefing then judge coverage on it (or on the built-in lists again). The characters stay in the font (`font info` shows the list's name and length). One undo step; replies with the coverage on the list it now keeps and `saved` (name and length, null once cleared). A list read again replaces the one saved.", true;
    "font rhythm <text> --master --height", "Measure a word as rendered: colour, spacing and counter evenness with a composite rhythm score, no picture written.", false;
    "font redraw --sheet <png>", "Draw every glyph again with this build's drawing engine, as one undo step. A font that an older engine drew needs this (`outlines_stale` in `font review`), and it does not need its history replayed as `font rebuild` replays it. Replies with how many glyphs it `drawn`, `engine_was` and `engine`, and a row for each glyph that the engine draws differently (`changed`, the one that moved furthest first): its name, its characters, how many units its outline `moved` and its ink box moved (`box_moved`), in which piece (`moved_in`: `own` for its own strokes, or the name of a part that it places), and how many glyphs are built on it (`reaches`) and how many of those change too (`reaches_changed`). A letter whose picture follows a changed part or mark has a row of its own, and its `moved_in` names the part. The rows describe the font as the whole change leaves it. `reached` lists the glyphs that the engine draws as it did and that still come out different, because loveletter worked them out again from a changed glyph; `same_again` names the glyphs that the change drew again and that ended as they were. --dry-run shows all of it and changes nothing. --sheet <png> draws the proof: each glyph that moved by a unit or more as the font stores it, as the engine draws it now, and both in one place (the stored outline filled grey, the new one as a black line), then a row for each changed glyph that others are built on, with some of them drawn the same way. The sheet is cut into pages of eight rows, the first in the file named and the next in files named after it (`-2`, `-3`); `sheet` names them, with the glyphs on each and what the sheet shows in words. Nothing changes, and nothing is recorded, for a font already drawn by this engine. A baked glyph keeps its outline. `schema` describes the reply under `redraw`.", true;
    "font likeness --against <font file> --face --script <name> --top <n>", "How alike every character is to the same character in a built font, worst first: each drawn small, cropped to its ink, blurred until the weight of its strokes no longer counts, and compared by correlation (1 for the same drawing). Two shipping faces fall under the floor (0.45) for one character in a thousand, so a character under it is built from the wrong parts, squeezed, or drawn wrong. Judges what a text recogniser cannot: a rare ideograph it does not know. Replies with `compared`, `reference_lacks`, `floor`, `below_floor`, `median`, the `--top` least alike (`worst`: char, glyph, likeness) and the next step. Changes nothing.", false;
    "font compare --against <font file, loveletter font or installed name>... --set <template|script> --top <n> --least-first --sheet <png>", "Every character beside the same character in other fonts, most different first. Each character takes the first of the fonts named that draws it (a file, a loveletter font such as a copy of this one, read in the style of the same name, else its first, or an installed font's name such as `Hiragino Sans GB`); with none named, the platform's own text faces are tried. Four measures, each 0 to 1, say how different two drawings are: `shape` (one less their likeness), `weight`, `proportion` and `size`; `difference` weighs them together, the shape most. --set takes a template's characters (`cjk-basic`) or a script's (`han`). Replies with the `fonts` used and how many characters each supplied, `not_found`, `compared`, `no_reference`, the `median` difference and the `rows` (char, glyph, reference and the measures). --sheet writes the listed pairs side by side, a bar under each pair as long as its difference. Changes nothing.", false;
    "font reading sheets <characters> --characters-file <file> --set <template|script> --change <history id> --since <history id> --sample <n> --against <font file, loveletter font or installed name>... --against-style <style> --before <n> --out <dir> --seed <n> --size <px> --reference-only", "Sheets of characters for a reader who reads by eye: a person or a language model, which was not trained on the usual fonts the way a text recogniser was. Each character asked for that the font draws is set once at --size pixels per em (64 by default), in a shuffled order (--seed, 1 by default), ten to a row and eight rows to a sheet, each row numbered in grey, into <dir>/a/sheet-01.png and on. --against sets the same characters in a reference font in another order, into <dir>/b; each character takes the first named font that draws it, and a character that none draws is left out of both sets (`no_reference`). --against also takes a loveletter font (a .designspace, a .ufo, or a folder that holds one), such as a copy of this font before a change: it is read without its lock and drawn as this font is, in the style --against-style names, else in the style of the same name, else in its first style. --before <n> sets the reference in this font as it stood n changes ago, from its history. With a loveletter font as the reference, the score reads as before (the reference) and after (the font). --change <id> reads what that change of the history wrote: the characters of the glyphs that it wrote (an outline that strokes or parts draw again does not count), and up to --sample (60) of the characters built on those glyphs, the most common first (by the font's own frequency list, else the 通用规范汉字表), set in the font right after the change beside the font before it (or the --against fonts); --since <id> takes that change and every later one, with the font as it stands. Characters named as well replace the ones picked, for a second read of a change's faults. `change` in the reply names the changes, the glyphs written, the characters written, how many users were found and those read; the key records the change. The folder names do not say which font a set shows; the key and the reply's `fonts` name each set's font, its path and style. <dir>/key.json says which character stands where; keep it from the reader. --reference-only writes the reference's set alone; a control read of the characters that a first read got wrong is fairer with both sets, which --against alone writes. Replies with the `sets` (role, folder, `drawn_in`, `fonts`, rows, sheets), the `characters`, those left out (`not_drawn`, `no_reference`), the `reader_brief` to pass on with the sheets and the next step. Changes nothing in the font.", false;
    "font reading score <dir>... --font-answers <file>... --reference-answers <file>...", "Score a reader's answers to the sheets that `font reading sheets` wrote. Without answer flags, the answers saved in each folder are scored: the text files in <dir>/answers/a and <dir>/answers/b, which `font reading read` writes, one per sheet. Each folder is then one read, and several reads of the same characters are scored together under `reads`: `confirmed` (misread in every read of the font, two reads or more, and read right in every read of the reference, the surest first, each with what every read took it for and `same_each_time`), `read_once` (faults that one read alone has, to read again), `noise` (read right in one read of the font and wrong in another), `both_wrong`, `no_reference`, and `font_agreement` (characters read more than once, how many flipped, the flip rate, and the share of misreadings that did not repeat); the next step opens the surest fault and gives the commands of the next read. Each answers flag takes one or more files. A second folder holds a control read (`font reading sheets --reference-only`): each set is scored against the folder that holds it. An answers file holds one line per row: its number, then its characters in order (`3<tab>巳己`, `Row 3: 巳 己`); spaces and the punctuation a reader writes between characters are dropped, unless the set holds them. Each character is scored by its place in its row; a row answered with another number of characters is scored place by place and listed under `uneven_rows`, and a row with no answer counts neither way (`unanswered_rows`). Replies per set with `read_right`, `read_wrong`, `score` and each misread character; with both sets, `comparison`: `faults` (read right in the reference and wrong in the font, with what the font's was read as), `reverse` (right in the font, wrong in the reference) and `both_wrong`, over the characters that both sets answered; when both sets come from versions of a loveletter font (`font reading sheets --before`, or --against a copy), `comparison.before_after` names the version `before` (the reference) and `after` (the font), and counts the characters that the change made harder to read (`worse`, the faults) and easier (`better`, the reverse). After a read of the font alone, the next step gives the commands of a control read: both sets of the misread characters, on sheets of the same size, scored on their own. When the reference's set comes from a read of the reference alone and the font's set is longer or drawn at another size, `conditions` says that the reads differ and how to read both fairly. Reads no font and changes nothing.", false;
    "font reading read <dir> --reader <command> --parallel <n> --timeout <seconds> --again", "Read the sheets that `font reading sheets` wrote with a reader command that you name, save its answers beside the sheets, and score them, in one command. loveletter ships no reader: --reader (else the one saved with `settings set reader`) is a shell command line, run through `sh -c` (on Windows `cmd /C`) once per sheet, --parallel (4) sheets at a time. It gets the brief and the sheet's path on its standard input and in its environment (LOVELETTER_SHEET, LOVELETTER_BRIEF, LOVELETTER_ROWS: `9-16`), and prints one line per row, as the brief asks. A reader that fails, prints no answer for the sheet's rows, or takes longer than --timeout (600 seconds) is stopped and tried once more, then reported under `failed` with why. Each sheet's answers are saved as soon as they come (<dir>/answers/a/sheet-01.txt), so nothing is lost when a run stops, and a later run reads only the sheets that have no answers (--again reads them all). Progress goes to stderr, one line per sheet. Replies with the `reader`, the sheets `read` (rows, rows answered, tries, seconds), `already_read`, `failed`, and the `score` that `font reading score <dir>` gives. Changes nothing in the font.", false;
    "font legibility --words <word>... --size <px> --languages <tags> --against <font file> --features <ss01,salt…> --all-characters --skip-scripts <names>", "Whether a reader can tell the letters apart, in any script: test words rich in confusable letters (minimum, шиншилла, 自己 已经, a pangram per script, plus --words) and every letter the font draws alone, in lines of no particular order, are drawn at --size pixels per em (default 24; below 24 at three pixel phases) and read back by the platform's text recogniser (Vision on macOS, Tesseract on Linux, Windows.Media.Ocr on Windows), each script in its own language (zh-Hans for Han, ru-RU for Cyrillic) unless --languages. Replies with the score (share of words read as written), a letter score for the words, `characters` (the share of letters read right alone, the honest test, and each misread one with what it was read as and its glyph: `巳 read as 已 2 of 3 times`), `confusables` (己已巳, 土士, шщ… side by side), each misread word, the letters most often at fault with the glyph to fix (`m read as rn in minimum`), words the font cannot set, and the next step; --against reads a built font (.ttf, .otf, .ttc) the same way, beside. --features sets every picture, in both fonts, with those features' alternates on, as `layout --features` sets text (a stylistic set read in place of the default forms; a feature the font has no alternates under is refused); the reply's `features` says which were on and each misread letter's `drawn` names the alternate. A reader that does not answer (Vision while the Mac's screen is locked) ends with a plain error, not a hang. `font join check` carries the same score. Changes nothing. Alone, a sample of 1,200 characters is read; --all-characters reads every one (about 45 minutes for 21,000 on a Mac), and --skip-scripts cyrillic,greek leaves those scripts' words and characters out.", false;
    "font review", "What a designer would say about every glyph, worst first, each with a fix. `font` holds the findings about the font as a whole. Under `family`, the review asks about the glyphs that a heavier style of the family draws with a thinner pen than a lighter style does (`weight_inverted`, low), and names the glyphs in which the heavier style closes whites that the lighter style keeps open (`whites_closed`, low). It gives one finding of each kind for each pair of styles, and `glyphs` lists every such glyph with both pen widths or both counts of whites.", false;
    "font even", "Level the colour across the Han set: each ideograph's share of the pen (`pen_scale`) is set so its ink meets the set's median, within 0.8 to 1.25; one undo step, and a second run changes nothing. Lists each share set, the ideographs held at the band's edge (their drawing must change), those kept at the most that a person set for them (`held_at_most`, from `glyph set-pen-scale --at-most`) and those left alone.", true;
    "font weight-policy [one-pen|even-colour]", "Show or choose what the font aims at in the weight of its ideographs. `one-pen` draws every ideograph with the style's pen, so a dense character sets a darker grey on purpose: `font review` then reports no `too_dense` or `too_light`, `font score` no uneven colour, and `font even` refuses to undo the choice (`font even --follow-structure` still runs). `even-colour` aims at an even colour again, as a font that never chose does. Without a choice, the command shows the policy. Choosing one pen also removes, in the same undo step, the pen scales that the ideographs and their forms without a code point (`uni7AF9.top`) store (`font even` leaves one on each), in every style, even from a style that has none left itself; it keeps a share set with `glyph set-pen-scale --at-most` and a pen of a glyph's own, and choosing it again removes the scales stored since. Replies with the `policy` (`even_colour` or `one_pen`), the `band` of pen scales that `font even` keeps each ideograph in under even colour (0.8 to 1.25, fixed by measurement), whether the review checks the colour (`colour_checks`), what the policy `means`, the scales that the choice removed (`cleared`, each with its old `pen_scale`), every ideograph that the style still draws with another pen under one pen (`off_the_pen`: its `kind`, `pen_scale`, `at_most` or `own_pen`, its `pen_width` beside the `style_pen_width`, why and the `fix`) and the `next_step`. Choosing is one undo step and reaches every style of the family; a font that chose one pen needs format 25 to open.", true;
    "font balance [chars...]", "Set each Han character in its em cell as a shipping face does: its face centred, then pulled a quarter of the way against its centre of gravity (a character heavy at the top sits a little lower), at most 3% of the em and inside the 92% band; scaled to the set's face where `face_off` says it is larger or smaller, with a boxy face (口 国 日) drawn slightly smaller whatever it is now (a boxy part is scaled, never moved, and the characters that place it keep their ink); and a centre crowded where the set's is open (中宫) spaced apart between its parts. Moves strokes, parts and shapes, or a baked outline; a composed character, a part others are built from, a position form and a placeholder are left alone with why. One undo step, and a second run changes nothing. Replies with each character moved (`moved`, `scaled`, face and offset before and after), those left alone, and how many were off centre and off the set's face before and after; `font review` names one off centre (`off_centre`) and a crowded centre with parts to space (`inner_space`).", true;
    "font foreground <text> --against <ttf> --out <svg> --fill", "Draw text with another font's outlines as a foreground SVG to trace or reference.", false;
    "font import --against <ttf> --text <chars>", "Bake another font's outlines into these glyphs, scaled, one undo step.", true;
    "font import-kerning --against <ttf>", "Import a shipping font's kerning pairs, one undo step.", true;
    "font import-ttf <path> --out <dir> --family --style --face", "Read a shipping font in as a new font: outlines baked, metrics, code points and names kept, its kerning as pairs set by hand; needs no --font.", true;
    "font scan --file <png> --letters <string>", "Find and trace the letters on a sheet, importing them in reading order; refuses when shapes and letters disagree.", true;
    "font scan --file <png> --letters <string> --annotate <boxes.json>", "Write the sheet's shapes as a boxes file to correct by hand, no reader needed.", false;
    "font import-glyphs --file <png|jpg> --letters <string> --languages <list>", "Read the letters a picture contains and import them as glyphs, every letter or only those named.", true;
    "font import-glyphs --annotations <boxes.json>", "Import the letters a boxes file names, each from its own box on the picture.", true;
    "font import-glyphs --file <png|jpg> --annotate <boxes.json>", "Write what the reader found as a boxes file to correct, without importing.", false;
    "boxes list <boxes.json>", "Every box of a boxes file, numbered from 1, with its letter and place, and which are unnamed.", false;
    "boxes set <boxes.json> <number> --ch <letter> --box <x,y,w,h> --move <dx,dy> --baseline <y>", "Rename, move or reshape one box before tracing.", true;
    "boxes add <boxes.json> --box <x,y,w,h> --ch <letter> --at <number>", "Add a box round a letter the reader missed.", true;
    "boxes remove <boxes.json> <number>...", "Remove boxes that hold no letter.", true;
    "boxes merge <boxes.json> <first> <second>", "Join two boxes that are one letter; the first keeps its letter.", true;
    "boxes ink <picture> --out <png>", "Write the picture's ink as the tracer sees it, paper and stains lifted off.", false;
    "glyph hint <name> --file <png> --letter <ch> --alphabet <order> | --box x,y,w,h", "Crop a letter, or a box, out of a sheet and set it as the glyph's tracing background.", true;
    "glyph hint --all --file <png> --alphabet <order>", "Crop every letter of the alphabet the font has a glyph for, in the sheet's reading order, as one undo step.", true;
    "font import-kerning --against <ttf>", "Import a shipping font's kerning pairs, one undo step.", true;
    "glyph new <name> --unicode --advance --ligature-of <a,b,…> --whole-word --calt", "Add an empty glyph; with --ligature-of, a ligature of those glyphs drawn side by side, every stroke, shape and mark of each, as wide as they are, in one undo step. In a monospace font a --whole-word ligature (a keyword) keeps the grid: its glyph advances one cell, a `ligature_spacer` follows for each further letter, and it stays out of a name (`returned`, `return2`, `return_value`).", true;
    "glyph delete <name> --with-dependents | --detach | --recompose", "Delete a glyph; undo restores it whole. Refused while glyphs are built on it, naming them: --with-dependents deletes them too, --detach keeps each drawn as it stands, and --recompose also lays each composed one out again from its structure (a deleted position form gives its place back to its part), in every style it reaches (`recomposed` in the reply).", true;
    "glyph derive <name>... | --all", "Accept placeholders: keep the skeleton, follow the font style; several names are one undo step, and a space (U+0020, U+3000) is accepted as the nothing it draws.", true;
    "batch --ops <json|@file|-> | --commands <json|lines|@file|-> --label --keep-existing", "Apply several ops, or several commands, as one change: all or none, one undo step. --ops takes the JSON array inline, @path to read a file, or - (also @-) to read stdin, with no length limit; --keep-existing skips adds of glyphs already there (reported as kept). --commands takes commands as typed after `loveletter`: a JSON array of argument lists, or one command a line. It runs them in one session, where every style opens once and saves once. Each command is worked out from the font as the commands before it left it, and it may give its own --in-style and --only. The commands that edit glyphs run there, and `batch --ops`, and those that edit kerning pairs, the voice, groups and notes (`kern set`, `kern auto`, `kern voice set`, `group set`, `note add` and the like); any other is refused before anything runs, each with why (`details.reasons`). The reply gives each command's own reply under `commands`, and each style's history entry under `styles`; undoing the first entry undoes the batch in every style.", true;
    "glyph set-skeleton <name> --strokes <json>", "Replace the skeleton strokes; promotes to designed. Each stroke is `{\"id\", \"role\", \"skeleton\"}` with an optional `start` and `end`: `role` is a Latin role (stem, bowl, arm, hairline, crossbar, join) or a Han kind (heng, shu, pie, na, dian, ti, zhe, gou, or its character 横 竖 撇 捺 点 提 折 钩); `skeleton` is an SVG path (M, L, C, Z) or a shorthand such as `arc(cx,cy,rx,ry,from,to)`; `start` and `end` are a terminal, `{\"kind\":\"round\"}`, `butt`, `square`, `flat` (with an optional `angle_deg`, level by default), `ball` (`scale`), `serif`, `bracketed_serif`, `wedge_serif` and `beak` (`reach`, `depth`) or `flare` (`scale`, `length`). The glyph's parts stay under the strokes (a drawing is strokes plus parts): the reply names them as `kept_parts`, and `glyph remove-part` or `glyph set-components` drops them. In a family, the styles that took the strokes drop the parts in the same change, except a style that places them its own way: it keeps them, under `kept`. A part of another glyph that this glyph places squeezed keeps the box that it filled when this glyph is drawn again (see `glyph set-components`).", true;
    "glyph set-pen-scale <name> --scale <k> [--at-most]", "The share of its style's pen the glyph is drawn with while it follows that pen: 0.8 lighter, 1.2 heavier, 1 the whole pen. What `font even` sets across a Han set, and what a `too_dense` or `too_light` remark asks for. With --at-most the share is the most the glyph may be drawn at (`pen_scale_at_most` in `glyph show`): `font even` may lower it but never raises it, and lists the glyphs it kept there under `held_at_most`. Without the flag the mark is cleared. One undo step.", true;
    "glyph set-apex <name> --kind <round|flat|pointed|pen|style>", "Draw this glyph's apexes (where a stroke turns back sharply, as in A, V and M, or two strokes' ends meet at a point, as in a д drawn as two legs) its own way, whatever the style's `apex` rule says: round, flat or pointed with the legs at full weight up to it, `pen` as the pen draws it, `style` to follow the style's rule again (`apex` in `glyph show`, null when it follows). The skeleton is not redrawn. Kept in this style; one undo step. What a `junction_bump` or `junction_notch` at an apex names for the one glyph.", true;
    "glyph set-pen <name> --pen <json>", "Give the glyph a pen of its own (any pen `font set-style` takes, a pointed one with its hairline and shade included); promotes to designed. Reaches the family's other styles that follow this one's pen, scaled to the weight each draws the glyph at.", true;
    "glyph set-end <name> --stroke <id> --at <start|end> --kind <kind> | --terminal <json>", "Set how one stroke end is drawn; plain leaves it to the font's serif rule, and bare keeps it without a serif. One undo step.", true;
    "glyph set-role <name> --stroke <id> --role <role>", "Say what one stroke is: a Latin role (stem bowl arm hairline crossbar, or flourish for a decorative stroke, by which a joined letter is never entered or left) or a Han kind (heng 横 shu 竖 pie 撇 na 捺 dian 点 ti 提 zhe 折 gou 钩) drawn with the kind's shape; its own width and ends stay. One undo step.", true;
    "glyph set-width <name> --stroke <id> --width <json>", "Set the width of one stroke: `{\"kind\":\"uniform\"}`, keyframes along it (`{\"kind\":\"keyframes\",\"keys\":[[0,0.8],[1,1]]}`), or a pipeline whose steps make one drawing right in every weight (`{\"kind\":\"pipeline\",\"keys\":[…],\"steps\":[{\"rule\":\"bowl\"}]}`). A step is `times` (a constant), `rule` (bowl, bar, arch, capital_bar, round, capital, diagonal, figure: what text faces do), `of` (a function of the style's weight, slant or contrast, as points), `at_least` or `at_most`. One undo step.", true;
    "glyph clear-pen <name>", "Clear the glyph's own pen; it follows the font style again and keeps its status.", true;
    "glyph join <name> <on|off|auto>", "Whether a letter joins the next one: on joins whenever its last stroke can reach the join, off sets it apart, auto lets its shape decide (a capital joins when its way out meets the next letter cleanly). In a joined font the joins are drawn again; one undo step. In a family, every style sets the letter the same way and draws its forms from its own letter, unless --only.", true;
    "glyph set-advance <name> --advance", "Set the advance width.", true;
    "glyph set-sidebearings <name> --left --right", "Set the white beside the ink; the drawing slides and the advance follows.", true;
    "glyph transform <name> --scale-x <k> --scale-y <k> --about left|centre", "Scale a glyph's drawing across and up (0.9 makes it a tenth narrower): the skeleton of its strokes, its parts and its anchors, and the places of its shapes and marks, which keep their size as the pen keeps its width; a baked glyph's outline. --about left (the default) scales about the left edge of the ink on the baseline, --about centre about the middle of the ink. Both sidebearings stay, so the advance changes by as much as the ink's width (in a monospace font the advance is the cell and the ink keeps its centre). In a family, each style whose strokes follow the family scales its own drawing and keeps its own sidebearings; a style that draws the glyph its own way keeps it, and the next step says so. A character composed from its structure is refused (scale one of its parts instead). Replies with the glyph and `transformed`: the advance and the width of the ink before and after, and the sidebearings kept. One undo step.", true;
    "glyph flourish <name>... --all-capitals --kind canopy|undersweep|bar --reach <k> --remove", "Give glyphs a flourish from a short description, sized from each glyph's own skeleton and the font's lines. A canopy (`--kind canopy`) is a new stroke that curls at the left of a capital and sweeps over the letters after it; it ends rising, so a pointed pen ends it as a hairline. An under-sweep (`undersweep`) widens the turn of a descender (g, j, y) into a loop under the letter before. A longer bar (`bar`) makes a crossbar with free ends (t) reach a little past the letters beside it. Without --kind each glyph takes the kind that fits it: a capital a canopy, a letter with a turn under the baseline an under-sweep, a letter with a free crossbar a longer bar. --reach scales how far the flourish runs (0.25 to 2; 1 when left out). --all-capitals adds every capital that is drawn with strokes of its own to the glyphs named. --remove takes the flourish off again (only the kind that --kind names). A canopy is a stroke with the role `flourish`: in a joined font the pen never enters or leaves a letter by such a stroke, so the letter joins as it did, and `check` lets a flourished letter rise above the ascender. One undo step for the whole run; a second run with the same arguments changes nothing. Replies `flourished` or `removed` (each glyph with the kind and the stroke), `unchanged`, and `skipped` with a reason and a next step (a letter with no turn to widen; q, which would read as g).", true;
    "font add-template <name>", "Seed another template's glyphs into the font, one undo step: a code point the font already draws is left out (`skipped`), in a monospace font each added glyph is fitted to the cell, and in a Han font the glyphs are drawn into the em box (`fitted_to_lines`).", true;
    "font link-lookalikes", "Link every look-alike (Cyrillic о, Greek Α…) drawn like its Latin letter, or still a placeholder: it takes the letter as a part and follows every change to it, keeping its own code point and kerning. One undo step; lists those linked, already linked, and drawn differently (left alone).", true;
    "font add-ligatures --ligatures <json>", "Add ligatures: name, the glyphs each replaces, a kind (liga|calt|whole_word) and a skeleton.", true;
    "font add-code-ligatures", "Add the standard coding ligatures (-> <- => <-> <=> == === != !== <= >= |> <| || // /// <!-- &&) and the pieces of runs of - and = of any length (---->, <==, <-->), drawn from the font's own strokes. Each keeps the monospace grid: its first glyph carries the ink at one cell's advance and the rest become empty spacers, and `calt` leaves them out of longer runs. Needs a monospace font. Lists what was added, replaced and skipped (with why); one undo step.", true;
    "glyph new --code-ligature-of <a,b,…> [name]", "Add one coding ligature of those glyphs, drawn across their cells from the font's own strokes and kept on the monospace grid (named a_b.code unless a name is given); adds the spacer it needs. Needs a monospace font.", true;
    "font compose --ids-file <path> --redraw", "Compose Han characters from a structure file, one line per character: `U+6D77<TAB>海<TAB>⿰氵每` (the character column may be left out; `#` and `;` start a comment; a line whose structure is the character itself is atomic and left alone). Each is composed as `glyph compose` does, in file order, so a part composed earlier serves the characters after it; a character not in the font is added with its code point. `font compose --han` takes the structures the tool ships instead. Replies a row per line (`characters`, each as `schema`'s `composition`) and the counts: composed, unchanged, missing_parts, drawn_by_hand (left alone unless --redraw), atomic, no_structure (with --han: the built-in table has no structure for the character), added. One undo step for everything composed; a second run changes nothing.", true;
    "font compose --han [chars|n|all] --redraw", "Compose Han characters from the structures the tool ships: Henry Chan's ideographic description sequences (hfhchan/ids, MIT License), for China's 8,105, their traditional forms, Japan's 常用漢字 and 人名用漢字, Korea's 교육용 기초 한자 and the parts they are built from, in every block (䏝 is in Extension A, 𬉼 in Extension E). Give the characters (`海品林`), a number: that many of the ideographs the font lacks, in the order of the list `font coverage` judges it on (its saved list, or its writing's), or `all` — or give no value — for every character the sequences decompose, in parts-before-users order. With --missing (and --block <range>, U+4E00..U+9FFF by default), every character of the block the font lacks, parts first: a part the font lacks is drawn from one it draws that looks like it (戶 from 户, ⻀ from 艹, 氺 from 水: `stand_ins`); a part nothing looks like is listed in `to_draw` with how many characters wait on it, and --placeholders adds each as a placeholder cross so those compose too; `undecomposable` lists the characters the sequences leave whole, and `no_structure` those the built-in table has no structure for. --dry-run shows all of it first. Before each character come the parts of it the font lacks that are composed in turn, so a set composes from its parts up; a character the sequences leave whole (一 王 革) is atomic and left to draw. A character the built-in table has no structure for is `no_structure`, not atomic: Henry Chan's release gives 乱 a part that Unicode cannot encode. The hint says how to compose it from a structure of your own. Replies as --ids-file does, with `source` and `asked`; the hint names the parts to draw. One undo step; a second run changes nothing.", true;
    "font compose --hangul <common|all|old> --redraw", "Compose Hangul syllables from their jamo by Unicode's own rule (한 is ᄒ ᅡ ᆫ): `common` (the default) the 2,350 of KS X 1001 that Korean text uses, `all` every one of the 11,172, `old` the old-Hangul blocks — every leading consonant of Hangul Jamo Extended-A with every vowel of Hangul Jamo Extended-B, each a glyph named for its jamo (old Hangul has no precomposed syllable to name it after). Each syllable takes one of six layouts from its vowel and final (beside a vertical vowel, above a horizontal one, in the corner of a mixed one; each with or without a final) and each jamo is placed as a live part drawn from its skeleton with the syllable's pen: the vowel as wide or tall as its drawing asks, the initial in what the vowel leaves, the final at the foot. A slot takes a form drawn for the layout (`uni1100.beside_final`, `uni1100.beside`, a vowel's `.final`) where the font has one, else the jamo squeezed. The syllable remembers its jamo (`structure`), so editing a jamo lays every syllable with it out again in the same change; a hand edit makes the syllable yours (left alone unless --redraw). A syllable not in the font is added with its code point. Replies the counts (composed, unchanged, missing_parts, drawn_by_hand, added), `layouts` (syllables per layout), `forms` (forms taken), `missing` (jamo the font lacks, each with how to add it), `left` (rows of syllables not composed, each as `schema`'s `hangul_syllable`), `example` (한's row) and `seconds`. One undo step; a second run changes nothing.", true;
    "font add-ligatures --compose <letter>", "Compose the ligatures a letter starts (f: fi fl ff ffi ffl ft fb fh fk fj) from the font's own letters, as one undo step; they are composed again whenever one of those letters changes, and a hand edit keeps them as edited. Lists what was composed, replaced and skipped (with why).", true;
    "font suggest --apply", "Propose a style from the brief and classification, with reasons, and the metrics its pen needs; apply it in one step.", true;
    "font suggest --vocabulary", "The brief words the suggestion engine knows: each word's axis, direction, move and the reason it prints. Needs no font.", false;
    "prompt", "The briefing an agent reads before editing: model, loop, this font's state, suggested style. Without --font, the briefing for starting one: how the tool works, the templates per script and `font new`.", false;
    "font space --tightness [glyphs...]", "Space glyphs from their shapes, one rule for the font, one undo step; placeholders stay, and ideographs and the marks of Han text stand on the em (`full_width`).", true;
    "font space --from-words --words-file <path>", "Settle every glyph's sidebearings from the words people read: the frequent pairs decide, one undo step.", true;
    "kern auto --tightness --pairs <text> --words --words-file <path> --like <ttf> --face", "Kern pairs from their shapes in the font's voice, one undo step; --words keeps only the pairs words hold; --like kerns in a reference font's voice. Han is set solid: its ideographs and marks are left out (`left_out`).", true;
    "kern auto --vertical", "Kern a column: every pair vertical text sets (a kana above or below a kana, a kana beside a mark of punctuation; never an ideograph, never two marks), top to bottom, by the kerning measure turned a quarter: the white between the foot of the ink above and the top of the ink below, read row by row across the column through the same cone and to the same depth, seen the same way, measured in the cells proportional setting gives them (the font's own, or the rule's), against the white two flat stems spaced by the style's rule show; a pair that shows more is closed by half the difference, never nearer anywhere than half that white. Replaces the table the last run left, keeping the pairs kerned by hand (`kept`), one undo step; refused in a font not set vertically. From then on the table follows the drawings: an edit that redraws a glyph a column holds measures its pairs again in the same change. Built as `vkrn` (with classes where pairs share values), the kern on the upper glyph's advance down the column, which a text engine applies with kerning on (`shape --vertical --features vkrn`, or `vpal,vkrn` for the proportional column it was measured in); `layout --vertical` and `render text --vertical` set it, their `layout_sha` reading the kerns in and `vertical_pairs` counting the kerned pairs. `font vertical off` takes it away. Replies the glyphs paired, the pairs measured and kerned, set and removed, the target white and the strongest pairs.", true;
    "kern voice show", "The voice `kern auto` kerns in, where it comes from, the share each kind of pair is kerned by, and the votes of a `kern auto` just undone.", false;
    "kern voice set --capitals --capital-lower --lowercase --lower-capital --punctuation", "Set the kerning voice by hand: the share of the measure's own each kind of pair is kerned by; 1 is the measure's own, 0 leaves that kind alone.", true;
    "kern voice fit --like <ttf> --face", "Fit the voice from the font's hand pairs and the kerns a `kern auto` just undone took back, or from a reference font's kerning on its own shapes; says how far the fit stays from them.", true;
    "kern voice reset", "Back to the measure's own voice.", true;
    "kern reference", "The default voice from the reference fonts installed on the machine: each text face that proved it spaced the script by hand votes with its own voice, weighted by likeness (serif with serif), and the per-kind median is the default voice. Changes nothing; --set (under `kern reference show`) keeps it.", false;
    "kern reference show --set --fonts <path>", "Read the installed reference fonts (or the files and folders named by --fonts), fit each one's voice to its own kerning on the font's shapes, and report which vote and why, with the per-kind median voice; --set keeps that voice on the font as one undo step. Changes nothing unless --set.", false;
    "kern reference mark <font> good|bad|clear --note <text>", "Mark a reference good or bad by eye (named by its font file, as `kern reference` lists it): a bad mark keeps it from voting on the default voice, a good mark lets it vote even where the filter would have left it out; clear takes the mark away. Replies with every mark.", true;
    "kern reference marks --clear", "List the references marked good or bad, with who made the mark and whether the marked file has since changed; --clear takes every mark away as one undo step.", true;
    "glyph set-unicodes <name> --unicode", "Set the code points.", true;
    "glyph set-anchors <name> --anchors <json>", "Set anchors.", true;
    "glyph alternate <name> --of <base> --feature salt|ss01…ss20|swsh|init|fina|case|zero|numr|dnom|sups|subs|tnum|pnum|smcp|c2sc|locl --name <set name> --language <BGR|SRB|TRK…>", "Make the glyph an alternate of the base under a feature: most replace the base wherever the feature is on, init and fina only at a word's start or end, locl in text of --language; --name names a stylistic set for apps' menus. Every accented letter built on the base gets a matching alternate built on this one (Uacute.salt for U.salt). One undo step.", true;
    "glyph alternate <name> --remove", "Make the glyph an ordinary glyph again; the accented alternates made with it go too. One undo step.", true;
    "glyph set-locale-form <name> --of <base> --locale <ja|zh-Hant|zh-HK|ko|zh-Hans|bg|tr…>", "Make the glyph a locale's form of the base (the Japanese 直 beside the Simplified one): text tagged with that locale takes it, under `locl` in the built font and in `layout`, `shape` and `render text --language`. The locale is a BCP 47 tag or its OpenType tag (JAN, ZHT, ZHH, KOR, ZHS…); `font locales` lists them. Refused in plain words when the glyph would be its own base, the base is itself a form, or the locale is unknown. One undo step.", true;
    "glyph set-locale-form <name> --remove", "Make the glyph an ordinary glyph again. One undo step.", true;
    "glyph set-ligature <name> --of a,b --calt --whole-word", "Make the glyph a ligature of those glyphs; no list clears it. --whole-word substitutes only where they stand as a word by themselves.", true;
    "glyph set-components <name> --components <json>", "Build the glyph from other glyphs, each placed by a transform; none clears it. A part squeezed, turned or mirrored is drawn from its skeleton with the glyph's pen, at the font's weight; `parts` in the reply says how each is drawn.", true;
    "glyph compose <name> --ids <sequence> --redraw | <name>... | --all | --stale | --operator <ops>", "Compose a Han character from its structure, an ideographic description sequence (⿰氵每 for 海; ⿰ ⿱ ⿲ ⿳ ⿴ ⿵ ⿶ ⿷ ⿸ ⿹ ⿺ ⿻, nested as ⿱口⿰口口): each part is laid out for the glyph's pen and em (side by side and stacked by its width and density, the gaps a pen apart; a fully enclosed character six per cent smaller; every part's ink centred in its slot) and placed as a live part drawn with the glyph's pen. A slot takes the font's position form of the part (`glyph position-form`, a glyph named `<base>.left`, or a form Unicode encodes such as 氵 for 水), else the base squeezed, which `notes` says. The structure is kept (`structure` in `glyph show`), so the character is composed again whenever a part, its pen or its em changes; a hand edit forgets it. A glyph not in the font is added with its code point. Replies the row (`status`: composed, unchanged, missing_parts with each part and how to add it, drawn_by_hand unless --redraw) and the op's reply. One undo step; the same structure again changes nothing. `schema` describes the row under `composition`. Without --ids, each named character is laid out again from the structure it keeps (a glyph that keeps none is refused, with how to give it one); --all takes every composed character instead, --stale only those an older layout rule laid out (each keeps the version of the rule that laid it out, `layout_engine` in `glyph show`; `font review` counts them as `layout_stale`), and --operator ⿱⿳ (or names, `above_to_below`) only those whose structure uses one of the operators at any depth; the three combine, and --stale and --operator also narrow names. A glyph drawn by hand keeps no structure and is never touched. The layouts are worked out side by side, and every change is one undo step. Replies `chosen`, `composed` (parts moved), `unchanged` (of which `version_updated` only had the rule's version recorded), a `sample` of up to 20 composed, `left` (each not laid out, with why and a hint), `changed` and `next_step`; `schema` describes it under `compose_again`.", true;
    "glyph compose-from-letter <name> --from <name> [--mirror --open-bowl --close-bowl --add-bar --bar-at <y> --lengthen-tail <n>] --redraw", "Build a glyph from another letter's own strokes with mechanical tweaks instead of tracing a drawing: mirror (b → d), open a bowl (o → c), close a bowl (c → o), add a bar (l → t), lengthen a tail (p's descender), applied in that order. A glyph not in the font is added with the source's advance; an existing glyph keeps its code points and advance; a glyph drawn by hand is left alone unless --redraw. One undo step. `schema` describes the reply under `compose_from_letter`.", true;
    "glyph redraw-ligature <name> | --all", "Draw a ligature again from its letters as they are now, the way it was drawn (side by side as `glyph new --ligature-of` draws, or with the hook run in as `font add-ligatures --compose` draws), keeping its name, code points, kind and anchors; it then follows its letters until a hand edit makes it its own. --all draws every ligature of letters again as one undo step. Replies `redrawn`, `unchanged` (already so drawn), `kept` (could not be drawn, with why) and the next step. A ligature edited by hand remembers its letters as they stood (`ligature_by_hand` in `glyph show`), and `glyph review` names it stale (`ligature_stale`) only for a letter drawn again after that, saying which; the redraw takes the mark away with the edit.", true;
"glyph draw-left-form <part>...", "Draw the left form of each part (a glyph name, or the character itself) from its own strokes, the way a Han face reduces a part on the left of a character (言 becomes the 言 of 語): narrowed by how many stems a line across it meets, set the full height of the face, a free bottom bar turned into a rising tick (the floor of a box, as in 目, stays a bar) and its right-falling stroke into a dot. It is named `<part>.left`, becomes the part's left form, and every character composed with the part on its left is composed again in the same change. A part with a left form already is refused, naming the form. Replies with each `form` and what it is `of`; one undo step.", true;
"glyph draw-wide-form <part>...", "Draw the wide form of each part (a glyph name, or the character itself) from its own strokes, for the top and the bottom of a stacked character (大 in 奈, 目 in 督): set across the full width of the face and flattened to a band as tall as its bars need. It is named `<part>.wide`, becomes the part's form for the top (the bottom takes it by that name), and every character composed with the part in a stack is composed again in the same change. A part with a form for the top already is refused, naming the form. Replies with each `form` and what it is `of`; one undo step.", true;
        "glyph position-form <name> --of <glyph> --position <left|right|top|bottom|middle|outer|inner> | --clear", "Say which position form of another glyph this one is (氵 is the left form of 水, `uni6C35 --of uni6C34 --position left`): composition takes it for that slot instead of squeezing the base, and every character composed with that base there is composed again in the same change. The forms Unicode encodes (CJK Radicals Supplement, Kangxi Radicals) are known already. --clear makes it no glyph's form; a glyph named `<base>.<slot>` (`uni4E8D.right`) stays the form by its name, and the reply's `note` says so. One undo step.", true;
    "glyph place-mark <name> <mark> --at x,y --scale --rotate", "Place a mark in the glyph by reference: its origin at x,y, scaled and turned about it. Changing the mark changes every glyph that places it.", true;
    "glyph remove-mark <name> <mark> --at x,y", "Take a mark out of the glyph: every placement, or with --at only the nearest one.", true;
    "glyph link <name> --to <source>", "Draw the glyph as another glyph placed whole (a look-alike): its strokes give way, its code point and kerning stay, and it follows every change to the source. One undo step.", true;
    "glyph detach <name> --part <part>", "Copy the glyph's parts (or only --part) into it as its own strokes, to draw it its own way; marks stay placed. One undo step.", true;
    "glyph add-part <name> <part> --at x,y --scale --rotate", "Place another glyph in this one as a part, beside its own strokes; a change to the part reaches it. Scaled or turned, its skeleton is drawn with the glyph's pen, so its strokes keep the font's weight; `parts` in the reply says how each is drawn. One undo step.", true;
    "glyph remove-part <name> <part>", "Take every placement of a part out of the glyph. One undo step.", true;
    "glyph add-shape <name> --shape <json>", "Add a shape drawn exactly from its numbers: circle, ellipse, arc, drop (a true circle and two tangent flanks) or flame.", true;
    "glyph set-shapes <name> --shapes <json>", "Replace the glyph's shapes; [] clears them.", true;
    "glyph set-shaping <name> --shaping <json> | --none", "Say which contextual form of a joining letter the glyph is; --none clears it.", true;
    "glyph set-reordering <name> --reordering <json> | --none", "Say which form of a reordered cluster the glyph is (a conjunct, a reduced form in a position, or the reph); --none clears it.", true;
    "glyph set-layers <name> --layers <json>", "Set the glyph's colour layers (painted over its outline); empty is monochrome.", true;
    "glyph import-svg <name> <file.svg> --unicode --advance", "Import an SVG's paths and fills as colour layers (flat fills only).", true;
    "glyph autotrace <name> <file.png> --unicode --advance", "Trace a raster image into a vector outline.", true;
    "glyph set-background <name> [<file.png>]", "Set the reference image behind the glyph for tracing; no file clears it.", true;
    "glyph set-foreground <name> [<file.svg>]", "Set the reference outline (an SVG from another font) under the glyph's drawing; no file clears it.", true;
    "glyph curve <name> --handle <id> [--line]", "Turn the segment ending at a handle into a curve, or --line to flatten it back.", true;
    "glyph move-handle <name> --handle <id> --dx <units> --dy <units> [--alone]", "Move one point of the skeleton by a distance in font units, as a drag in the editor does. In a glyph whose outline is the source (`glyph bake`), the point is a point of the outline. An on-curve point takes the control points beside it along, so the curve keeps its shape; --alone moves only the named point. Handles are named as `glyph show` lists them (handle-stem-1). One undo step.", true;
    "glyph add-stroke <name> --id <id> --role <role> [--skeleton <path>]", "Add a stroke to the skeleton; without a path, a stem at the centre to drag into shape.", true;
    "glyph delete-stroke <name> --stroke <id>", "Remove one stroke from the skeleton; the outline re-derives without it.", true;
    "glyph context <name> --with <letters> --out <png>", "The glyph set between context letters, `_` standing for it (o_e), as the editor shows it: real layout, joined forms where the font joins; `before` and `after` are how far the letters reach on either side. Without --with, the context the editor remembers for the font, else n_n, о_о, H_H or О_О.", false;
    "glyph plugs <name>", "In a joined font, where the letter plugs into its neighbours (the join style's heights and angles at its edges) and which of its ends sits on a plug.", false;
    "glyph plug <name> --handle <id> --height low|high", "Put the letter's first start or last end on a plug, its control turned to the plug's angle, as the editors snap it. One undo step.", true;
    "glyph add-point <name> --handle <id>", "Split the segment ending at an on-curve handle at its middle; a curve keeps its shape. The reply names the new handle.", true;
    "glyph aperture <name>... --by <x-heights>", "Open (positive) or close (negative) the mouth of c, e, a, s and their kin by an amount in x-heights: the terminals follow their own curve until the measured aperture has moved that far. One undo step; the reply gives each glyph's aperture before and after, and which glyphs were skipped and why.", true;
    "glyph delete-point <name> --handle <id>", "Remove an on-curve point, joining its neighbours with a line; a ring keeps three points, a stroke two.", true;
    "shape <text> --features <tags> --language <tag>", "Build the font and shape a line with it: glyph ids, advances and offsets after kerning and ligatures; --features switches OpenType features on (ss01,swsh), --language tags the text (BGR, TRK) so its own forms apply.", false;
    "shape <text> --vertical", "Build the font and shape a column with it, top to bottom: the vertical forms (`vert`) stand in and each glyph's y_advance is its vertical advance from `vmtx`, as a text engine sets vertical text; `length` is how far the column runs.", false;
    "glyph copy <name> --from <font> --as <new-name>", "Borrow a whole glyph from another loveletter font (strokes, shapes, anchors, colour layers, parts and marks), each zone (descender, x-height, cap height, ascender) fitted to this font's lines and drawn with this font's pen. A part or mark this font has is placed from this font; one it lacks comes along too. The reply lists `brought_along` and `placed_from_this_font`; one undo step.", true;
    "glyph override add <name> --at <x,y | stroke@t:side> --by <dx,dy> --handle <in|out> --id <n>", "Move one point of the drawn outline (or one of its handles) and keep the move on top of the drawing: an outline override. It is anchored to the stroke that draws the point (stroke, how far along, how far across) and measured in pen widths, so every later drawing, in every style, moves the same point, and the glyph still follows its pen, weight and family. --at takes the point as `glyph show` lists it, or a place on a stroke (`stem@0.5:left`, `stem@end`). A point that an override already moves takes the move on top; --id changes an override (--at anchors it again). The reply gives `added` {id, changed, point, moved_to} and every override as it stands (`override_state` in the schema). One undo step.", true;
    "glyph override list <name> --points", "The glyph's outline overrides as they stand in this style: each one's anchor, its move in units, the point it moves now and how far that point lies from the anchor's place (`off_by`), and `stale` with the reason when it moves nothing (`override_state` in the schema). --points also gives `points`: every on-curve point of the drawn outline, contour by contour in the order the outline runs, with where it stands, its handles, the anchor that an override of it takes and the overrides that move it (`outline_point` in the schema), as the editor shows them.", false;
    "glyph override clear <name> --id <n,...>", "Take outline overrides away: those named by --id, or all of them. The glyph is drawn as its strokes draw it there again. One undo step.", true;
    "glyph override absorb <name> --tolerance <units>", "Take the glyph's outline overrides into its skeleton: move the skeleton near each override so that the strokes alone draw what the overrides draw, and keep as overrides only what the skeleton cannot draw, anchored again on the moved strokes. The drawing stays within --tolerance units (default 1) of what it was. The reply gives `absorbed` (`override_absorbed` in the schema): the largest distance that remains, with and without the overrides left, the overrides taken in and those left with their moves, and the strokes moved. It refuses when the skeleton can take in nothing. One undo step; each of the family's other styles takes the new skeleton and anchors its own overrides again on it.", true;
    "glyph bake <name>", "Freeze the outline as the truth; strokes stop driving it.", true;
    "glyph unbake <name>", "Let strokes drive the outline again.", true;
    "glyph extract-strokes <name> --keep-reference", "Recover strokes from a baked outline and let them drive it again, with a fidelity number and the strokes whose width is off the pen; --keep-reference keeps the outline as the foreground reference to compare against.", true;
    "glyph extract-strokes --all --keep-reference", "Recover strokes from every baked glyph as one undo step: a fidelity per glyph, and which glyphs were skipped and why.", true;
    "glyph fit-skeleton <name> --tolerance <units>", "Draw a baked or imported outline from strokes again: find the skeleton whose drawing comes closest to the outline, starting from the skeleton that the glyph kept or from the outline's medial axis, and add the fewest outline overrides that bring the drawing within --tolerance units (default 1) of the outline. The reply gives `fitted` (`skeleton_fitted` in the schema): the distance before the fit, after it without overrides and with them, the overrides added and the strokes moved. It refuses, and the glyph stays baked, when no skeleton comes that close. One undo step.", true;
    "glyph set-outline <name> --outline <json>", "Replace the outline of a baked glyph.", true;
    "glyph restore --glyph <json>", "Put whole glyphs into the font, as `glyph show` prints them (one, several or --all): one undo step.", true;
    "kern set <left> <right> <value>", "Set a kerning pair by hand; pairs of the same kind it says should move become notes.", true;
    "kern get <left> <right>", "Read a kerning pair: its own value, whether by hand, and what text shows for it through its classes.", false;
    "kern set <above> <below> <value> --vertical", "Kern a column pair by hand: the glyph above and the one below (glyph names or characters; the column's vertical forms stand in), the kern on the upper glyph's advance down the column. `kern auto --vertical` keeps it, and an edit that re-measures the column leaves it. Refused in a font not set vertically. One undo step.", true;
    "kern get <above> <below> --vertical", "Read a column pair: its value, what a column sets (`effective`) and whether it was kerned by hand.", false;
    "kern list --vertical", "Every column pair, the glyph above first, with whether it was kerned by hand; `follows` says whether the table follows the drawings (once `kern auto --vertical` kerned the column, an edit that redraws a glyph a column holds measures its pairs again in the same change).", false;
    "kern delete <above> <below> --vertical", "Clear a column pair: one kerned by hand goes back to the measure (`cleared`: handed_back); one the measure kerned stays at 0 by hand (`held_at_zero`), which the measure keeps, and clearing it again hands it back. One undo step.", true;
    "kern explain <left> <right>", "Why a pair is kerned as it is: what the measure went through (slack, what the white asks, the near point and the open part, the white as a depth-limited area, pull, share, clearance, smallest kern kept), what decided its kern, what the font holds for it and whether they agree; and, for a capital whose arm passes its advance toward the other glyph (Г before Р), that the shape and not the kern is the problem, with the sidebearing that mends it (`overhang`). Changes nothing.", false;
    "kern try <left> <right> --values <v,v,…> --size <px> --out <png>", "Try kerns on a pair before setting one: the pair drawn at each value side by side in one picture (`.loveletter/kern-try/<left>-<right>.png`, or --out), each captioned with its value and read by the measure (the near point against its floor, the open part against the stems' white, the depth-limited area, whether ink crowds or touches, its layout_sha). Sides are glyph names or characters; without --values, five steps of 10 around what text shows. Nothing is written to the font.", false;
    "kern compare --pairs <text> --with <paths…> --system --max <n>", "Read the pairs of a text against reference fonts the way the owner reads them: each pair's white at its 10th, 25th, 50th and 75th percentile over the height, over the white between two of the font's own stems (Н·Н, n·n), in this font and at the references' weighted median (each read at its own kern over its own stems); and `meets_median`, the kern that brings this font's pair to that median without the near point closing past its floor. --with names font files or folders, --system the installed fonts; the references are filtered and weighed as `kern reference` does, and at most --max of them vote (24 by default), the most alike first: a font that cannot draw the pairs' scripts, a colour or CJK face, or one its name puts out is left unread, so the installed fonts take seconds. Changes nothing.", false;
    "kern check --top <n>", "The Kerning Check: the pairs worth a look, most telling first (how often text sets them × how hard the measure pulls), each with what text shows now, what the measure gives, proof words and the sides an answer is set on; answer with `kern set`. Changes nothing.", false;
    "kern list", "List kerning pairs.", false;
    "kern delete <left> <right>", "Clear a kerning pair: a hand pair loses its value; a pair the measure kerned stays at 0 by hand, a vote `kern auto` keeps and `kern voice fit` reads.", true;
    "kern marks --teach", "Every pair kerned by hand, with who kerned it (a person's surface or an agent's name), what it had before, and whether the voice learns from it: the person's own corrections teach it with no mark to press, an agent's are kept apart until the person marks them good; --teach marks every agent's pair good in one undo step (the person only).", true;
    "kern mark <left> <right> good|clear", "Mark a pair's kern good: right as it stands and the person's own, so the voice learns from it (an agent's pair is kept apart until then; a pair the measure kerned is kept at its value by hand); clear takes a good mark on an agent's pair back. The person only.", true;
    "kern delete --colliding", "Hand every pair set by hand whose kern is tighter than this style's ink allows (as `kern check` lists them under `collisions`; a copied style keeps its hand pairs) back to the measure, in one undo step.", true;
    "group set <name> <members...>", "Set a group's members; no members deletes it.", true;
    "group list", "List groups.", false;
    "note add --glyph <name> --region <x,y,w,h> --handle <id> --text-run <text> --text <text>", "Pin a note to a glyph, a region or a handle of it, or a run of text: what should change. One undo step.", true;
    "note list --open --glyph", "List notes, oldest first: read the open ones before changing the font.", false;
    "note show <id>", "Show one note.", false;
    "note resolve <id> --by <history-id> --text", "Mark a note resolved by the history entry that answered it.", true;
    "note reopen <id>", "Open a resolved note again.", true;
    "note delete <id>", "Delete a note; undo brings it back.", true;
    "print printers", "The printers that CUPS knows (`lpstat`), each with `default` set on the default one, its `description`, its `status` (idle, printing or stopped, from `lpstat -l -p`) and the `alerts` that keep a job from printing, each with what it `says` in plain words (out of paper, a paper jam, out of toner or ink, a door open, offline), and the next step, which names a printer in trouble; with no printer set up, an empty list and where to add one. Fails in plain words when CUPS is not installed or not running.", false;
    "print phrases --set <phrase>... | --clear", "The font's own phrases for the sample page (`own`), and what the page sets: `lines` (the phrases in lines) and `columns` (in columns, for --vertical), each phrase with its `script` when built in and the characters that the font does not draw yet (`missing`, shown on the page as empty boxes). Without phrases of its own, the page sets a built-in phrase per script that the font draws at least half the letters of (a pangram or classic text: Latin, Latin capitals, Greek, Cyrillic, Armenian, Hebrew, Arabic, Devanagari, Thai, hiragana, katakana, Hangul, Han, and the figures); in columns, those of Han, kana and Hangul, or, when the font draws none of these, the others with a `note` that says so. --set keeps the phrases given (one argument each, one line of up to 400 characters, up to 40) with the font and its family, as one undo step; --clear forgets them.", true;
    "print sample --styles <name,name…> --pages <1|1-3|1,4> --sizes <pt,pt…> --paper a4|letter --vertical --out <file.png|folder> --printer [<name>]", "Set the sample page of every style of the family (--styles: the styles named, in any case; --in-style: that one alone): the font's name as a heading, then every phrase (`print phrases`) at each size in points (default 72, 48, 36, 24, 18, 14, 12, 10, 9), each size captioned in the margin, the lines wrapped to the paper (A4 unless --paper letter) and running on to more pages as needed, each page numbered at its foot. --pages keeps only those pages of each style, counted from 1 within the style (`--styles Regular --pages 1` is Regular's first page); a style that the family lacks, or a page past a style's last, is refused with the styles or the number of pages. --vertical sets the phrases in columns, top to bottom and right to left, with the vertical forms on, each size a group of columns captioned above. The pages are greyscale PNGs at 300 dpi, exactly the paper's size, written to the font's `.loveletter/sample/` (the last sample only), or to --out: a .png file (numbered `-1`, `-2`… for several pages) or a folder. Replies with each page (`path`, `style`, `page` of `of`, `width`, `height`, `sha256`), the `paper`, `dpi`, `sizes`, and per style the phrases set and their `missing` characters. --printer sends the pages as one job through CUPS (`lp -o ppi=300 -o media=A4`) to that printer, or to the default one when no name follows, and replies with the job and the printer's `status` and `alerts`; when the printer reports one (out of paper, say), the next step says that the job waits and why. --dry-run writes the pages and sends nothing. Changes nothing in the font.", false;
    "render glyph <name> --out --height --show --transparent --ascii --cols", "Render one glyph to PNG, or with --ascii to text: an ink grid, its counters (holes) and its stem widths.", false;
    "render text <text> --vertical --out <png> --size <px> --width <px> --line-height <em>", "Render the text as vertical text: a column from top to bottom, every glyph an em down it from the top of the em box and centred on the column's axis, the font's vertical forms (`vert`) standing in for the brackets and punctuation and its vertical kerning (`vkrn`) between the glyphs, as `layout --vertical` places them; a newline starts the next column to the left, --width (with --size) is the columns' length and --line-height the distance between columns. The reply lists each column with its layout_sha, its axis in pixels from the left (`axis_px`) and the top of its first cell in pixels from the top (`top_px`). --against and --measure read a line, not a column, and are refused.", false;
    "render rows <text> --row <source>... --out <png> --size <px> --width <px> --line-height <em> --features <tags> --language <tag>", "Set the same text in labelled rows, one per source, top to bottom in one picture, every row at --size pixels per em (48 by default) under a caption that names its source in plain words. A source is `style:<name>` (a style of the font; `style` alone is the open style), `before:<n>` (the open style as it stood n changes ago, read from the history; nothing is written), or `font:<path or name>` (another loveletter font, `font:<path>#<style>` for one of its styles; a built font file; or an installed font by name, `font:Hiragino Sans GB`, set by its own tables as a text engine sets it). Every style of the family when no --row is given. A newline starts a line in every row, and --width wraps each row at that many pixels. The reply lists each row with its source, label, kind (style, before, loveletter or built), where it was read from, its layout_sha (the digest that `render text` gives for the same line in the same font), each line's baseline in pixels, and the characters the source lacks (`missing`). The apps' Compare Text window runs this command.", false;
    "render text <text> --out --height | --size <px> --width <px> --line-height <em> --show --transparent --measure --against --features <tags> --language <tag> --kern <pairs> --ascii --cols", "Render kerned text to PNG: a newline in the text starts a line; --size sets the text size in pixels (the em, as a text engine sets it) instead of fitting a picture --height; --width wraps at that many pixels (Han and kana between any characters, spaced scripts at spaces); --line-height is baseline to baseline in ems. The reply lists each line with its width, layout_sha and baseline in pixels, and px_per_em. --measure adds the rhythm numbers; --against <ttf> sets the same line in a built font under it, each captioned; --features switches alternates on (ss01,swsh,init…), as the built font sets them; --kern \"T o=-30,A V=-60\" draws the text with those kerns tried over what the font holds, nothing written (`trial_kerns` names them).", false;
    "layout <text> --vertical", "Lay a column out, top to bottom: the vertical forms (`vert`) on, each glyph's cell an em down it from the top of the column (`y`, 0 then negative), its `vertical_advance`, and the `vertical_kern` the font's vertical kerning puts between it and the glyph above, as a text engine with kerning on sets it; `length` is how far the column runs, `vertical_pairs` how many kerned pairs it sets, and `layout_sha` reads the vertical kerns in.", false;
    "layout <text> --features <tags> --language <tag>", "Lay a line out: glyph positions, kerning, missing characters, layout_sha; --features switches alternates on, --language applies a language's own forms.", false;
    "check", "Lint the font. A joined font is also checked for what in the font itself spaces its joins: `join_kerned` (a kerning entry between a letter that leaves a join and one entered, which an engine that kerns it letter-spaces) and `join_spacing_axis` (an axis that spaces the letters).", false;
    "watch --once --timeout", "Report other processes' changes to the font as JSON lines.", false;
    "undo --id <id>... | --latest", "Undo the changes named by their history id; refuses unless they are the latest, so nobody undoes more than they meant. --latest undoes the latest change when the actor (--actor) made it, and refuses one by another actor, naming it. A `kern auto` undone right after it ran is a vote against its values, for `kern voice fit`.", true;
    "redo --id <id>...", "Redo the undone changes named by their history id; refuses unless they are the next to redo.", true;
    "history --limit --since <date> --until <date>", "List recorded changes, newest first. Each entry gives its time twice: `at`, a count of seconds since 1970, for sorting, and `when`, the same instant as a date and time with its offset from UTC (`2026-11-14T18:21:26+03:00`), in the time zone of the machine that answers. --since and --until list only the changes made in that stretch of time, both ends included. Each takes a date (`2026-11-14`: the whole day in the machine's time zone) or a date and time (`2026-11-14T18:48`, the whole minute; or with seconds and an offset, `2026-11-14T18:48:05+03:00`). The dates cut the list first, and --limit (50 unless given) then keeps the newest of what they left: `in_range` counts the changes that the dates left, and `since` and `until` show how loveletter read each date. A note's `created` has its `when` in the same way (`note list`, `note show`).", false;
    "history --compact", "Pack every change now: each is compressed into a packed file beside the history (`.loveletter/history.<n>.packed`), and the packed files are merged into one; same changes, numbers and undo. A history past 64 MB packs its older changes by itself. Replies the bytes before and after.", true;
}

pub fn run(cli: Cli) -> Result<Value> {
    FAMILY.with(|f| {
        *f.borrow_mut() = FamilyEdit {
            actor: cli.actor.clone(),
            only: cli.only,
            style_given: cli.in_style.is_some(),
            no_rekern: cli.no_rekern,
        }
    });
    match cli.command {
        Command::Version => version(),
        Command::Schema => schema(),
        Command::Font(FontCommand::New {
            dir,
            family,
            style,
            upm,
            template,
            monospace,
            proportions,
        }) => font_new(
            &dir,
            &family,
            &style,
            upm,
            &template,
            monospace,
            loveletter_font::template::FontProportions::parse(&proportions)?,
        ),
        Command::Font(FontCommand::ImportTtf {
            path,
            out,
            family,
            style,
            face,
        }) => font_import_ttf(&path, &out, family.as_deref(), style.as_deref(), face),
        Command::Font(FontCommand::Suggest {
            vocabulary: true, ..
        }) => Ok(json!({ "words": loveletter_font::suggest::VOCABULARY })),
        // Scoring reads the key and the answers, not the font.
        Command::Font(FontCommand::Reading(ReadingCommand::Score {
            dirs,
            font_answers,
            reference_answers,
        })) => to_value(&crate::reading_sheets::score(
            &crate::arguments::plain(dirs),
            &font_answers,
            &reference_answers,
        )?),
        // Reading runs the reader over the sheets and scores the answers; it
        // reads the key, not the font.
        Command::Font(FontCommand::Reading(ReadingCommand::Read {
            dir,
            reader,
            parallel,
            timeout,
            again,
            stop_when_input_closes,
        })) => to_value(&crate::run_reader::read(&crate::run_reader::ReadAsk {
            dir: &dir,
            reader: reader.as_deref(),
            parallel,
            timeout,
            again,
            stop_when_input_closes,
        })?),
        Command::Recent(RecentCommand::List) => Ok(json!({
            "fonts": loveletter_font::RecentFonts::load().fonts,
        })),
        Command::Recent(RecentCommand::Add { path }) => {
            UfoStore::open(&path)?;
            let recent = loveletter_font::RecentFonts::update(|r| r.add(&path))?;
            Ok(json!({ "fonts": recent.fonts }))
        }
        Command::Recent(RecentCommand::Clear) => {
            let recent = loveletter_font::RecentFonts::update(|r| r.clear())?;
            Ok(json!({ "fonts": recent.fonts }))
        }
        Command::Settings(SettingsCommand::Show) => Ok(settings_reply(&Settings::load())),
        Command::Settings(SettingsCommand::Set {
            setting: Setting::Language { tag },
        }) => {
            let language = match tag.trim() {
                "system" => None,
                tag => Some(Language::of_tag(tag)?),
            };
            let settings = Settings::update(|s| s.language = language)?;
            Ok(settings_reply(&settings))
        }
        Command::Settings(SettingsCommand::Set {
            setting: Setting::Reader { command },
        }) => {
            let reader = match command.trim() {
                "" => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "the reader is an empty command",
                    )
                    .with_hint(format!(
                        "Name the command that reads one sheet, such as `settings set reader 'my-reader \"{}\"'`, or `settings set reader none` to forget the reader.",
                        loveletter_process::shell::variable("LOVELETTER_SHEET")
                    )));
                }
                "none" => None,
                command => Some(command.to_owned()),
            };
            let settings = Settings::update(|s| s.reader = reader)?;
            Ok(settings_reply(&settings))
        }
        Command::Settings(SettingsCommand::Reset) => {
            let settings = Settings::default();
            settings.save()?;
            Ok(settings_reply(&settings))
        }
        Command::Boxes(cmd) => crate::boxes::boxes_command(cmd, cli.dry_run),
        Command::Print(PrintCommand::Printers) => crate::print::printers(),
        Command::Print(PrintCommand::Phrases { set, clear }) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let set = if clear {
                Some(&[][..])
            } else {
                (!set.is_empty()).then_some(&set[..])
            };
            crate::print::phrases(&mut session, set, cli.dry_run)
        }
        Command::Print(PrintCommand::Sample {
            styles,
            pages,
            sizes,
            paper,
            vertical,
            out,
            printer,
        }) => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            crate::print::sample(
                &session,
                &crate::print::SampleAsk {
                    styles: &styles,
                    pages: pages.as_deref(),
                    sizes: &sizes,
                    paper: &paper,
                    vertical,
                    out: out.as_deref(),
                    printer: printer.as_deref(),
                    only_this_style: cli.in_style.is_some(),
                    dry_run: cli.dry_run,
                },
            )
        }
        Command::Template(TemplateCommand::List) => {
            let templates: Vec<Value> = loveletter_font::template::summaries()?
                .into_iter()
                .map(|t| {
                    let mut v = to_value(&t).unwrap_or(Value::Null);
                    if let Some(digest) = template_digest(&t.name)
                        && let Some(o) = v.as_object_mut()
                    {
                        o.insert("digest".into(), Value::String(digest));
                    }
                    v
                })
                .collect();
            Ok(json!({ "templates": templates }))
        }
        Command::Template(TemplateCommand::Show { name }) => {
            to_value(&loveletter_font::template::builtin(&name)?)
        }
        Command::Batch {
            commands: Some(commands),
            label,
            keep_existing,
            ..
        } => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            crate::batch_commands::run(
                session,
                &commands,
                label,
                &crate::batch_commands::Asked {
                    actor: &cli.actor,
                    only: cli.only,
                    no_rekern: cli.no_rekern,
                    keep_existing,
                    dry_run: cli.dry_run,
                },
            )
        }
        Command::Batch {
            ops,
            label,
            keep_existing,
            ..
        } => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            batch_of_ops(
                &mut session,
                ops.as_deref().unwrap_or_default(),
                label,
                keep_existing,
                cli.dry_run,
            )
        }
        Command::Font(cmd) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            font_command(&mut session, cmd, cli.dry_run)
        }
        Command::Glyph(cmd) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            glyph_command(&mut session, cmd, cli.dry_run)
        }
        Command::Kern(cmd) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            kern_command(&mut session, cmd, cli.dry_run)
        }
        Command::Group(cmd) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            group_command(&mut session, cmd, cli.dry_run)
        }
        Command::Note(cmd) => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            note_command(&mut session, cmd, &cli.actor, cli.dry_run)
        }
        Command::Render(cmd) => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            render_command(&session, cmd)
        }
        Command::Check => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            Ok(json!({
                "problems": loveletter_font::check(session.font()),
                "warnings": loveletter_font::licensing_warnings(session.font()),
            }))
        }
        Command::Shape {
            text,
            features,
            language,
            vertical,
        } => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let source = session.store().build_path();
            let dir = tempfile::Builder::new()
                .prefix("loveletter-shape")
                .tempdir()?;
            let out = dir.path().join("shape.ttf");
            loveletter_compile::compile(source, &out)?;
            let bytes = std::fs::read(&out)?;
            let tags: Vec<&str> = features
                .iter()
                .map(|f| f.trim())
                .filter(|f| !f.is_empty())
                .collect();
            if let Some(bad) = tags.iter().find(|t| t.len() != 4 || !t.is_ascii()) {
                return Err(Error::new(
                    ErrorCode::Usage,
                    format!("`{bad}` is not an OpenType feature tag"),
                )
                .with_detail("feature", *bad)
                .with_hint("A tag is four letters, as in ss01, swsh, salt, init or fina."));
            }
            let language = crate::alternates::language_arg(language.as_deref())?;
            let mut glyphs = if vertical {
                loveletter_compile::shape_vertical(&bytes, &text, &tags, language)?
            } else {
                loveletter_compile::shape_with(&bytes, &text, &tags, language)?
            };
            // The built font names a glyph PostScript refuses by its code
            // point; the reply speaks of the font's own names.
            let built_names = loveletter_compile::built_names::BuiltNames::of(session.font());
            for g in &mut glyphs {
                g.glyph = built_names.source(&g.glyph).to_owned();
            }
            let width: i64 = glyphs.iter().map(|g| i64::from(g.x_advance)).sum();
            // Down a column, the advances are negative, as the engine reads
            // them. The length of the column is the total distance that they cover.
            let length: i64 = glyphs.iter().map(|g| -i64::from(g.y_advance)).sum();
            let mut v = json!({
                "text": text,
                "features": tags,
                "language": language,
                "locale": language.and_then(loveletter_font::language_bcp47),
                "glyphs": glyphs,
                "width": width,
            });
            if vertical {
                v["vertical"] = json!(true);
                v["length"] = json!(length);
            }
            Ok(v)
        }
        // Before any font exists, the briefing explains how to start one.
        Command::Prompt if cli.font.is_none() => {
            let templates = loveletter_font::template::summaries()?;
            Ok(json!({
                "prompt": loveletter_font::first_briefing(&templates),
                "templates": templates,
                "next": "Create a font: `loveletter font new <dir> --family <Name> --template <name>`, then run `loveletter --font <dir>/<Name>.designspace prompt`.",
            }))
        }
        Command::Prompt => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let mut prompt = loveletter_font::briefing(session.font());
            // The briefing ends with the state of the font, so that an agent
            // starts every session knowing what is left.
            let score = loveletter_compile::score(session.font(), source_of(&session), None, None)?;
            prompt.push_str(&loveletter_font::score::prompt_section(&score));
            Ok(json!({ "prompt": prompt, "score": score }))
        }
        Command::Layout {
            text,
            master,
            features,
            language,
            vertical,
        } => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let font = match master {
                Some(name) => loveletter_font::drawn_as(session.font(), &name)?,
                None => session.font().clone(),
            };
            let features = crate::alternates::feature_args(&features)?;
            let language = crate::alternates::language_arg(language.as_deref())?;
            if vertical {
                return crate::vertical::column_reply(&font, &text, &features, language);
            }
            layout_reply(&font, &text, &features, language)
        }
        Command::Watch { once, timeout } => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            watch(&mut session, once, timeout)
        }
        Command::Undo { ids, latest } => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let ids = if latest {
                let Some(top) = session.next_undo_redo()?.0 else {
                    return Err(Error::new(ErrorCode::Validation, "nothing to undo"));
                };
                if top.actor != cli.actor {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        format!(
                            "the latest change is #{} \u{201c}{}\u{201d} by {}, not by {}",
                            top.id, top.summary, top.actor, cli.actor
                        ),
                    )
                    .with_hint(format!(
                        "Undo it by its id if it is yours to take back: `loveletter undo --id {}`.",
                        top.id
                    )));
                }
                vec![top.id]
            } else {
                ids
            };
            if cli.dry_run {
                return Ok(json!({ "dry_run": true, "undone": session.preview_undo(&ids)? }));
            }
            let undone = session.undo(&ids)?;
            // A change that the family carried (a join, a skeleton) is undone in
            // every style that it reached, each from that style's own record.
            let styles = step_family(&session, &undone, true, &cli.actor);
            // A `kern auto` that is taken back right after it ran counts as a
            // vote against its values. Say so, and name the command that reads
            // the votes.
            let votes = session.kern_votes()?.len();
            let mut v = json!({ "undone": undone });
            if !styles.is_empty() {
                v["styles"] = to_value(&styles)?;
            }
            if votes > 0 {
                v["kern_votes"] = json!(votes);
                v["next"] = json!(
                    "these were automatic kerns: run `loveletter kern voice fit` to let the voice learn from taking them back (one vote beside the hand pairs), or `loveletter kern delete <left> <right>` on a kerned pair to keep that one at 0."
                );
            }
            Ok(v)
        }
        Command::Redo { ids } => {
            let mut session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            if cli.dry_run {
                return Ok(json!({ "dry_run": true, "redone": session.preview_redo(&ids)? }));
            }
            let redone = session.redo(&ids)?;
            let styles = step_family(&session, &redone, false, &cli.actor);
            let mut v = json!({ "redone": redone });
            if !styles.is_empty() {
                v["styles"] = to_value(&styles)?;
            }
            Ok(v)
        }
        Command::History { compact: true, .. } => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let (before, after) = session.compact_history()?;
            let (_, cursor) = session.history_tail(0)?;
            Ok(json!({
                "compacted": { "bytes_before": before, "bytes_after": after },
                "entries": session.history_len()?,
                "cursor": cursor,
            }))
        }
        Command::History {
            id: Some(id), full, ..
        } => {
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            let (entry, cursor) = session.history_entry(id)?;
            let Some(entry) = entry else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("the font's history holds no change {id}"),
                )
                .with_detail("id", id)
                .with_hint("Run `history` to list the changes with their ids."));
            };
            let mut shown = json!({
                "id": entry.id, "at": entry.at, "when": crate::when::when_json(entry.at),
                "actor": entry.actor,
                "summary": entry.summary, "applied": entry.id <= cursor,
                "op": loveletter_font::RecordedOp::of(&entry.op)?,
                "inverse": loveletter_font::RecordedOp::of(&entry.inverse)?,
                "ink_places": entry.ink_places.keys().collect::<Vec<_>>(),
            });
            if let Some(from) = &entry.carried_from {
                shown["carried_from"] = to_value(from)?;
            }
            // Undo records what the change's files held, and redo drops the
            // record again, so only a change that waits to be redone has one.
            if let Some(redo) = &entry.redo {
                shown["redo"] = json!({
                    "op": loveletter_font::RecordedOp::of(&redo.op)?,
                    "ink_places": redo.ink_places.keys().collect::<Vec<_>>(),
                });
            }
            if full {
                shown["record"] = to_value(&entry)?;
            }
            Ok(json!({ "entry": shown, "cursor": cursor }))
        }
        Command::History {
            limit,
            since,
            until,
            ..
        } => {
            use loveletter_font::date_bound::{Edge, bound};
            let since = since
                .map(|text| bound(&text, "--since", Edge::First))
                .transpose()?;
            let until = until
                .map(|text| bound(&text, "--until", Edge::Last))
                .transpose()?;
            let session = open_as(cli.font.as_deref(), &cli.actor, cli.in_style.as_deref())?;
            // The dates cut the list first, and `--limit` then keeps the
            // newest of what they left (see `history_between`).
            let (entries, in_range, cursor) = session.history_between(since, until, limit)?;
            let rows: Vec<Value> = entries
                .iter()
                .rev()
                .map(|e| {
                    json!({
                        "id": e.id, "at": e.at, "when": crate::when::when_json(e.at),
                        "actor": e.actor, "summary": e.summary,
                        "applied": e.id <= cursor,
                    })
                })
                .collect();
            // `in_range` counts the changes that the dates left (every
            // change, without a date), so a reader sees how many `--limit`
            // left out.
            let mut reply = json!({ "entries": rows, "in_range": in_range, "cursor": cursor });
            if let Some(since) = since {
                reply["since"] = crate::when::bound_json(since);
            }
            if let Some(until) = until {
                reply["until"] = crate::when::bound_json(until);
            }
            Ok(reply)
        }
    }
}

/// Undo or redo, in the family's other styles, their part of the changes
/// that `stepped` took back or made again here (see
/// [`loveletter_format::step_in_family`]). Under `--only`, do nothing.
fn step_family(
    session: &Session<UfoStore>,
    stepped: &[loveletter_font::EntrySummary],
    undo: bool,
    actor: &str,
) -> Vec<loveletter_format::StyleCarry> {
    if FAMILY.with(|f| f.borrow().only) {
        return Vec::new();
    }
    loveletter_format::step_in_family(session.store(), stepped, undo, actor.trim())
}

/// The file that a build reads: the open style's own UFO.
fn source_of(session: &Session<UfoStore>) -> &Path {
    session.store().build_path()
}

/// Run the fixes of `findings` that are complete commands (see
/// [`crate::review_fix`]), as the actor and with the `--only` of this command.
fn fixes_of(
    session: &Session<UfoStore>,
    findings: &[(Option<&str>, &loveletter_font::Finding)],
    dry_run: bool,
) -> Result<crate::review_fix::Fixes> {
    let (actor, only) = FAMILY.with(|f| (f.borrow().actor.clone(), f.borrow().only));
    crate::review_fix::apply(session, findings, &actor, only, dry_run)
}

/// How this command's edits reach the family's other styles: who makes
/// them, and whether `--only` keeps them in the open style. `run` sets this
/// once per command, because one command is one process.
#[derive(Default)]
struct FamilyEdit {
    actor: String,
    only: bool,
    /// `--in-style` named one style, so a build builds that style alone.
    style_given: bool,
    /// `--no-rekern`: an edit leaves kerning as it is.
    no_rekern: bool,
}

thread_local! {
    static FAMILY: std::cell::RefCell<FamilyEdit> = std::cell::RefCell::new(FamilyEdit::default());
}

/// Keep the next edits in their style (`--only`), or let them reach the
/// family. A batch of commands sets this for each of its commands.
pub(crate) fn keep_in_style(only: bool) {
    FAMILY.with(|f| f.borrow_mut().only = only);
}

/// Open the font that the command names, in the style that `--in-style` names
/// (the family's first style when left out). Changes are recorded under the
/// actor that the command names (`--actor`, `LOVELETTER_ACTOR`, else `cli`).
fn open_as(font: Option<&Path>, actor: &str, style: Option<&str>) -> Result<Session<UfoStore>> {
    let actor = actor.trim();
    if actor.is_empty() || actor.contains(['\n', '\r']) {
        return Err(
            Error::new(ErrorCode::Usage, "an actor needs a name on one line").with_hint(
                "Pass --actor <name>, e.g. --actor designer, or leave it out to be `cli`.",
            ),
        );
    }
    let path = font.ok_or_else(|| {
        Error::new(ErrorCode::Usage, "no font given")
            .with_hint("Pass --font <path> or set LOVELETTER_FONT.")
    })?;
    let store = match UfoStore::open_style(path, style) {
        Ok(store) => store,
        Err(e) if e.code == ErrorCode::NotFound && style.is_some() => {
            // A master is a style drawn from the family's own glyphs, not a
            // source of its own. Explain how to read it instead.
            let name = style.unwrap_or_default();
            let font = UfoStore::open(path)?.load()?;
            if font
                .masters
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(name))
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{name}` is a master drawn from the family's glyphs, not a style of its own"),
                )
                .with_hint(format!(
                    "Read it with `layout <text> --master {name}` or `render … --master {name}`; to edit it glyph by glyph, make it a designspace source."
                )));
            }
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    let mut session =
        loveletter_font::timing::timed("cli: open the font", || Session::open(store, actor))?;
    session.set_rekern(!FAMILY.with(|f| f.borrow().no_rekern));
    Ok(session)
}

/// What an editor move records: the whole skeleton, or the whole outline of
/// a baked glyph, as one op.
fn moved_op(name: &str, moved: loveletter_font::Moved) -> Op {
    match moved {
        loveletter_font::Moved::Strokes(strokes) => Op::SetStrokes {
            glyph: name.to_owned(),
            strokes,
        },
        loveletter_font::Moved::Outline(outline) => Op::SetOutline {
            glyph: name.to_owned(),
            outline,
        },
    }
}

/// Run one op through the session, honouring --dry-run.
pub(crate) fn execute(session: &mut Session<UfoStore>, op: Op, dry_run: bool) -> Result<Value> {
    execute_seen(session, op, dry_run, |_, _| ())
}

/// [`execute`], where `see` reads the font as the op leaves it, and the names
/// of the glyphs that the op reports: the font of the session after the
/// change, or the font that a dry run worked out and does not keep.
pub(crate) fn execute_seen(
    session: &mut Session<UfoStore>,
    op: Op,
    dry_run: bool,
    see: impl FnOnce(&loveletter_font::Font, &[String]),
) -> Result<Value> {
    let touched = |reply: &loveletter_font::Reply| match reply {
        loveletter_font::Reply::Changed { glyphs } => glyphs.clone(),
        loveletter_font::Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    let (actor, only) = FAMILY.with(|f| (f.borrow().actor.clone(), f.borrow().only));
    // In a batch of commands, the change waits in memory with the others.
    if crate::batch_commands::running() {
        let staged = crate::batch_commands::stage(session, op, only)?;
        let names: Vec<String> = staged
            .get("glyphs")
            .and_then(|glyphs| serde_json::from_value(glyphs.clone()).ok())
            .unwrap_or_default();
        see(session.font(), &names);
        return Ok(staged);
    }
    // An edit to the family's structure is carried to its other styles,
    // unless `--only` keeps it here.
    let before = (!only && loveletter_font::family::is_shared(&op))
        .then(|| (session.font().clone(), op.clone()));
    // The outline overrides before the change, to name those that it drops.
    // A change that sets a glyph's overrides itself says in its own reply
    // what became of them.
    let held = loveletter_font::skeleton_fit::held_outside(session.font(), &op);
    let reply = if dry_run {
        let (reply, after) = session.preview_font(&op)?;
        see(&after, &touched(&reply));
        reply
    } else {
        let reply = loveletter_font::timing::timed("cli: execute (apply, save, record)", || {
            session.execute(op)
        })?;
        see(session.font(), &touched(&reply));
        reply
    };
    let mut v = to_value(&reply)?;
    crate::outline_overrides::with_dropped(&mut v, &held, session.font(), dry_run)?;
    let rekerned = session.last_rekern();
    if rekerned > 0
        && !dry_run
        && let Value::Object(m) = &mut v
    {
        m.insert("rekerned".into(), Value::from(rekerned));
    }
    // The change would have kerned something again, but another version of
    // the kerning measure made the font's table. Report that the kerning waits.
    if !dry_run
        && session.kerning_waited()
        && let Some(waits) = kerning_waits_json(session.font())
        && let Value::Object(m) = &mut v
    {
        m.insert("kerning_waits".into(), waits);
    }
    if let Some((before, op)) = before {
        // The change just recorded here. Each style's part of the change names it.
        let entry = (!dry_run)
            .then(|| session.next_undo_redo().ok())
            .flatten()
            .and_then(|(undo, _)| undo)
            .map(|e| e.id);
        let styles =
            loveletter_font::timing::timed("cli: carry to the family's other styles", || {
                loveletter_format::carry_to_family(
                    session.store(),
                    &op,
                    &before,
                    &actor,
                    dry_run,
                    entry,
                )
            })?;
        with_styles(&mut v, &styles, session.store())?;
    }
    if dry_run && let Value::Object(m) = &mut v {
        m.insert("dry_run".into(), Value::Bool(true));
    }
    Ok(v)
}

/// Add to the reply `v` of a change what it did in the family's other
/// styles (`styles`), when it reached any. `store` opens the style that made
/// the change; the family's first style is read from it.
pub(crate) fn with_styles(
    v: &mut Value,
    styles: &[loveletter_format::StyleCarry],
    store: &UfoStore,
) -> Result<()> {
    if !styles.is_empty()
        && let Value::Object(m) = v
    {
        m.insert("styles".into(), to_value(&styles)?);
        // A style that keeps a glyph as it draws it is easy to miss in the
        // rows. The next step names it, and for each reason the command that
        // fits: a style that places the parts its own way most likely wants
        // the family's drawing back, not the same edit again.
        if styles.iter().all(|s| s.kept.is_empty()) || m.get("next_step").is_some() {
            return Ok(());
        }
        let first = store
            .designspace_path()
            .and_then(|ds| UfoStore::family_styles(ds).ok())
            .and_then(|styles| styles.into_iter().next())
            .map(|style| style.name);
        let steps: Vec<String> = styles
            .iter()
            .flat_map(|s| kept_steps(s, first.as_deref() == Some(s.style.as_str())))
            .collect();
        m.insert("next_step".into(), Value::String(steps.join(" ")));
    }
    Ok(())
}

/// What a style kept, one sentence pair for each reason: the glyphs and why,
/// then the command that fits the reason. `first` says whether the style is
/// the family's first, which `glyph match-family` copies from and so cannot
/// bring back to the family.
fn kept_steps(carry: &loveletter_format::StyleCarry, first: bool) -> Vec<String> {
    use loveletter_font::family::KeptReason;
    // A change that lays out thousands of characters can keep thousands, so
    // a glyph kept twice for one reason is found by a set, not a search.
    let mut seen = std::collections::HashSet::new();
    let mut reasons: Vec<(KeptReason, Vec<&str>)> = Vec::new();
    for kept in &carry.kept {
        if !seen.insert((kept.reason, kept.glyph.as_str())) {
            continue;
        }
        match reasons
            .iter_mut()
            .find(|(reason, _)| *reason == kept.reason)
        {
            Some((_, glyphs)) => glyphs.push(&kept.glyph),
            None => reasons.push((kept.reason, vec![&kept.glyph])),
        }
    }
    let style = carry.style.as_str();
    reasons
        .into_iter()
        .map(|(reason, glyphs)| {
            let shown: Vec<&str> = glyphs.iter().copied().take(6).collect();
            let more = glyphs.len() - shown.len();
            let list = if more > 0 {
                format!("{} and {more} more", shown.join(", "))
            } else {
                list_words(&shown)
            };
            // A command names the glyph when there is one, else a
            // placeholder to fill in for each glyph.
            let (glyph, each) = match glyphs.as_slice() {
                [one] => (*one, ""),
                _ => ("<glyph>", " for each glyph"),
            };
            let same = format!("Run the same change with `--in-style {style}` to change it there.");
            let family = format!(
                "Run `glyph match-family {glyph} --in-style {style}`{each} to give it the family's drawing."
            );
            let kept = format!("{style} keeps its own drawing of {list} ({reason}).");
            match reason {
                KeptReason::NoSuchGlyph => format!(
                    "{style} has no {list}. Run `glyph new {glyph} --in-style {style}`{each} if {style} should have it."
                ),
                KeptReason::LacksItsParts => format!(
                    "{style} lacks what {list} is built from. Run `glyph show {glyph}` to see its parts, add the missing ones to {style}, then run the same change with `--in-style {style}`."
                ),
                KeptReason::OwnPen => format!(
                    "{kept} Run `glyph clear-pen {glyph} --in-style {style}`{each} to make it follow the pen of {style}."
                ),
                KeptReason::JoinFailed | KeptReason::DrawingFailed => format!(
                    "{kept} Run the same change with `--in-style {style}` to see why."
                ),
                // Anchors of the style's own, or the style's pen where the
                // edited style gives the glyph a pen: the same change fits.
                KeptReason::OwnAnchors | KeptReason::StylePen | KeptReason::OwnOverrides => {
                    format!("{kept} {same}")
                }
                // The family's skeleton moved, and this style's overrides
                // could not keep its look on it: the style can fit its own
                // skeleton, or take the family's drawing and its new look.
                KeptReason::LookWouldMove => format!(
                    "{kept} Run the same change with `--in-style {style}` to fit {style} on its own, or `glyph match-family {glyph} --in-style {style}`{each} to give it the family's drawing."
                ),
                // The first style is the family's drawing, so it can only
                // take the same change.
                _ if first => match reason {
                    KeptReason::BakedOutline => format!(
                        "{kept} Run `glyph unbake {glyph} --in-style {style}`{each}, then the same change with `--in-style {style}`."
                    ),
                    _ => format!("{kept} {same}"),
                },
                KeptReason::BakedOutline => format!(
                    "{kept} Run `glyph match-family {glyph} --in-style {style}`{each} to unbake it and give it the family's drawing."
                ),
                // A drawing of the style's own may be on purpose, so the same
                // change is offered beside the family's drawing.
                KeptReason::OwnDrawing | KeptReason::OwnMarkShape => format!(
                    "{kept} Run the same change with `--in-style {style}` to change it there too, or `glyph match-family {glyph} --in-style {style}`{each} to give it the family's drawing."
                ),
                // Parts placed by the style, or an edit that it could not
                // place on a drawing that follows the family: the family's
                // drawing already holds the change.
                KeptReason::PartsPlacedOwnWay
                | KeptReason::DrawnWithOwnParts
                | KeptReason::EditNotPlaced => format!("{kept} {family}"),
            }
        })
        .collect()
}

/// A font's info as a reply shows it. The font stores a maker's link only
/// when it has one, so that an older build still reads the font. A reply
/// names every field, with `null` for one that is not set, so that an agent
/// sees what it can set.
fn info_reply(info: &FontInfo) -> Value {
    let mut reply = json!(info);
    if let Value::Object(fields) = &mut reply {
        for field in ["designer_url", "manufacturer", "manufacturer_url"] {
            fields.entry(field).or_insert(Value::Null);
        }
    }
    reply
}

/// Names listed as in a sentence: `Bold`, `Bold and Light`, `Bold, Light
/// and Italic`.
fn list_words<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [all @ .., last] => format!(
            "{} and {}",
            all.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", "),
            last.as_ref()
        ),
    }
}

pub(crate) fn to_value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// `batch --ops`: the ops of `ops_arg` as one change in the style that
/// `session` holds, carried to the family as any change is.
pub(crate) fn batch_of_ops(
    session: &mut Session<UfoStore>,
    ops_arg: &str,
    label: Option<String>,
    keep_existing: bool,
    dry_run: bool,
) -> Result<Value> {
    let ops = batch_ops(session.font(), ops_arg)?;
    if ops.is_empty() {
        return Err(Error::new(ErrorCode::Validation, "the batch has no ops")
            .with_hint("Pass a JSON array of ops; `schema` lists them."));
    }
    // A raw `delete_glyph` op gets the same refusal as `glyph delete`,
    // so a batch cannot leave a dependent of a deleted glyph.
    loveletter_font::dependents::refuse_orphaning_batch(session.font(), &ops)?;
    // When only this style takes a change, the reply says so and names
    // the ops that would reach the family's other styles.
    let own = (!ops.iter().any(loveletter_font::family::is_shared))
        .then(|| one_style_note(session))
        .flatten();
    if !keep_existing {
        let mut reply = execute(session, Op::Batch { label, ops }, dry_run)?;
        if let (Some(note), Value::Object(fields)) = (own, &mut reply) {
            fields.insert("next_step".into(), json!(note));
        }
        return Ok(reply);
    }
    let (ops, kept) = loveletter_font::ops::keep_existing(session.font(), ops);
    if ops.is_empty() {
        // Everything that the caller asked for is already there, so
        // there is nothing to record.
        return Ok(json!({ "kept": kept, "reply": "unchanged" }));
    }
    let reply = execute(session, Op::Batch { label, ops }, dry_run)?;
    Ok(json!({ "kept": kept, "reply": reply }))
}

/// The ops of `batch --ops`. A `restore_glyph` op takes its glyph in the form
/// that `glyph show` prints, as `glyph restore` does. The derived
/// `effective_pen` is read and checked, not stored.
fn batch_ops(font: &loveletter_font::Font, arg: &str) -> Result<Vec<Op>> {
    let mut ops: Vec<Value> = json_arg("ops", arg)?;
    for op in &mut ops {
        if op["op"] == "restore_glyph"
            && let Some(glyph) = op.get_mut("glyph")
        {
            let restored = crate::glyph_show::restorable(font, glyph.take())?;
            if let [one] = restored.as_slice() {
                *glyph = to_value(one)?;
            }
        }
    }
    serde_json::from_value(Value::Array(ops)).map_err(|e| {
        Error::new(ErrorCode::Validation, format!("ops is not valid JSON: {e}")).with_hint(
            "Pass ops as JSON inline, as @file to read a file, or as - to read stdin; `loveletter schema` shows the exact shape.",
        )
    })
}

/// The note that `batch` gives when the family has other styles and none of
/// its ops reaches them. `None` for a font of one style.
fn one_style_note(session: &Session<UfoStore>) -> Option<String> {
    let ds = session.store().designspace_path()?;
    let styles = UfoStore::family_styles(ds).ok()?;
    (styles.len() > 1).then(|| {
        "Only this style took the change: a whole glyph (`restore_glyph`) and a style's own settings stay in their style. To change a drawing in every style, send `set_strokes`, `set_components` or `set_shapes` instead; to change another style, run the batch again with --in-style <name>.".to_owned()
    })
}

/// Parse a JSON argument: inline text, `@file`, or `-` (also `@-`) for stdin.
pub(crate) fn json_arg<T: DeserializeOwned>(what: &str, arg: &str) -> Result<T> {
    let from = match arg {
        "-" | "@-" => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s)?;
            s
        }
        _ => match arg.strip_prefix('@') {
            Some(path) => std::fs::read_to_string(path).map_err(|e| {
                Error::new(ErrorCode::Io, format!("cannot read {what} from {path}: {e}"))
                    .with_detail("path", path)
                    .with_hint(format!(
                        "Name a JSON file that exists (@path/to/{what}.json), pass the JSON inline, or pass - to read it from stdin."
                    ))
            })?,
            None => arg.to_owned(),
        },
    };
    serde_json::from_str(&from).map_err(|e| {
        Error::new(
            ErrorCode::Validation,
            format!("{what} is not valid JSON: {e}"),
        )
        .with_hint(format!(
            "Pass {what} as JSON inline, as @file to read a file, or as - to read stdin; `loveletter schema` shows the exact shape."
        ))
    })
}

/// The whole of a picture, as a region.
fn full_frame(img: &image::GrayImage) -> (u32, u32, u32, u32) {
    (
        0,
        0,
        img.width().saturating_sub(1),
        img.height().saturating_sub(1),
    )
}

/// A box in pixels, clipped to a picture and always the right way round.
fn clamp_frame(bounds: [f64; 4], img: &image::GrayImage) -> (u32, u32, u32, u32) {
    let last_x = img.width().saturating_sub(1);
    let last_y = img.height().saturating_sub(1);
    let x = |v: f64| (v.floor().max(0.0) as u32).min(last_x);
    let y = |v: f64| (v.floor().max(0.0) as u32).min(last_y);
    (
        x(bounds[0]),
        y(bounds[1]),
        x(bounds[0] + bounds[2]),
        y(bounds[1] + bounds[3]),
    )
}

/// The ink blobs of one region of a sheet, in reading order (top-to-bottom
/// rows, left-to-right within a row), grouped by the row that they sit on. The
/// threshold is read off the region itself. On an ageing page that is darker
/// at one end, ink and paper therefore still separate at that end.
fn blobs_in(
    img: &image::GrayImage,
    region: (u32, u32, u32, u32),
    growth: usize,
) -> Vec<Vec<(u32, u32, u32, u32)>> {
    let (rx, ry, rx1, ry1) = region;
    if rx1 < rx || ry1 < ry {
        return Vec::new();
    }
    let crop = image::imageops::crop_imm(img, rx, ry, rx1 - rx + 1, ry1 - ry + 1).to_image();
    let img = &crop;
    let w = img.width() as usize;
    let h = img.height() as usize;
    let threshold = otsu_threshold(img);
    let mut ink = vec![false; w * h];
    // Otsu's threshold is the last grey that still counts as ink. A clean black
    // and white picture splits at 0, and its black is ink.
    for (i, p) in img.as_raw().iter().enumerate() {
        ink[i] = *p <= threshold;
    }
    // Grow the ink so that a letter's thin, disconnected strokes merge into one
    // blob instead of many fragments. Each line needs its own amount of growth
    // (see `line_shapes`).
    dilate(&mut ink, w, h, growth);
    let mut visited = vec![false; w * h];
    let mut blobs: Vec<(u32, u32, u32, u32, u32)> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if !ink[idx] || visited[idx] {
                continue;
            }
            let mut stack = vec![(x, y)];
            visited[idx] = true;
            let (mut x0, mut y0, mut x1, mut y1) = (x, y, x, y);
            let mut area = 0usize;
            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                x0 = x0.min(cx);
                x1 = x1.max(cx);
                y0 = y0.min(cy);
                y1 = y1.max(cy);
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                            continue;
                        }
                        let ni = ny as usize * w + nx as usize;
                        if ink[ni] && !visited[ni] {
                            visited[ni] = true;
                            stack.push((nx as usize, ny as usize));
                        }
                    }
                }
            }
            let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
            let is_rule = bw > 4 * bh && bh < 12;
            if area >= 15 && !is_rule {
                // The box surrounds the grown ink, so shrink it by the same
                // growth. What is left is where the ink really is. A letter
                // placed by this box sits on the baseline that it was written
                // on, rather than a few pixels above it.
                let g = growth as u32;
                let (gx0, gy0) = (x0 as u32 + g, y0 as u32 + g);
                let (gx1, gy1) = ((x1 as u32).saturating_sub(g), (y1 as u32).saturating_sub(g));
                if gx1 > gx0 && gy1 > gy0 {
                    blobs.push((gx0, gy0, gx1, gy1, area as u32));
                }
            }
        }
    }
    // Reading order: sort by top, then by left. Then group the blobs into rows
    // by how far each blob's centre lies from the running centre of the row.
    blobs.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut rows: Vec<Vec<(u32, u32, u32, u32)>> = Vec::new();
    for b in blobs {
        // A letter belongs to the line that it stands on, however tall or deep
        // it is. A blob joins a row when its centre lies within half the row's
        // own height of the row's centre. That rule has grouped every sheet so
        // far. When the blob's centre is measured, its height is capped at the
        // row's median height. A deep descender (`р`) or a tall ascender (`Ѣ`)
        // is therefore placed by where its body sits, not by where its tail
        // reaches.
        let row = rows.iter_mut().find(|r| {
            let mut heights: Vec<u32> = r.iter().map(|q| q.3 - q.1 + 1).collect();
            heights.sort_unstable();
            let typical = heights[heights.len() / 2];
            let mean_cy = r.iter().map(|q| (q.1 + q.3) / 2).sum::<u32>() / r.len() as u32;
            // The centre of the blob's body. When the blob is taller than
            // typical, this is its top plus half a typical height, so that a
            // tail does not pull the centre away.
            let body_cy = if b.3 - b.1 + 1 > typical * 6 / 5 {
                b.1 + typical / 2
            } else {
                (b.1 + b.3) / 2
            };
            body_cy.abs_diff(mean_cy) < (typical / 2).max(6)
        });
        match row {
            Some(r) => r.push((b.0, b.1, b.2, b.3)),
            None => rows.push(vec![(b.0, b.1, b.2, b.3)]),
        }
    }
    // Put the rows in reading order by where they stand, not by which blob came
    // first, since a tall letter can now come before its neighbours.
    rows.sort_by_key(|r| {
        let mut bottoms: Vec<u32> = r.iter().map(|q| q.3).collect();
        bottoms.sort_unstable();
        bottoms[bottoms.len() / 2]
    });
    // Within a row, sort left to right, because a tall letter may be found first.
    for row in &mut rows {
        row.sort_by_key(|a| a.0);
    }
    // Back into the sheet's own coordinates.
    rows.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(x0, y0, x1, y1)| (x0 + rx, y0 + ry, x1 + rx, y1 + ry))
                .collect()
        })
        .collect()
}

/// Every blob of a sheet in reading order (top-to-bottom rows, left to right
/// within a row).
fn scan_blobs(img: &image::GrayImage) -> Vec<(u32, u32, u32, u32)> {
    blobs_in(img, full_frame(img), LOOSE_GROWTH)
        .into_iter()
        .flatten()
        .collect()
}

/// How much the ink is grown by default: enough to close the gaps inside a
/// letter, as a sheet of spaced letters needs.
const LOOSE_GROWTH: usize = 3;

/// The growths to try when the number of letters in a line is known, loosest
/// first. A letter's own parts are sometimes disconnected (the dot over an `і`),
/// so the ink is grown before the shapes are counted. In a line set tight, the
/// grown letters would run together instead. The growth that fits a line is
/// the one that gives exactly as many shapes as the reader named letters.
const GROWTHS: [usize; 4] = [3, 2, 1, 0];

/// A picture's letters, named by hand: the file that `--annotations` reads and
/// `--annotate` writes. Coordinates are in the picture's own pixels, with the
/// origin at the top left. The reader reports in the same coordinates, so a
/// person can measure a box straight off the picture.
#[derive(Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Boxes {
    /// The picture that the boxes are on, as an absolute path or a path beside this file.
    pub(crate) image: String,
    pub(crate) boxes: Vec<BoxSpec>,
}

/// One named box: a letter, and where it is.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoxSpec {
    /// The character that the box holds a drawing of; empty while the box is unnamed.
    pub(crate) ch: String,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
    /// The pixel row of the baseline, for a box whose line differs from its
    /// neighbours'. Defaults to the baseline of the line that the box stands
    /// in, read from the letters around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) baseline: Option<f64>,
    /// The advance that this glyph should have, if not the one asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) advance: Option<f64>,
    /// For the person reading the file. The import ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
}

impl BoxSpec {
    /// The box around one letter of a sheet, as a proposal. The row's baseline
    /// is written down only where it differs from the box's own bottom, so the
    /// file stays short in the common case.
    fn of(ch: char, ink: (u32, u32, u32, u32), baseline: u32) -> Self {
        let (x, y, x1, y1) = ink;
        let bottom = f64::from(y1);
        Self {
            ch: ch.to_string(),
            x: f64::from(x),
            y: f64::from(y),
            w: f64::from(x1 - x + 1),
            h: f64::from(y1 - y + 1),
            baseline: ((f64::from(baseline) - bottom).abs() > 1.0).then_some(f64::from(baseline)),
            advance: None,
            note: None,
        }
    }
}

/// A boxes file and the picture that it names. The picture's path is resolved
/// against the file's own directory, so a relative `image` means a picture
/// beside the file.
fn read_boxes(file: &Path) -> Result<(PathBuf, Vec<BoxSpec>)> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", file.display()),
        )
    })?;
    let sheet: Boxes = serde_json::from_str(&text).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("{} is not a boxes file: {e}", file.display()),
        )
        .with_hint("It holds an `image` and `boxes`, each box a `ch` and x, y, w, h.")
    })?;
    let named = PathBuf::from(&sheet.image);
    let image = if named.is_absolute() {
        named
    } else {
        file.parent().unwrap_or(Path::new(".")).join(named)
    };
    Ok((image, sheet.boxes))
}

/// The one character a box names.
fn single_char(named: &str) -> Result<char> {
    let mut chars = named.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => Ok(ch),
        _ => Err(Error::new(
            ErrorCode::Validation,
            format!("`{named}` is not one character"),
        )
        .with_hint("A box names the letter it holds.")),
    }
}

/// The letters of a line that the reader gave, in order, without its spaces.
fn line_chars(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// One line's ink: the blobs grouped by the row that they sit on, and the same
/// blobs as a flat list in reading order.
struct LineInk {
    rows: Vec<Vec<(u32, u32, u32, u32)>>,
    blobs: Vec<(u32, u32, u32, u32)>,
}

/// One line's ink, split into one shape per letter that the reader named.
/// `None` when no growth gives exactly that many shapes: a line that does not
/// match is left alone rather than guessed at. The function also returns the
/// count at the loosest growth, so that the reply can say why the line was left.
fn line_shapes(
    img: &image::GrayImage,
    region: (u32, u32, u32, u32),
    letters: usize,
) -> (Option<LineInk>, usize) {
    let mut loosest = 0;
    for (i, growth) in GROWTHS.into_iter().enumerate() {
        let rows = blobs_in(img, region, growth);
        let blobs: Vec<(u32, u32, u32, u32)> = rows.iter().flatten().copied().collect();
        if i == 0 {
            loosest = blobs.len();
        }
        if blobs.len() == letters {
            return (Some(LineInk { rows, blobs }), loosest);
        }
    }
    (None, loosest)
}

/// One letter of a sheet, ready to be traced: the character that it is, where
/// its ink is, and the baseline that its row stands on.
#[derive(Debug, Clone, Copy)]
struct SheetLetter {
    ch: char,
    ink: (u32, u32, u32, u32),
    baseline: u32,
    /// Set when this letter asks for an advance of its own.
    advance: Option<f64>,
}

impl SheetLetter {
    fn size(&self) -> u32 {
        (self.ink.2 - self.ink.0 + 1) * (self.ink.3 - self.ink.1 + 1)
    }
}

/// A sheet shows the same letter many times over, because a page of text
/// repeats every letter. One glyph can only hold one drawing, so the biggest
/// drawing is kept. A letter set large in a heading traces more cleanly than
/// the same letter set small in a line of running text.
fn best_of_each(sheet: Vec<SheetLetter>) -> Vec<SheetLetter> {
    let mut out: Vec<SheetLetter> = Vec::new();
    for letter in sheet {
        match out.iter_mut().find(|kept| kept.ch == letter.ch) {
            Some(kept) if letter.size() > kept.size() => *kept = letter,
            Some(_) => {}
            None => out.push(letter),
        }
    }
    out
}

/// Trace every letter of a sheet and set it in the font, as one undo step.
fn import_letters(
    session: &mut Session<UfoStore>,
    img: &image::GrayImage,
    sheet: Vec<SheetLetter>,
    scale: f64,
    advance: f64,
    verb: &str,
    dry_run: bool,
) -> Result<(Vec<Value>, Value)> {
    let mut ops = Vec::new();
    let mut imported = Vec::new();
    {
        let font = session.font();
        for letter in best_of_each(sheet) {
            let (x0, y0, x1, y1) = letter.ink;
            // Add a pixel of room on either side. The box marks where the ink
            // was found, and a thin stem may reach a little past it.
            let crop = (
                x0.saturating_sub(1),
                y0.saturating_sub(1),
                (x1 + 1).min(img.width().saturating_sub(1)),
                (y1 + 1).min(img.height().saturating_sub(1)),
            );
            // A box may ask for an advance of its own. Its drawing is then
            // centred in that advance rather than in the command's advance.
            let advance = letter.advance.unwrap_or(advance);
            let outline = trace_letter(img, crop, letter.baseline, scale, advance)?;
            if outline.is_empty() {
                continue;
            }
            let name = glyph_name(font, letter.ch);
            ops.extend(glyph_ops(font, name, vec![letter.ch], advance, outline));
            imported.push(json!({ "ch": letter.ch, "glyph": glyph_name(font, letter.ch) }));
        }
    }
    let n = imported.len();
    let reply = execute(
        session,
        Op::Batch {
            label: Some(format!("{verb} {n} letters")),
            ops,
        },
        dry_run,
    )?;
    Ok((imported, reply))
}

/// The ink of one crop, traced, as paths in the crop's own pixels, y down.
/// The function also returns the crop's top row in the sheet's coordinates.
/// The tracer is asked for ink on paper. It drops the paper, so the result is
/// the letter and its counters.
fn trace_ink(
    img: &image::GrayImage,
    area: (u32, u32, u32, u32),
) -> Result<(Vec<kurbo::BezPath>, u32, f64)> {
    let (x0, y0, x1, y1) = area;
    let pad = 2u32;
    let cx0 = x0.saturating_sub(pad);
    let cy0 = y0.saturating_sub(pad);
    let cx1 = (x1 + pad).min(img.width().saturating_sub(1));
    let cy1 = (y1 + pad).min(img.height().saturating_sub(1));
    let crop = image::imageops::crop_imm(img, cx0, cy0, cx1 - cx0 + 1, cy1 - cy0 + 1).to_image();

    // A letter set small has no strokes that the tracer can follow. Its
    // hairlines and serifs are a pixel wide and come back as noise. Enlarging
    // the crop first lets the tracer see them. It costs nothing on a sheet
    // that is already drawn large.
    let zoom = (TRACE_HEIGHT_PX / f64::from(crop.height()))
        .clamp(1.0, 6.0)
        .floor();
    let crop = if zoom > 1.0 {
        image::imageops::resize(
            &crop,
            (f64::from(crop.width()) * zoom) as u32,
            (f64::from(crop.height()) * zoom) as u32,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        crop
    };
    let (w, h) = (crop.width() as usize, crop.height() as usize);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for v in crop.as_raw() {
        rgba.extend_from_slice(&[*v, *v, *v, 255]);
    }

    let color_image = vtracer::ColorImage {
        pixels: rgba,
        width: w,
        height: h,
    };
    let config = vtracer::Config {
        // A sheet is ink on paper, so threshold it as ink on paper. The
        // threshold is the grey that best separates this letter's ink from its
        // paper (Otsu). `open_sheet` has already lifted the paper off evenly,
        // so one threshold works across the whole crop. A threshold against
        // the local mean would lose the inside of any evenly grey stroke wider
        // than its window. There the mean is the stroke itself, and the stem
        // comes back as its two edges.
        clustering: vtracer::Clustering::Binary,
        // Otsu counts its own threshold grey as ink, and the tracer keeps
        // only what is darker than its threshold, hence the added 1.
        binary_threshold: otsu_threshold(&crop).saturating_add(1),
        // No speckle filter, because the dot over an `і` is part of a letter.
        filter_speckle: 1,
        ..vtracer::Config::default()
    };
    let svg = config
        .build()
        .map_err(|e| Error::new(ErrorCode::Validation, format!("could not trace: {e}")))?
        .to_svg(&color_image)
        .map_err(|e| Error::new(ErrorCode::Validation, format!("could not trace: {e}")))?;
    Ok((traced_ink(&svg)?, cy0, zoom))
}

/// The ink paths of a traced crop of a sheet, in the image's own pixels. The
/// tracer paints paper and ink alike, and groups runs of one fill under a
/// `<g fill>`. A font needs only the ink. The ink's counters arrive as further
/// subpaths of those same paths.
fn traced_ink(svg: &str) -> Result<Vec<kurbo::BezPath>> {
    let mut paths = Vec::new();
    let mut group: Option<String> = None;
    let mut rest = svg;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|i| start + i + 1) else {
            break;
        };
        let tag = &rest[start..end];
        if tag.starts_with("<g") {
            group = svg_attr(tag, "fill");
        } else if tag.starts_with("</g") {
            group = None;
        } else if tag.starts_with("<path") {
            let fill = svg_attr(tag, "fill").or_else(|| group.clone());
            if let (Some(d), Some(fill)) = (svg_attr(tag, "d"), fill)
                && is_ink(&fill)
            {
                let path = kurbo::BezPath::from_svg(&d).map_err(|e| {
                    Error::new(
                        ErrorCode::Format,
                        format!("could not read the traced path: {e}"),
                    )
                })?;
                paths.push(path);
            }
        }
        rest = &rest[end..];
    }
    Ok(paths)
}

/// Four numbers out of `x,y,w,h`, the box syntax that a boxes file and `glyph
/// hint --box` share.
pub(crate) fn parse_box(spec: &str) -> Result<(f64, f64, f64, f64)> {
    let numbers: Vec<f64> = spec
        .split(',')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect();
    match numbers[..] {
        [x, y, w, h] if w > 0.0 && h > 0.0 && x >= 0.0 && y >= 0.0 => Ok((x, y, w, h)),
        _ => Err(
            Error::new(ErrorCode::Validation, format!("`{spec}` is not a box"))
                .with_hint("A box is x,y,w,h in pixels, e.g. 46,172,35,40."),
        ),
    }
}

/// One attribute of an SVG tag, e.g. the `d` or the `fill`.
fn svg_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    Some(rest[..rest.find('"')?].to_owned())
}

/// Whether a traced fill is ink rather than paper, that is, in the dark half
/// of the grey scale.
fn is_ink(fill: &str) -> bool {
    fn channels(hex: &str) -> Option<(u8, u8, u8)> {
        let two = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let one = |i: usize| u8::from_str_radix(&hex[i..i + 1].repeat(2), 16).ok();
        match hex.len() {
            6 => Some((two(0)?, two(2)?, two(4)?)),
            3 => Some((one(0)?, one(1)?, one(2)?)),
            _ => None,
        }
    }
    let Some((r, g, b)) = channels(fill.trim().trim_start_matches('#')) else {
        return false;
    };
    // Rec. 601 luma, which weighs the channels as the eye perceives darkness.
    0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b) < 128.0
}

/// How tall a letter should be before it is traced. Below this height, its
/// hairlines are a pixel of noise rather than a stroke.
const TRACE_HEIGHT_PX: f64 = 220.0;

/// One letter of a sheet, traced and placed: its outlines in the font's own
/// units, on the row's baseline and centred in the advance.
fn trace_letter(
    img: &image::GrayImage,
    area: (u32, u32, u32, u32),
    baseline: u32,
    scale: f64,
    advance: f64,
) -> Result<Vec<Contour>> {
    let (rings, top, zoom) = trace_ink(img, area)?;
    if rings.is_empty() {
        return Ok(Vec::new());
    }
    Ok(loveletter_font::outline_from_rings(
        &rings,
        &loveletter_font::Placement {
            // The crop was enlarged, so each of its pixels is a fraction of a
            // pixel of the sheet.
            scale: scale / zoom,
            advance,
            baseline: (f64::from(baseline) - f64::from(top)) * zoom,
        },
    ))
}

/// Otsu's method: the threshold that best separates the page's ink from its
/// paper. It copes with a photo's uneven lighting.
fn otsu_threshold(img: &image::GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for &p in img.as_raw() {
        hist[p as usize] += 1;
    }
    let total = (img.width() as u64) * (img.height() as u64);
    let mut sum = 0u64;
    for (i, &c) in hist.iter().enumerate() {
        sum += i as u64 * c;
    }
    let (mut sum_b, mut w_b) = (0u64, 0u64);
    let (mut best, mut best_var) = (128u8, -1f64);
    for (t, &count) in hist.iter().enumerate() {
        w_b += count;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as u64 * count;
        let m_b = sum_b as f64 / w_b as f64;
        let m_f = (sum - sum_b) as f64 / w_f as f64;
        let var = (w_b as f64 * w_f as f64) * (m_b - m_f) * (m_b - m_f);
        if var > best_var {
            best_var = var;
            best = t as u8;
        }
    }
    best
}

/// Grow every ink pixel into its neighbours, `iterations` times, so that a
/// letter's thin, disconnected strokes merge into one blob.
fn dilate(mask: &mut [bool], w: usize, h: usize, iterations: usize) {
    for _ in 0..iterations {
        let mut next = mask.to_vec();
        for y in 0..h {
            for x in 0..w {
                if mask[y * w + x] {
                    continue;
                }
                let mut touched = false;
                'neighbors: for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as isize + dx;
                        let ny = y as isize + dy;
                        if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                            continue;
                        }
                        if mask[ny as usize * w + nx as usize] {
                            touched = true;
                            break 'neighbors;
                        }
                    }
                }
                if touched {
                    next[y * w + x] = true;
                }
            }
        }
        mask.copy_from_slice(&next);
    }
}

/// Open a sheet as greyscale: dark ink on a light page, PNG or JPEG. While
/// reading the picture, `sheet::lift_ink` lifts the paper off the ink. A photo
/// of a yellowed, stained or unevenly lit page is therefore traced as the ink
/// on it.
pub(crate) fn open_sheet(file: &Path) -> Result<image::GrayImage> {
    let rgb = image::open(file)
        .map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read {}: {e}", file.display()),
            )
            .with_hint("Give a PNG or JPEG picture.")
        })?
        .to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    let (ink, _) = loveletter_font::sheet::lift_ink_rgb(rgb.as_raw(), w as usize, h as usize);
    image::GrayImage::from_raw(w, h, ink).ok_or_else(|| {
        Error::new(
            ErrorCode::Internal,
            format!("{} lost pixels on the way in", file.display()),
        )
    })
}

/// The tightest box around the ink inside a box. A box drawn around a letter
/// by hand leaves paper on every side. When the box holds no ink, the result
/// is the box itself.
fn ink_within(img: &image::GrayImage, area: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    let (x0, y0, x1, y1) = area;
    let mut tight: Option<(u32, u32, u32, u32)> = None;
    for y in y0..=y1 {
        for x in x0..=x1 {
            if img.get_pixel(x, y)[0] < 128 {
                tight = Some(match tight {
                    None => (x, y, x, y),
                    Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
                });
            }
        }
    }
    tight.unwrap_or(area)
}

/// A letter of a sheet whose character is known, and the place of its ink.
type KnownLetter = (char, (u32, u32, u32, u32));

/// Font units per pixel for a sheet whose letters are known. The scale maps
/// the sheet's own x-height, read from every letter on it, onto the font's
/// x-height. Each letter thus keeps the size that it was written at beside
/// the others. For a sheet that names no small letter and no capital, the
/// function falls back to its tallest row as the cap height.
fn line_scale(
    font: &loveletter_font::Font,
    letters: &[KnownLetter],
    rows: &[Vec<(u32, u32, u32, u32)>],
) -> f64 {
    let written: Vec<loveletter_font::sheet::WrittenLetter> = letters
        .iter()
        .map(|(ch, ink)| written_letter(Some(*ch), *ink))
        .collect();
    loveletter_font::sheet::WritingLine::read(&written)
        .units_per_pixel(&font.metrics)
        .unwrap_or_else(|| sheet_scale(font, rows))
}

fn written_letter(
    ch: Option<char>,
    ink: (u32, u32, u32, u32),
) -> loveletter_font::sheet::WrittenLetter {
    loveletter_font::sheet::WrittenLetter {
        ch,
        top: f64::from(ink.1),
        bottom: f64::from(ink.3),
    }
}

/// The glyph that a character goes into: the glyph that already carries it, or
/// a new glyph named by the character itself.
fn glyph_name(font: &loveletter_font::Font, ch: char) -> String {
    font.ordered_glyphs()
        .find(|g| g.unicodes.contains(&ch))
        .map(|g| g.name.clone())
        .unwrap_or_else(|| loveletter_font::glyph_name_for(ch))
}

/// The ops that put one traced letter into the font. They add the glyph if no
/// glyph carries the character, bake it, and set the traced outline. The
/// caller puts them in one batch, so a whole sheet is one undo step.
fn glyph_ops(
    font: &loveletter_font::Font,
    name: String,
    unicodes: Vec<char>,
    advance: f64,
    outline: Vec<Contour>,
) -> Vec<Op> {
    let mut ops = Vec::new();
    if !font.glyphs.contains_key(&name) {
        ops.push(Op::AddGlyph {
            name: name.clone(),
            unicodes,
            advance,
        });
    }
    if !font.glyphs.get(&name).is_some_and(|g| g.baked) {
        ops.push(Op::Bake {
            glyph: name.clone(),
        });
    }
    ops.push(Op::SetOutline {
        glyph: name,
        outline,
    });
    ops
}

/// The scale, in font units per pixel, for a sheet's letters. The tallest row
/// on the page is read as the font's cap height. Every other row keeps its
/// proportion to that row, so a row of lowercase stays smaller than the capitals.
fn sheet_scale(font: &loveletter_font::Font, rows: &[Vec<(u32, u32, u32, u32)>]) -> f64 {
    let cap = if font.metrics.cap_height > 0.0 {
        font.metrics.cap_height
    } else {
        0.7 * f64::from(font.metrics.upm)
    };
    let tallest = rows
        .iter()
        .filter_map(|row| row_height(row))
        .max_by(f64::total_cmp)
        .unwrap_or(0.0);
    if tallest > 0.0 { cap / tallest } else { 1.0 }
}

/// How tall a row's letters are, taken from the median letter. A single tall
/// letter or a stray dot then cannot set the scale for the page on its own.
fn row_height(row: &[(u32, u32, u32, u32)]) -> Option<f64> {
    let mut heights: Vec<u32> = row.iter().map(|b| b.3 - b.1 + 1).collect();
    heights.sort_unstable();
    heights.get(heights.len() / 2).map(|h| f64::from(*h))
}

/// Where a row stands: the bottom that most of its letters share.
fn row_baseline(row: &[(u32, u32, u32, u32)]) -> u32 {
    let mut bottoms: Vec<u32> = row.iter().map(|b| b.3).collect();
    bottoms.sort_unstable();
    bottoms.get(bottoms.len() / 2).copied().unwrap_or(0)
}

/// What the platform's letter reader found in a picture: the lines that it
/// found, each with the text that it read and the box that holds the text.
/// The boxes are in image pixels, with the origin at the top left.
#[derive(Debug, serde::Deserialize)]
struct SheetRead {
    width: usize,
    height: usize,
    lines: Vec<ReadLine>,
}

#[derive(Debug, serde::Deserialize)]
struct ReadLine {
    text: String,
    #[serde(rename = "box")]
    bounds: [f64; 4],
}

/// The platform's letter reader, if this build has one. The search tries an
/// explicit path first, then the folder of this binary (where a workspace
/// build puts the reader), then the PATH.
fn ocr_helper() -> Option<PathBuf> {
    loveletter_compile::legibility::reader()
}

/// Ask the platform's letter reader what letters a picture holds.
fn read_letters(file: &Path, languages: Option<&str>) -> Result<SheetRead> {
    let helper = ocr_helper().ok_or_else(|| {
        Error::new(
            ErrorCode::Io,
            "the letter reader `loveletter-ocr` is not here",
        )
        .with_hint(
            "Build it with `cargo build -p loveletter-ocr`, \
             or set LOVELETTER_OCR to its path.",
        )
    })?;
    let mut command = std::process::Command::new(&helper);
    command.arg(file);
    if let Some(languages) = languages {
        command.args(["--languages", languages]);
    }
    let out = command.output().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot run {}: {e}", helper.display()),
        )
        .with_hint(
            "Where there is no reader, name the sheet's letters in order with \
             `font scan --letters`.",
        )
    })?;
    if !out.status.success() {
        // The reader's words are for people. The reason that it states on
        // a line of its own goes to the agent as a code.
        let said = String::from_utf8_lossy(&out.stderr);
        let why = loveletter_compile::legibility::reader_words(&said);
        let mut error = Error::new(
            ErrorCode::Validation,
            format!(
                "{} could not read {}: {why}",
                helper.display(),
                file.display()
            ),
        )
        .with_hint(
            "Where there is no reader, name the sheet's letters in order with \
             `font scan --letters`.",
        );
        if let Some(reason) = loveletter_compile::legibility::reader_stopped(&said) {
            error = error.with_detail("recogniser", reason);
        }
        return Err(error);
    }
    serde_json::from_slice(&out.stdout).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("the reader's reply is not readable: {e}"),
        )
    })
}

/// Crop one blob out of the sheet and write it as a PNG, with a little
/// padding so the letter is not cut off.
fn crop_to_png(
    img: &image::GrayImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    out: &Path,
) -> Result<()> {
    let pad = 8u32;
    let x0 = x0.saturating_sub(pad);
    let y0 = y0.saturating_sub(pad);
    let x1 = (x1 + pad).min(img.width().saturating_sub(1));
    let y1 = (y1 + pad).min(img.height().saturating_sub(1));
    let crop = image::imageops::crop_imm(img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    crop.save(out).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })?;
    Ok(())
}

/// Extract `<path>` elements with a flat `fill` from an SVG, one colour
/// layer per path, in document order. Gradients and transforms are left for
/// COLR v1.
fn svg_layers(svg: &str) -> Result<Vec<ColorLayer>> {
    let mut layers = Vec::new();
    for (i, _) in svg.match_indices("<path").collect::<Vec<_>>() {
        let end = svg[i..].find('>').map(|j| i + j + 1).unwrap_or(svg.len());
        let attrs = &svg[i..end];
        let attr = |name: &str| -> Option<String> {
            let needle = format!("{name}=\"");
            let start = attrs.find(&needle)? + needle.len();
            let rest = &attrs[start..];
            let end = rest.find('"')?;
            Some(rest[..end].to_owned())
        };
        let (Some(d), Some(fill)) = (attr("d"), attr("fill")) else {
            continue;
        };
        let color = Color::from_hex(&fill).ok_or_else(|| {
            Error::new(
                ErrorCode::Validation,
                format!("path {i} has an unreadable fill `{fill}`"),
            )
            .with_hint("Use a hex colour like #FF0000.")
        })?;
        layers.push(ColorLayer::solid(color, vec![Contour { path: SvgPath(d) }]));
    }
    Ok(layers)
}

fn parse_unicode(s: &str) -> Result<char> {
    loveletter_font::parse_code_point(s)
}

fn parse_enum<T: DeserializeOwned>(what: &str, s: &str) -> Result<T> {
    serde_json::from_value(Value::String(s.to_owned())).map_err(|_| {
        Error::new(
            ErrorCode::Validation,
            format!("`{s}` is not a known {what}"),
        )
    })
}

/// What the tool is, who made it, where it lives, and which versions are
/// running. The GUI's About window shows exactly this and nothing more.
pub const APP_NAME: &str = "Loveletter";
pub const APP_AUTHOR: &str = "Vladimir \"nettsundere\" Kiselev";
/// `repository` in the workspace's `Cargo.toml`, which every crate inherits.
pub const APP_REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub const APP_DESCRIPTION: &str = "A font design tool for humans and AI harnesses.";

/// The digest of a built-in template as this build ships it: sixteen hex
/// characters of the SHA-256 of its text. A build that carries another drawing
/// of a template shows another digest. An agent that reads the reply can
/// therefore tell which drawings the font was made from.
pub fn template_digest(name: &str) -> Option<String> {
    use sha2::Digest;
    loveletter_font::template::source(name)
        .map(|text| hex::encode(&sha2::Sha256::digest(text.as_bytes())[..8]))
}

/// Every built-in template's digest, by name.
fn template_digests() -> serde_json::Map<String, Value> {
    loveletter_font::template::NAMES
        .iter()
        .filter_map(|n| template_digest(n).map(|d| ((*n).to_owned(), Value::String(d))))
        .collect()
}

pub fn version() -> Result<Value> {
    Ok(json!({
        "name": APP_NAME,
        "author": APP_AUTHOR,
        "repository": APP_REPOSITORY,
        "description": APP_DESCRIPTION,
        "version": env!("CARGO_PKG_VERSION"),
        "font": loveletter_font::VERSION,
        // The version of the kerning measure. A font that another version
        // kerned keeps its table until `kern auto` is run again.
        "kern_measure": loveletter_font::KERN_MEASURE,
        // The version of the join engine. When another version drew a font's
        // joined forms, its joins are stale until `font join on` is run again.
        "join_engine": loveletter_font::JOIN_ENGINE,
        "draw_engine": loveletter_font::DRAW_ENGINE,
        // The version of the Han layout rule. A character that another
        // version laid out stays as it was until `glyph compose --stale`.
        "layout_engine": loveletter_font::LAYOUT_ENGINE,
        // The newest font format that this build reads and writes.
        "format": loveletter_format::FORMAT_VERSION,
        // Each built-in template's drawings as this build ships them. The
        // digest changes when the template's text changes, so the reply of a
        // build that carries yesterday's drawings shows a different digest.
        "templates": template_digests(),
        // A stamp of the code that makes fonts. The numbers above move only
        // when a person raises them; these move with any change to the
        // code, so a font kept between runs (the UI scenarios' test fonts)
        // can name the code that made it.
        "sources": {
            "font": loveletter_font::SOURCES,
            "format": loveletter_format::SOURCES,
            "cli": env!("LOVELETTER_CLI_SOURCES"),
        },
    }))
}

/// A row of the command table as `schema` prints it: the row itself, and
/// the command's arguments as the parser defines them.
#[derive(Debug, serde::Serialize)]
pub struct CommandRow {
    #[serde(flatten)]
    pub info: &'static CommandInfo,
    /// Every argument that the command takes besides the flags that every
    /// command takes (`global_arguments`), in the order that `--help` lists
    /// them. A form for the command can be drawn from these alone.
    pub arguments: Vec<crate::arguments::Argument>,
    /// The groups of arguments that limit what the command takes: one of
    /// them needed, or one at most.
    pub groups: Vec<crate::arguments::Group>,
}

fn command_rows() -> Vec<CommandRow> {
    COMMANDS
        .iter()
        .map(|info| {
            let described = crate::arguments::arguments_of(info.name).unwrap_or_default();
            CommandRow {
                info,
                arguments: described.arguments,
                groups: described.groups,
            }
        })
        .collect()
}

pub fn schema() -> Result<Value> {
    let to = |s: schemars::Schema| to_value(&s);
    let mut v = json!({
        "op": to(schemars::schema_for!(Op))?,
        "reply": to(schemars::schema_for!(Reply))?,
        "error": to(schemars::schema_for!(Error))?,
        // The boxes file that `font import-glyphs --annotations` reads and the
        // `boxes` commands edit.
        "boxes": to(schemars::schema_for!(Boxes))?,
        // What `font legibility` replies.
        "legibility": to(schemars::schema_for!(loveletter_font::legibility::Legibility))?,
        // What `font reading sheets` and `font reading score` reply, and the
        // key that the sheets are written with.
        "reading_sheets": to(schemars::schema_for!(crate::reading_sheets::ReadingSheets))?,
        "reading_score": to(schemars::schema_for!(crate::reading_sheets::ReadingScore))?,
        "reading_key": to(schemars::schema_for!(loveletter_font::blind_reading::ReadingKey))?,
        // `legibility` in what `glyph review` replies: how well the reader
        // read the glyph alone and in the test words that contain it, or why
        // it was not read.
        "glyph_legibility": to(schemars::schema_for!(loveletter_font::legibility::GlyphLegibility))?,
        // What `font join check`, `font join marks` and `font join learn` reply.
        "join_check": to(schemars::schema_for!(loveletter_font::cursive::JoinCheck))?,
        // What `font join connect` replies.
        "join_connect": to(schemars::schema_for!(loveletter_font::cursive::JoinConnect))?,
        "join_marks": to(schemars::schema_for!(loveletter_font::join_marks::JoinMarks))?,
        "join_learned": to(schemars::schema_for!(loveletter_font::join_marks::Learned))?,
        // What `font hint check` replies. `font build` replies the same under
        // `hinting`, without the per-glyph rows.
        "hinting": to(schemars::schema_for!(loveletter_compile::hinting::HintReport))?,
        // What `glyph copy` replies, beside `from` and the op's `reply`.
        "glyph_copy": to(schemars::schema_for!(loveletter_font::glyph_copy::Copied))?,
        // Each of `parts` in what `glyph show`, `glyph add-part` and `glyph
        // set-components` reply: how a component is drawn, and why.
        "part_drawing": to(schemars::schema_for!(loveletter_font::parts::PartDrawing))?,
        // Each of `baked_marks` in what `glyph show` replies for a baked
        // glyph, and of `moved_marks` in what `glyph set-anchors` replies:
        // a mark drawn into the outline, with the anchor that moves it.
        "baked_mark": to(schemars::schema_for!(loveletter_font::mark_seating::BakedMark))?,
        "moved_mark": to(schemars::schema_for!(loveletter_font::mark_seating::MovedMark))?,
        // What `glyph compose` replies and each of `characters` in what
        // `font compose` replies: one character composed, or not, and why.
        "composition": to(schemars::schema_for!(loveletter_font::han_compose::Composed))?,
        // What `glyph compose-from-letter` replies: one glyph built from
        // another letter's strokes, the tweaks applied, and whether it was
        // added, replaced or left alone.
        "compose_from_letter": to(schemars::schema_for!(loveletter_font::compose_from_letter::Composed))?,
        "hangul_syllable": to(schemars::schema_for!(loveletter_font::hangul::Syllable))?,
        // `han_style` in what `font info` and `glyph show` reply: the face in
        // which the pen draws the Han stroke kinds, and which pen draws each.
        "han_style": to(schemars::schema_for!(loveletter_font::stroke_role::HanStyle))?,
        // What `font balance` replies.
        "han_balance": to(schemars::schema_for!(loveletter_font::han_balance::BalanceChange))?,
        // What `font proof` replies, and `size` in what `font build` replies.
        "proof": to(schemars::schema_for!(loveletter_render::ProofReport))?,
        "size": to(schemars::schema_for!(loveletter_compile::size_budget::SizeReport))?,
        // Each of `installed_older` in what `font build` replies: an older
        // copy of the same family and style installed on the system.
        "installed_copy": to(schemars::schema_for!(loveletter_compile::installed_copies::InstalledCopy))?,
        // `frequency` in what `font coverage` and `font score` reply: the Han
        // frequency bands, and the characters that the font lacks in each band.
        "han_frequency": to(schemars::schema_for!(loveletter_font::han_frequency::HanFrequency))?,
        // What `font join readiness` replies, and `capitals` in what `font
        // join on` replies.
        "join_readiness": to(schemars::schema_for!(loveletter_font::join_readiness::Readiness))?,
        "capital_reading": to(schemars::schema_for!(loveletter_compile::joined_capitals::CapitalReading))?,
        // What `font pen advice` replies.
        "pen_advice": to(schemars::schema_for!(loveletter_font::pen_advice::PenAdvice))?,
        // Each of `applied`, `changed` and `skipped` in what `font rebuild`
        // replies: one history entry and what became of it.
        "rebuilt_entry": to(schemars::schema_for!(loveletter_font::rebuild::RebuiltEntry))?,
        // What `kern reference` replies: the references that were read, which
        // of them vote, and the default voice that their medians make.
        "kern_reference": to(schemars::schema_for!(loveletter_compile::kern_reference::ReferenceSet))?,
        // What `kern try` replies: the pair at each candidate value, as the
        // measure reads it (`pair_white` is one reading). Also what `kern
        // compare` replies: for each pair, the white between its letters divided
        // by the white between two stems, against the references' median.
        "pair_white": to(schemars::schema_for!(loveletter_font::PairWhite))?,
        "kern_try": to(schemars::schema_for!(crate::kern_trial::KernTry))?,
        "kern_compare": to(schemars::schema_for!(crate::kern_trial::KernCompare))?,
        // `trial_kerns` in what `render text --kern` replies.
        "trial_kern": to(schemars::schema_for!(crate::kern_trial::TrialKern))?,
        // `lines` and `columns` in what `print phrases` replies: the phrases
        // that the sample page sets, and why. Each of `styles` in what
        // `print sample` replies is one of these with its `style` and `pages`.
        "sample_phrases": to(schemars::schema_for!(loveletter_font::sample_page::SamplePhrases))?,
        "sample_style": to(schemars::schema_for!(loveletter_render::StyleSample))?,
        // `paper` in what `print sample` replies.
        "paper": to(schemars::schema_for!(loveletter_render::Paper))?,
        // Each of `printers` in what `print printers` replies, beside its
        // `default`; and `status` and `alerts` of `printer` in what `print
        // sample --printer` replies.
        "printer_state": to(schemars::schema_for!(loveletter_render::PrinterState))?,
        "commands": command_rows(),
    });
    // Set apart from the list above, which has as many entries as one `json!`
    // can expand.
    // What `glyph compose` replies without --ids: the characters laid out
    // again from the structures that they keep.
    v["compose_again"] = to(schemars::schema_for!(
        loveletter_font::han_compose::ComposedAgain
    ))?;
    // The structure operators that `glyph compose --operator` takes by name
    // (`above_to_below`) or by symbol (⿱).
    v["operator"] = to(schemars::schema_for!(
        loveletter_font::han_structure::Operator
    ))?;
    // What `batch --commands` replies: each command's own reply, and what
    // each style saved.
    v["batch_commands"] = to(schemars::schema_for!(crate::batch_commands::BatchReply))?;
    // What `render rows` replies: the picture and its rows.
    v["render_rows"] = to(schemars::schema_for!(crate::text_rows::TextRows))?;
    // What `font reading read` replies: the sheets read, those that failed,
    // and the score.
    v["reading_read"] = to(schemars::schema_for!(crate::run_reader::ReadingRead))?;
    v["part_ink"] = to(schemars::schema_for!(loveletter_font::part_ink::PartInk))?;
    // What `font redraw` replies, beside the op's `reply`, `sheet` when a
    // sheet was asked for, and `next_step`.
    v["redraw"] = to(schemars::schema_for!(loveletter_font::redraw::Redrawn))?;
    // What `font weight-policy` replies: the policy, the band of pen scales
    // under even colour, and whether the review checks the colour.
    v["weight_policy"] = to(schemars::schema_for!(
        loveletter_font::weight_policy::WeightPolicyReport
    ))?;
    // Each of `overrides` in what `glyph override add|list|clear` reply and of
    // `override_states` in what `glyph show` replies; `added` in what `glyph
    // override add` replies; each of `dropped_overrides` in the reply of a
    // change that reshaped the strokes that overrides were anchored to.
    v["override_state"] = to(schemars::schema_for!(
        loveletter_font::outline_overrides::OverrideState
    ))?;
    v["override_added"] = to(schemars::schema_for!(
        loveletter_font::outline_overrides::Added
    ))?;
    v["dropped_override"] = to(schemars::schema_for!(
        loveletter_font::outline_overrides::DroppedOverride
    ))?;
    // The flags that every command takes, described as each command's own
    // `arguments` are.
    v["global_arguments"] = to_value(&crate::arguments::global_arguments())?;
    // `absorbed` in what `glyph override absorb` replies, and `fitted` in
    // what `glyph fit-skeleton` replies.
    v["override_absorbed"] = to(schemars::schema_for!(
        loveletter_font::skeleton_fit::Absorbed
    ))?;
    v["skeleton_fitted"] = to(schemars::schema_for!(loveletter_font::skeleton_fit::Fitted))?;
    // Each of `points` in what `glyph override list --points` replies.
    v["outline_point"] = to(schemars::schema_for!(
        loveletter_font::outline_overrides::OutlinePoint
    ))?;
    // What `font release-web` replies, and what it replies with --dry-run.
    v["release_web"] = to(schemars::schema_for!(
        loveletter_compile::web_release::WebRelease
    ))?;
    v["release_web_plan"] = to(schemars::schema_for!(
        loveletter_compile::web_release::WebReleasePlan
    ))?;
    Ok(v)
}

fn font_new(
    dir: &Path,
    family: &str,
    style: &str,
    upm: u16,
    template: &str,
    monospace: Option<f64>,
    proportions: loveletter_font::template::FontProportions,
) -> Result<Value> {
    // The command takes a folder and names the files after the family. A
    // path that names a file of a font made a folder of that name, and only
    // the next command failed, saying "Is a directory" (2026-11-22).
    if let Some(kind) = dir
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| e == "designspace" || e == "ufo")
    {
        let folder = dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`font new` takes the folder to make the font in, and {} names a .{kind} file",
                dir.display()
            ),
        )
        .with_hint(format!(
            "Name the folder: `loveletter font new {} --family {family}`. The files take the family's name ({family}.designspace and {family}-{style}.ufo).",
            folder.display()
        )));
    }
    let metrics = Metrics {
        upm,
        ..Metrics::default()
    };
    let template = match template {
        "none" | "" => None,
        name => Some(loveletter_font::template::builtin(name)?),
    };
    let mut font = loveletter_font::Font::from_template_in(
        family,
        style,
        metrics,
        template.as_ref(),
        proportions,
    )?;
    // Without a template, there are no letters to redraw, so the lines are
    // simply the ones that the proportions give.
    if template.is_none()
        && let Some(lines) = proportions.metrics(&font.metrics)
    {
        font.metrics = lines;
    }
    if monospace.is_some() {
        font.set_monospace(monospace)?;
    }
    let store = UfoStore::create(dir, &font)?;
    if let Some(ds) = store.designspace_path() {
        loveletter_font::RecentFonts::update(|r| r.add(ds))?;
    }
    Ok(json!({
        "designspace": store.designspace_path().map(|p| p.display().to_string()),
        "ufo": store.ufo_path().display().to_string(),
        "info": info_reply(&font.info),
        "metrics": font.metrics,
        "template": font.template,
        // The template's drawings as this build ships them (see `version`).
        "template_digest": template_digest(&font.template),
        "monospace": font.monospace,
        "counts": counts(&font),
    }))
}

/// `glyph measure --across`: the ink that a level line crosses at each
/// height named, under `across`; nothing when no height is named.
fn insert_across(
    row: &mut serde_json::Map<String, Value>,
    glyph: &Glyph,
    heights: &[f64],
) -> Result<()> {
    if heights.is_empty() {
        return Ok(());
    }
    let across = heights
        .iter()
        .map(|y| loveletter_font::ink_across(glyph, *y))
        .collect::<Result<Vec<_>>>()?;
    row.insert("across".into(), to_value(&across)?);
    Ok(())
}

/// `font import-ttf`: read a shipping font in as a font of its own.
fn font_import_ttf(
    path: &Path,
    out: &Path,
    family: Option<&str>,
    style: Option<&str>,
    face: u32,
) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
        .with_hint("Name a built font file: .ttf, .otf or .ttc.")
    })?;
    let imported = loveletter_compile::import_ttf(&bytes, face, None, family, style)?;
    let store = UfoStore::create(out, &imported.font)?;
    if let Some(ds) = store.designspace_path() {
        loveletter_font::RecentFonts::update(|r| r.add(ds))?;
    }
    Ok(json!({
        "designspace": store.designspace_path().map(|p| p.display().to_string()),
        "ufo": store.ufo_path().display().to_string(),
        "info": info_reply(&imported.font.info),
        "metrics": imported.font.metrics,
        "glyphs": imported.glyphs,
        "uncoded": imported.uncoded,
        "pairs": imported.pairs,
        "source": {
            "path": path.display().to_string(),
            "face": face,
            "family": imported.family,
            "style": imported.style,
        },
        "counts": counts(&imported.font),
        "note": imported.note,
    }))
}

/// The words of `--words-file`, with their counts. Without the flag, there are none.
fn words_of(path: Option<&Path>) -> Result<Vec<(String, u32)>> {
    match path {
        Some(path) => Ok(loveletter_font::count_words(
            &std::fs::read_to_string(path).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", path.display()),
                )
                .with_hint("Pass --words-file with a text file in the font's script.")
            })?,
        )),
        None => Ok(Vec::new()),
    }
}

/// The model that a kerning run uses. With `--like`, the model uses a
/// reference's voice, and the same change sets that voice on the font.
/// Otherwise it uses the font's own effective voice. Returns the model, the
/// voice, where the voice came from, and the op that keeps it, if any.
fn kern_model_for(
    font: &loveletter_font::Font,
    like: Option<&Path>,
    face: u32,
) -> Result<(
    loveletter_font::KernModel,
    loveletter_font::Voice,
    loveletter_font::VoiceSource,
    Vec<Op>,
)> {
    match like {
        Some(path) => {
            let bytes = std::fs::read(path).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", path.display()),
                )
                .with_hint("Name a built font file to kern like: .ttf, .otf or .ttc.")
            })?;
            let fit = loveletter_compile::voice_like(&bytes, face, font)?;
            let (voice, pairs) = (fit.voice, fit.pairs);
            Ok((
                loveletter_font::KernModel::default().voiced(&voice),
                voice,
                loveletter_font::VoiceSource::Fitted { pairs, text: None },
                vec![Op::SetVoice { voice: Some(voice) }],
            ))
        }
        None => {
            let (m, v, s) = loveletter_font::effective_model(font)?;
            Ok((m, v, s, Vec::new()))
        }
    }
}

/// Kerned pairs in the form that a reply lists them.
fn kern_pairs_json(pairs: &[(String, String, f64)]) -> Vec<Value> {
    pairs
        .iter()
        .map(|(l, r, v)| json!({ "left": l, "right": r, "value": v }))
        .collect()
}

/// The name of a kerning run in the history.
fn kern_label(pairs: usize, from_words: bool, like: Option<&Path>) -> String {
    if from_words {
        return format!("kern {pairs} pairs from words");
    }
    match like.and_then(|p| p.file_name()) {
        Some(name) => format!("kern {pairs} pairs like {}", name.to_string_lossy()),
        None => format!("kern {pairs} pairs"),
    }
}

/// The state of the font's kerning. It is one of three:
/// - it follows the shapes;
/// - it is stopped;
/// - it waits for `kern auto`, because another version of the measure made its
///   table (`version` reports this tool's version as `kern_measure`). Then
///   `waits` gives the reason and the next step.
///
/// `run` records how `kern auto` last kerned the whole font, and by which measure.
fn kerning_json(font: &loveletter_font::Font) -> Value {
    let state = loveletter_font::KerningState::of(font);
    let mut v = json!({
        "state": kerning_state_name(state),
        "follows": state.follows(),
        "run": font.auto_kerning,
    });
    if let Some(waits) = kerning_waits_json(font) {
        v["waits"] = waits;
    }
    v
}

/// The state of the font's joins. It is one of three:
/// - the letters stand apart;
/// - this tool's join engine drew the joined forms;
/// - another join engine drew them (`version` reports this tool's engine as
///   `join_engine`). The forms are then stale until `font join on` draws them
///   again, and the reply gives the reason and the next step.
fn joins_json(font: &loveletter_font::Font) -> Value {
    let state = loveletter_font::JoinState::of(font);
    let mut v = json!({
        "state": match state {
            loveletter_font::JoinState::Apart => "apart",
            loveletter_font::JoinState::Current => "current",
            loveletter_font::JoinState::Stale { .. } => "stale",
        },
        "stale": state.stale(),
        "engine": loveletter_font::JOIN_ENGINE,
    });
    if let loveletter_font::JoinState::Stale { drawn_by, .. } = state {
        v["drawn_by"] = json!(drawn_by);
        v["message"] = json!(state.stale_because());
        v["next_step"] = json!(loveletter_font::JOINS_STALE_HINT);
    }
    v
}

/// `joins` for a reply about the joins (`font join check`, `font join
/// readiness`). It is present only when the joins are stale, so the reply for
/// a sound font carries nothing extra.
fn add_stale_joins(reply: &mut Value, font: &loveletter_font::Font) {
    if let Value::Object(m) = reply
        && loveletter_font::JoinState::of(font).stale()
    {
        m.insert("joins".into(), joins_json(font));
    }
}

fn kerning_state_name(state: loveletter_font::KerningState) -> &'static str {
    match state {
        loveletter_font::KerningState::Follows => "follows",
        loveletter_font::KerningState::Stopped => "stopped",
        loveletter_font::KerningState::Waits { .. } => "waits",
    }
}

/// Why the font's kerning waits, and the next step. The reply also gives the
/// version of the measure that made its table, and this tool's version.
/// `None` unless the kerning waits.
fn kerning_waits_json(font: &loveletter_font::Font) -> Option<Value> {
    let state = loveletter_font::KerningState::of(font);
    let message = state.waits_because()?;
    let loveletter_font::KerningState::Waits { made_by, measure } = state else {
        return None;
    };
    Some(json!({
        "message": message,
        "hint": loveletter_font::KERNING_WAITS_HINT,
        "made_by": made_by,
        "measure": measure,
    }))
}

fn voice_json(voice: &loveletter_font::Voice, source: loveletter_font::VoiceSource) -> Value {
    let (source, learned) = match source {
        loveletter_font::VoiceSource::Set => ("set", None),
        loveletter_font::VoiceSource::Fitted { pairs, text } => ("fitted", Some((pairs, text))),
        loveletter_font::VoiceSource::Plain => ("plain", None),
    };
    // The fraction of the pull by which each kind of pair is kerned, in this voice.
    let shares = loveletter_font::KernModel::default().voiced(voice);
    let share = |kind| (shares.share(kind) * 1000.0).round() / 1000.0;
    let mut v = json!({
        "capitals": voice.capitals,
        "capital_lower": voice.capital_lower,
        "lowercase": voice.lowercase,
        "lower_capital": voice.lower_capital,
        "punctuation": voice.punctuation,
        "shares": {
            "capitals": share(loveletter_font::PairKind::Capitals),
            "capital_lower": share(loveletter_font::PairKind::CapitalLower),
            "lowercase": share(loveletter_font::PairKind::Lowercase),
            "lower_capital": share(loveletter_font::PairKind::LowerCapital),
            "punctuation_low": share(loveletter_font::PairKind::MarkLow),
            "punctuation_mid": share(loveletter_font::PairKind::MarkMid),
            "punctuation_high": share(loveletter_font::PairKind::MarkHigh),
        },
        "source": source,
    });
    // The data that a fitted voice learned from: the pairs of glyphs that the
    // hand pairs kern in text, and their fraction of the gaps in the text.
    if let (Some((pairs, text)), Value::Object(m)) = (learned, &mut v) {
        m.insert("pairs".into(), Value::from(pairs));
        if let Some(text) = text {
            m.insert("text".into(), Value::from(text));
        }
    }
    v
}

/// The reference marks that a font keeps, as `kern reference marks` lists them.
/// Each mark holds a verdict, the owner's words, who made it, and whether the
/// marked file has changed since.
fn reference_marks_json(font: &loveletter_font::Font) -> Vec<Value> {
    font.reference_marks
        .iter()
        .map(|m| {
            let stale =
                loveletter_compile::kern_reference::content_of(std::path::Path::new(&m.font))
                    .is_some_and(|content| !m.content.is_empty() && content != m.content);
            json!({
                "font": m.font,
                "verdict": m.verdict,
                "note": m.note,
                "actor": m.actor,
                "stale": stale,
            })
        })
        .collect()
}

/// Glyph counts by status: the same numbers that the status line of every
/// surface shows.
fn counts(font: &loveletter_font::Font) -> Value {
    let count = |s: GlyphStatus| font.glyphs.values().filter(|g| g.status == s).count();
    json!({
        "total": font.glyphs.len(),
        "placeholder": count(GlyphStatus::Placeholder),
        "derived": count(GlyphStatus::Derived),
        "designed": count(GlyphStatus::Designed),
        "baked": font.glyphs.values().filter(|g| g.baked).count(),
    })
}

/// `font info`, with the name and length of the frequency list that the font
/// keeps, when it keeps one.
fn with_frequency_list(font: &loveletter_font::Font, mut v: Value) -> Value {
    if let Some(saved) = crate::coverage::saved_summary(font) {
        v["frequency_list"] = saved;
    }
    v
}

fn font_command(session: &mut Session<UfoStore>, cmd: FontCommand, dry_run: bool) -> Result<Value> {
    let font = session.font();
    match cmd {
        FontCommand::New { .. } | FontCommand::ImportTtf { .. } => {
            unreachable!("handled before opening a session")
        }
        FontCommand::Styles => font_styles(session),
        FontCommand::Features { action: None } => Ok(crate::alternates::features_reply(font)),
        FontCommand::Vertical { state } => {
            crate::vertical::vertical(session, state == VerticalState::On, dry_run)
        }
        FontCommand::Proportional { state } => {
            crate::vertical::proportional(session, state == VerticalState::On, dry_run)
        }
        FontCommand::Locales => Ok(crate::locale_forms::locales_reply(font)),
        FontCommand::Features {
            action: Some(FeaturesCommand::Add { features }),
        } => crate::alternates::add_features(session, &features, dry_run),
        FontCommand::AddStyle {
            name,
            location,
            from,
            weight,
        } => {
            let weight = match weight.as_deref().map(str::trim) {
                None => loveletter_format::StyleWeight::FromPlace,
                Some(w) if w.eq_ignore_ascii_case("keep") => loveletter_format::StyleWeight::Keep,
                Some(w) => {
                    loveletter_format::StyleWeight::At(loveletter_font::weight::parse_weight(w)?)
                }
            };
            let location: std::collections::BTreeMap<String, f64> = match location {
                None => {
                    let mut place = loveletter_format::suggested_style_location(&name);
                    if let loveletter_format::StyleWeight::At(w) = weight {
                        place.insert("Weight".to_owned(), f64::from(w));
                    }
                    place
                }
                Some(text) if text.trim_start().starts_with(['{', '@']) => {
                    json_arg("location", &text)?
                }
                Some(text) => loveletter_format::parse_style_location(&text)?,
            };
            let Some(ds) = session.store().designspace_path() else {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "a lone UFO has no family to add a style to",
                )
                .with_hint("Open the font through its .designspace (`font new` makes one)."));
            };
            if dry_run {
                let change = loveletter_format::weight_change_for(
                    ds,
                    &name,
                    &location,
                    from.as_deref(),
                    weight,
                )?;
                return Ok(json!({
                    "dry_run": true,
                    "style": name,
                    "location": location,
                    "weight": change,
                }));
            }
            let actor = session.actor().to_owned();
            let added = loveletter_format::add_style_at_weight(
                ds,
                &name,
                &location,
                from.as_deref(),
                weight,
                &actor,
                &std::sync::atomic::AtomicBool::new(false),
            )?
            .ok_or_else(|| Error::new(ErrorCode::Internal, "adding the style was called off"))?;
            Ok(json!({
                "added": added.added,
                "axes_added": added.axes,
                "weight": added.weight,
                "italic_angle": added.italic_angle,
                "han_evened": added.han_evened,
                "id": added.entry,
                "undo": format!("loveletter undo --id {}", added.entry),
            }))
        }
        FontCommand::RemoveStyle { name } => {
            let Some(ds) = session.store().designspace_path() else {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "a lone UFO has no family to remove a style from",
                ));
            };
            if dry_run {
                let removed = loveletter_format::removal(ds, &name)?;
                return Ok(json!({ "dry_run": true, "style": removed.style, "removed": removed }));
            }
            let actor = session.actor().to_owned();
            let done = UfoStore::remove_style(ds, &name, &actor)?;
            Ok(json!({
                "removed": done.style.style,
                "axes_removed": done.axes,
                "files_kept_at": done.kept_at.display().to_string(),
                "id": done.entry,
                "undo": format!("loveletter undo --id {}", done.entry),
            }))
        }
        FontCommand::RenameStyle { old, new } => {
            let Some(ds) = session.store().designspace_path().map(Path::to_path_buf) else {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "a lone UFO has no family whose style could be renamed",
                )
                .with_hint(
                    "Open the font through its .designspace, or use `font set-info --style`.",
                ));
            };
            if dry_run {
                return Ok(json!({ "dry_run": true, "renamed": old, "to": new }));
            }
            let actor = session.actor().to_owned();
            let renamed = UfoStore::rename_style(&ds, &old, &new, &actor)?;
            Ok(json!({
                "renamed": old,
                "to": renamed.name,
                "ufo": renamed.ufo.display().to_string(),
                "undo": format!("font rename-style \"{}\" \"{}\"", renamed.name, old),
            }))
        }
        FontCommand::Info => Ok(with_frequency_list(font, json!({
            "info": info_reply(&font.info),
            "metrics": font.metrics,
            "style": font.style,
            // The face in which the pen draws the Han stroke kinds. The pen sets the face.
            "han_style": loveletter_font::stroke_role::han_style(&font.style.pen),
            "script_styles": font.script_styles,
            "classification": font.classification,
            "brief": font.brief,
            "template": font.template,
            "monospace": font.monospace,
            "joined": loveletter_font::cursive::is_joined(font),
            "joins": joins_json(font),
            "vertical": font.vertical,
            // How many glyphs carry a proportional advance (`font
            // proportional on`). It is 0 while every glyph has only the em as
            // its advance.
            "proportional": font.proportional.len(),
            "natural_variation": font.natural_variation,
            "target": font.target,
            "kerning": kerning_json(font),
            // The rule by which `font space` last spaced the whole font (null
            // when it never did). A rebuild uses it to space the redrawn
            // letters again.
            "spacing": font.spacing,
            // The drawing engine that last drew every glyph as a whole. When
            // it is not this tool's engine (`version`), the outlines are stale.
            "draw_engine": font.draw_engine,
            "counts": counts(font),
            // The format that the font is written in, and the one that this
            // build reads. A font written in a newer format cannot be opened here.
            "format": {
                "written": session.store().format_written()?,
                "reads": loveletter_format::FORMAT_VERSION,
            },
            "designspace": session.store().designspace_path().map(|p| p.display().to_string()),
            "ufo": session.store().ufo_path().display().to_string(),
        }))),
        FontCommand::SetInfo {
            family,
            style,
            copyright,
            license,
            license_url,
            version,
            designer,
            designer_url,
            manufacturer,
            manufacturer_url,
            files,
        } => {
            let current = font.info.clone();
            // The family's fields that this command was given, in the words
            // that the reply uses. These fields reach the other styles, and
            // nothing else does.
            let given: Vec<&str> = [
                ("family name", family.is_some()),
                ("version", version.is_some()),
                ("copyright", copyright.is_some()),
                ("licence", license.is_some()),
                ("licence URL", license_url.is_some()),
                ("designer", designer.is_some()),
                ("designer URL", designer_url.is_some()),
                ("manufacturer", manufacturer.is_some()),
                ("manufacturer URL", manufacturer_url.is_some()),
            ]
            .into_iter()
            .filter_map(|(field, is_given)| is_given.then_some(field))
            .collect();
            let version_given = version.is_some();
            // Omitted values keep what the font already has, and an empty
            // value clears a statement or a link. The version is stored as
            // name ID 5 shows it (`1.1` means 1.100), and a link must be a
            // web address.
            let info = InfoEdit {
                family,
                style,
                version,
                copyright,
                license,
                license_url,
                designer,
                designer_url,
                manufacturer,
                manufacturer_url,
            }
            .applied_to(&current)?;
            let (family, style) = (info.family.clone(), info.style_name.clone());
            let version = info.version.clone().filter(|_| version_given);
            // With --files, in a family, a new style name also renames the
            // style everywhere that it is named (the designspace, its files).
            let target = files
                .then(|| session.store().style_rename_target(&current.style_name, &style))
                .flatten();
            let Some(ds) = target else {
                let only = FAMILY.with(|f| f.borrow().only);
                let mut reply = execute(session, Op::SetInfo { info }, dry_run)?;
                if let (Some(version), Value::Object(m)) = (&version, &mut reply) {
                    m.insert("name_id_5".into(), json!(format!("Version {version}")));
                    m.insert("version".into(), json!(version));
                }
                // The fields that were given belong to the family. The reply
                // names the styles that now hold them: this one, each style
                // that the change reached, and each that it did not need to
                // reach. The next step says which styles took which fields,
                // which styles could not be reached, and why.
                if let (false, Value::Object(m)) = (given.is_empty(), &mut reply) {
                    let (mut took, mut said, mut missed) = (Vec::new(), Vec::new(), Vec::new());
                    for s in m.get("styles").and_then(Value::as_array).into_iter().flatten() {
                        let name = s["style"].as_str().unwrap_or_default().to_owned();
                        match (s["carried"] == true, s["error"].as_str()) {
                            (true, _) => took.push(name),
                            (false, None) => said.push(name),
                            (false, Some(why)) => missed.push(format!("{name} ({why})")),
                        }
                    }
                    let mut styles = vec![json!(style)];
                    styles.extend(took.iter().chain(&said).map(|s| json!(s)));
                    m.insert("in_styles".into(), Value::Array(styles));
                    let fields = list_words(&given);
                    let mut next = Vec::new();
                    if only {
                        next.push(format!(
                            "--only kept the {fields} to {style}; the family's other styles say their own."
                        ));
                    } else {
                        if !took.is_empty() {
                            next.push(format!("{} took the {fields}.", list_words(&took)));
                        }
                        if !said.is_empty() {
                            next.push(format!(
                                "{} already said the {fields}.",
                                list_words(&said)
                            ));
                        }
                        if !missed.is_empty() {
                            next.push(format!(
                                "{} could not be reached; run the command there, or again once free.",
                                list_words(&missed)
                            ));
                        }
                        if !took.is_empty() || !said.is_empty() {
                            next.push("--only keeps a change to this style.".to_owned());
                        }
                    }
                    if !next.is_empty() {
                        m.insert("next_step".into(), json!(next.join(" ")));
                    }
                }
                return Ok(reply);
            };
            if dry_run {
                return Ok(json!({
                    "dry_run": true,
                    "info": info,
                    "renames_style": current.style_name,
                }));
            }
            // What the command set besides the style's name is one change
            // of its own, made before the files move.
            let before_rename = FontInfo {
                style_name: current.style_name.clone(),
                ..info.clone()
            };
            if before_rename != current {
                execute(
                    session,
                    Op::SetInfo {
                        info: before_rename,
                    },
                    false,
                )?;
            }
            let actor = session.actor().to_owned();
            let renamed = UfoStore::rename_style(&ds, &current.style_name, &style, &actor)?;
            Ok(json!({
                "info": { "family": family, "style_name": renamed.name },
                "renamed_style": {
                    "from": current.style_name,
                    "to": renamed.name,
                    "ufo": renamed.ufo.display().to_string(),
                },
            }))
        }
        FontCommand::SetMetrics(MetricsArgs {
            upm,
            ascender,
            descender,
            x_height,
            cap_height,
            italic_angle,
            remap,
        }) => {
            let m = &font.metrics;
            let metrics = Metrics {
                upm: upm.unwrap_or(m.upm),
                ascender: ascender.unwrap_or(m.ascender),
                descender: descender.unwrap_or(m.descender),
                x_height: x_height.unwrap_or(m.x_height),
                cap_height: cap_height.unwrap_or(m.cap_height),
                italic_angle: italic_angle.unwrap_or(m.italic_angle),
            };
            if remap {
                let op = loveletter_font::remap::remap_op(font, &metrics)?;
                return execute(session, op, dry_run);
            }
            execute(session, Op::SetMetrics { metrics }, dry_run)
        }
        FontCommand::SetStyle { pen, rules } => {
            let style = Style {
                pen: match pen {
                    Some(p) => json_arg::<Pen>("pen", &p)?,
                    None => font.style.pen.clone(),
                },
                rules: match rules {
                    Some(r) => json_arg::<StrokeRules>("rules", &r)?,
                    None => font.style.rules.clone(),
                },
            };
            let template = font.template.clone();
            let was = font.style.pen.width;
            let now = style.pen.width;
            let mut reply = execute(session, Op::SetStyle { style }, dry_run)?;
            // The templates' skeletons were drawn for one pen width, which
            // their frame records. A face moved away from that width may leave
            // a junction that looks like a crack, or a bowl that closes. Only
            // a review finds these. Say so beside the change, and name the
            // review to run.
            if let Some(drawn_for) = loveletter_font::template::builtin(&template)
                .ok()
                .map(|t| t.frame.pen_width)
                && let Some(o) = reply.as_object_mut()
            {
                o.insert("template_pen".into(), json!(drawn_for));
                if (now - drawn_for).abs() > 1e-9 && (was - drawn_for).abs() <= 1e-9 {
                    o.insert(
                        "next_step".into(),
                        json!(format!(
                            "The {template} skeletons were drawn for a pen of {}; at {} a junction may read as a crack or a bowl close. Run `font review` and read its `self_crowding`, `outline_sliver` and `junction_notch` findings, then redraw what no longer holds.",
                            drawn_for,
                            now
                        )),
                    );
                }
            }
            Ok(reply)
        }
        FontCommand::SetScriptStyle { script, pen, rules } => {
            let current = font.script_styles.get(&script).unwrap_or(&font.style);
            let style = Style {
                pen: match pen {
                    Some(p) => json_arg::<Pen>("pen", &p)?,
                    None => current.pen.clone(),
                },
                rules: match rules {
                    Some(r) => json_arg::<StrokeRules>("rules", &r)?,
                    None => current.rules.clone(),
                },
            };
            execute(
                session,
                Op::SetScriptStyle {
                    script,
                    style: Some(style),
                },
                dry_run,
            )
        }
        FontCommand::ClearScriptStyle { script } => execute(
            session,
            Op::SetScriptStyle {
                script,
                style: None,
            },
            dry_run,
        ),
        FontCommand::SetClassification {
            category,
            class,
            tags,
        } => {
            let current = &font.classification;
            let classification = Classification {
                category: match category {
                    Some(c) => Category::parse(&c)?,
                    None => current.category,
                },
                class: match class {
                    Some(c) if c.is_empty() || c == "none" => None,
                    Some(c) => Some(VoxClass::parse(&c)?),
                    None => current.class,
                },
                tags: tags.unwrap_or_else(|| current.tags.clone()),
            };
            execute(session, Op::SetClassification { classification }, dry_run)
        }
        FontCommand::SetBrief { brief } => execute(session, Op::SetBrief { brief }, dry_run),
        FontCommand::Join(JoinCommand::Check { top, no_legibility }) => {
            let check = loveletter_font::cursive::join_check(font, top)?;
            let mut reply = json!(check);
            // Geometry shows how the joins meet, and the recogniser shows
            // whether the joined word can still be read. When no recogniser is
            // available, the reply says so; it is not an error.
            if let Value::Object(m) = &mut reply
                && !no_legibility
            {
                m.insert("legibility".into(), crate::legibility::for_join_check(font));
            }
            add_stale_joins(&mut reply, font);
            Ok(reply)
        }
        FontCommand::Join(JoinCommand::Connect { left, right }) => {
            let plan = loveletter_font::cursive::connect(font, &left, &right)?;
            let reply = match plan.op {
                Some(op) => execute(session, op, dry_run)?,
                None => Value::Null,
            };
            let check = loveletter_font::cursive::score_pair(session.font(), &left, &right)?;
            Ok(json!({
                "left": plan.left,
                "right": plan.right,
                "exit_form": plan.exit_form,
                "extended_by": plan.extended_by,
                "terminal_fixed": plan.terminal_fixed,
                "changed": plan.changed,
                "before": plan.before.score,
                "after": check.score,
                "check": check,
                "next_step": if plan.changed {
                    format!("`font join check` now scores `{left} {right}` at {}; undo this step if you liked the old reach better.", check.score)
                } else {
                    format!("`{left} {right}` already overlaps its neighbour: nothing to connect.")
                },
                "reply": reply,
            }))
        }
        FontCommand::Join(JoinCommand::Mark {
            left,
            right,
            verdict,
            note,
        }) => {
            use loveletter_font::join_marks::JoinVerdict;
            let verdict = match verdict {
                crate::JoinMarkVerdict::Good => Some(JoinVerdict::Good),
                crate::JoinMarkVerdict::Bad => Some(JoinVerdict::Bad),
                crate::JoinMarkVerdict::Clear => None,
            };
            let op = loveletter_font::join_marks::mark_op(
                font,
                &left,
                &right,
                verdict,
                note.as_deref().unwrap_or_default(),
                session.actor(),
            )?;
            let reply = execute(session, op, dry_run)?;
            Ok(json!({
                "marks": loveletter_font::join_marks::marks(session.font()),
                "reply": reply,
            }))
        }
        FontCommand::Join(JoinCommand::Marks { clear }) => {
            let reply = match loveletter_font::join_marks::clear_op(font, session.actor()) {
                Some(op) if clear => Some(execute(session, op, dry_run)?),
                _ => None,
            };
            let mut out = json!(loveletter_font::join_marks::marks(session.font()));
            if let (Value::Object(m), Some(reply)) = (&mut out, reply) {
                m.insert("reply".into(), reply);
            }
            Ok(out)
        }
        FontCommand::Join(JoinCommand::Learn { forget }) => {
            if forget {
                if font.join_weights.is_none() {
                    return Ok(json!({
                        "forgot": false,
                        "next": "the join measure already scores with its own weights",
                    }));
                }
                let reply = execute(session, Op::SetJoinWeights { weights: None }, dry_run)?;
                return Ok(json!({
                    "forgot": true,
                    "next": "`font join check` scores with the measure's own weights again; your marks are kept",
                    "reply": reply,
                }));
            }
            let learned = loveletter_font::join_marks::learn(font)?;
            let reply = execute(
                session,
                Op::SetJoinWeights {
                    weights: Some(learned.weights.clone()),
                },
                dry_run,
            )?;
            let mut out = json!(learned);
            if let Value::Object(m) = &mut out {
                m.insert("reply".into(), reply);
            }
            Ok(out)
        }
        FontCommand::Join(JoinCommand::Readiness) => {
            let mut reply = json!(loveletter_font::join_readiness::readiness(font));
            add_stale_joins(&mut reply, font);
            Ok(reply)
        }
        FontCommand::Join(JoinCommand::Convert { redraw }) => {
            let conversion = loveletter_font::join_readiness::convert(font, redraw)?;
            let reply = match conversion.op {
                Some(op) => execute(session, op, dry_run)?,
                None => Value::Null,
            };
            let next = if conversion.redrawn.is_empty() {
                "No letter was redrawn: see `kept` for why each stayed.".to_owned()
            } else {
                conversion.after.next_step.clone()
            };
            Ok(json!({
                "redrawn": conversion.redrawn,
                "kept": conversion.kept,
                "templates": conversion.templates,
                "width": conversion.width,
                "before": conversion.before,
                "after": conversion.after,
                "next_step": next,
                "reply": reply,
            }))
        }
        FontCommand::Join(JoinCommand::Style {
            low,
            high,
            mid,
            low_angle,
            high_angle,
            mid_angle,
            overlap,
            reset,
        }) => {
            let current = loveletter_font::cursive::join_style(font);
            let asked = low.is_some()
                || high.is_some()
                || mid.is_some()
                || low_angle.is_some()
                || high_angle.is_some()
                || mid_angle.is_some()
                || overlap.is_some();
            if !asked && !reset {
                return Ok(json!({
                    "style": current,
                    "set": font.join_style.is_some_and(|s| !s.chosen),
                    "chosen": font.join_style.is_some_and(|s| s.chosen),
                }));
            }
            let style = (!reset).then(|| loveletter_font::cursive::JoinStyle {
                low: low.unwrap_or(current.low),
                high: high.unwrap_or(current.high),
                mid: mid.unwrap_or(current.mid),
                low_angle_deg: low_angle.unwrap_or(current.low_angle_deg),
                high_angle_deg: high_angle.unwrap_or(current.high_angle_deg),
                mid_angle_deg: mid_angle.unwrap_or(current.mid_angle_deg),
                overlap: overlap.unwrap_or(current.overlap),
                chosen: false,
            });
            let reply = execute(session, Op::SetJoinStyle { style }, dry_run)?;
            Ok(json!({
                "style": loveletter_font::cursive::join_style(session.font()),
                "set": !reset,
                "reply": reply,
            }))
        }
        FontCommand::Join(join) => {
            let on = matches!(join, JoinCommand::On { .. });
            // When a recogniser is available, joining reads the capitals in
            // words. Without one, the capitals join by ink as before, and the
            // reply says so.
            let (joining, capitals) = if let JoinCommand::On {
                untuned,
                no_legibility,
                glyph,
                redraw,
                force,
            } = join
            {
                if let Some(glyph) = glyph {
                    // Draw one letter's forms again, tuned against the other
                    // forms as they stand. The rest of the font is untouched.
                    (
                        loveletter_font::cursive::join_glyph(font, &glyph, redraw)?,
                        None,
                    )
                } else if no_legibility {
                    let joining =
                        loveletter_font::cursive::join_on_judged(
                        font, !untuned, None, redraw, force,
                    )?;
                    (
                        joining,
                        Some(loveletter_compile::joined_capitals::left_out()),
                    )
                } else {
                    let (joining, capitals) = loveletter_compile::joined_capitals::join_on_read(
                        font,
                        !untuned,
                        redraw,
                        force,
                        &|| false,
                    )?;
                    (joining, Some(capitals))
                }
            } else {
                (loveletter_font::cursive::join_off(font), None)
            };
            // Turning joins off on a font that does not join has nothing to do.
            let applied = joining.op.is_some();
            let reply = match joining.op {
                Some(op) => execute(session, op, dry_run)?,
                None => Value::Null,
            };
            // The joined forms that the run drew, and, kept apart from them,
            // the natural-variation variants. The batch draws those variants at
            // its end from what it changed (see `natural_variation::follow_glyphs`).
            // An agent that counts the forms therefore does not count the variants.
            let variants: Vec<String> = reply["glyphs"]
                .as_array()
                .map(|glyphs| {
                    glyphs
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|n| loveletter_font::natural_variation::variant_of(n).is_some())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let mut out = json!({
                "joined": on,
                "letters": joining.letters,
                "forms": joining.forms,
                "variants": variants,
                "counts": {
                    "letters": joining.letters.len(),
                    "forms": joining.forms.len(),
                    "variants": variants.len(),
                },
                "skipped": joining.skipped,
                "reply": reply,
            });
            if on {
                // Which letters' forms were drawn, and how many forms were left
                // as they are, because they were already drawn from their
                // letters as they stand.
                out["redrawn"] = json!(joining.redrawn);
                out["unchanged"] = json!(joining.unchanged);
                if !applied && joining.redrawn.is_empty() && joining.unchanged > 0 {
                    out["next_step"] = json!(
                        "Every joined form is drawn from its letter as it stands: nothing to draw again. `font join on --redraw` draws every form again, tuned together."
                    );
                }
                // The forms that a person edited by hand. The reply names each
                // one that was kept as it is, and each one that was drawn again
                // because its letter was drawn again.
                out["kept_by_hand"] = json!(joining.kept_by_hand);
                out["redrawn_stale"] = json!(joining.redrawn_stale);
                if !joining.kept_by_hand.is_empty() {
                    out["next_step"] = json!(format!(
                        "{} {} you edited by hand {} kept as drawn: `font join on --redraw` draws {} again too.",
                        joining.kept_by_hand.len(),
                        if joining.kept_by_hand.len() == 1 { "form" } else { "forms" },
                        if joining.kept_by_hand.len() == 1 { "was" } else { "were" },
                        if joining.kept_by_hand.len() == 1 { "it" } else { "them" },
                    ));
                }
            }
            if let Some(capitals) = capitals {
                out["capitals"] = json!(capitals);
            }
            Ok(out)
        }
        FontCommand::Variants(command) => {
            let varying = match command {
                VariantsCommand::On { count, amount, repeat_only } => {
                    let current = font.natural_variation.unwrap_or_default();
                    loveletter_font::natural_variation::variants_on(
                        font,
                        loveletter_font::natural_variation::NaturalVariation {
                            count: count.unwrap_or(current.count),
                            amount: amount.unwrap_or(current.amount),
                            repeat_only: repeat_only || current.repeat_only,
                        },
                    )?
                }
                VariantsCommand::Off => loveletter_font::natural_variation::variants_off(font),
            };
            // The font is already in the state that was asked for, so there is
            // nothing to apply.
            let reply = match varying.op {
                Some(op) => execute(session, op, dry_run)?,
                None => Value::Null,
            };
            Ok(json!({
                "natural_variation": varying.variation,
                "letters": varying.letters,
                "variants": loveletter_font::natural_variation::variants(session.font()),
                "reply": reply,
            }))
        }
        FontCommand::LinkLookalikes => crate::parts::link_lookalikes(session, dry_run),
        FontCommand::Pen(crate::PenCommand::Advice) => crate::pen_advice::advice(session),
        FontCommand::Rebuild { onto, from } => crate::rebuild::rebuild(session, &onto, from, dry_run),
        FontCommand::AddTemplate { name } => {
            let addition = loveletter_font::template::addition(font, &name)?;
            let reply = execute(session, addition.op, dry_run)?;
            let mut v = json!({ "added": addition.added, "reply": reply });
            // The glyphs left out because the font already draws their code
            // point, and the lines that the glyphs were carried onto. The reply
            // always reports these.
            if !addition.skipped.is_empty() {
                v["skipped"] = json!(addition.skipped);
            }
            if !addition.fitted.is_empty() {
                let lines: serde_json::Map<String, Value> = addition
                    .fitted
                    .iter()
                    .map(|(line, from, to)| {
                        ((*line).to_owned(), json!({ "template": from, "font": to }))
                    })
                    .collect();
                v["fitted_to_lines"] = Value::Object(lines);
            }
            Ok(v)
        }
        FontCommand::AddCodeLigatures => {
            let addition = loveletter_font::code_ligatures::add_standard_set(font)?;
            let reply = execute(session, addition.op, dry_run)?;
            Ok(json!({
                "added": addition.added,
                "replaced": addition.replaced,
                "skipped": addition.skipped,
                "reply": reply,
            }))
        }
        FontCommand::Compose {
            ids_file,
            han,
            hangul,
            missing,
            block,
            placeholders,
            redraw,
        } => match (ids_file, han, hangul) {
            (_, _, Some(set)) => crate::han_compose::compose_hangul(session, &set, redraw, dry_run),
            (_, Some(chars), None) if missing => crate::han_compose::compose_missing(session, &chars, block.as_deref(), placeholders, redraw, dry_run),
            (_, Some(chars), None) => crate::han_compose::compose_shipped(session, &chars, redraw, dry_run),
            (Some(path), None, None) => crate::han_compose::compose_font(session, &path, redraw, dry_run),
            (None, None, None) => Err(Error::new(ErrorCode::Usage, "say what to compose")
                .with_hint("Pass --han <characters or a number> (Han characters from the structures the tool ships), --ids-file <path> (from your own) or --hangul (Hangul syllables from their jamo).")),
        },
        FontCommand::AddLigatures {
            compose: Some(lead),
            ..
        } => {
            let composition = loveletter_font::compose::compose_ligatures(font, &lead)?;
            let reply = execute(session, composition.op, dry_run)?;
            Ok(json!({
                "composed": composition.glyphs,
                "replaced": composition.replaced,
                "skipped": composition.skipped,
                "reply": reply,
            }))
        }
        // The old preset is now the coding ligatures that keep the grid.
        FontCommand::AddLigatures {
            ligatures: None,
            preset: Some(preset),
            ..
        } if preset == "code" => {
            let addition = loveletter_font::code_ligatures::add_standard_set(font)?;
            let reply = execute(session, addition.op, dry_run)?;
            Ok(json!({
                "alias_of": "font add-code-ligatures",
                "deprecated": true,
                "hint": "`font add-ligatures --preset code` is deprecated: it is now `font add-code-ligatures`, which this ran. Use that.",
                "added": addition.added,
                "replaced": addition.replaced,
                "skipped": addition.skipped,
                "reply": reply,
            }))
        }
        FontCommand::AddLigatures {
            ligatures, preset, ..
        } => {
            let json = match (ligatures, preset.as_deref()) {
                (Some(json), _) => json,
                (None, Some(other)) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("unknown ligature preset `{other}`"),
                    )
                    .with_hint("Use `code`."));
                }
                (None, None) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "add-ligatures needs --ligatures, --preset or --compose",
                    ));
                }
            };
            let specs: Vec<LigatureSpec> = json_arg("ligatures", &json)?;
            if specs.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "add-ligatures needs at least one ligature",
                ));
            }
            let mut ops = Vec::new();
            for spec in &specs {
                let advance = spec.advance.unwrap_or_else(|| {
                    font.monospace.unwrap_or_else(|| {
                        // A ligature is roughly as wide as the glyphs it stands for.
                        spec.of
                            .iter()
                            .map(|n| font.glyphs.get(n).map(|g| g.advance).unwrap_or(500.0))
                            .sum()
                    })
                });
                ops.push(Op::AddGlyph {
                    name: spec.name.clone(),
                    unicodes: Vec::new(),
                    advance,
                });
                ops.push(Op::SetLigature {
                    glyph: spec.name.clone(),
                    components: spec.of.clone(),
                    kind: spec.kind.unwrap_or(LigatureKind::Liga),
                });
                if !spec.skeletons.is_empty() {
                    let strokes: Vec<Stroke> = spec
                        .skeletons
                        .iter()
                        .enumerate()
                        .map(|(i, d)| Stroke {
                            flourish: None,
                            id: format!("lig{i}"),
                            role: loveletter_font::StrokeRole::Stem,
                            skeleton: SvgPath::new(d.clone()),
                            start: None,
                            end: None,
                            width: loveletter_font::WidthProfile::Uniform,
                        })
                        .collect();
                    ops.push(Op::SetStrokes {
                        glyph: spec.name.clone(),
                        strokes,
                    });
                }
            }
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(format!("add {} ligatures", specs.len())),
                    ops,
                },
                dry_run,
            )?;
            Ok(json!({
                "added": specs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
                "reply": reply,
            }))
        }
        FontCommand::Qualities { detailed } => {
            to_value(&loveletter_font::qualities(font, detailed)?)
        }
        FontCommand::Distance {
            against,
            weights,
            size,
        } => {
            let size = match size {
                Some(word) => loveletter_font::OpticalSize::parse(&word)?,
                None => loveletter_font::OpticalSize::from_brief(&font.brief),
            };
            let weights: loveletter_font::Weights = match weights {
                Some(w) => json_arg("weights", &w)?,
                None => font
                    .target
                    .as_ref()
                    .map(|t| t.weights.clone())
                    .unwrap_or_default(),
            };
            let distance = loveletter_compile::distance_to(font, &against, &weights, size)?;
            let mut v = to_value(&distance)?;
            if let Value::Object(m) = &mut v {
                m.insert("reference".into(), json!(against.display().to_string()));
            }
            Ok(v)
        }
        FontCommand::SetTarget {
            distance,
            against,
            weights,
            review,
            rhythm,
            scripts,
            clear,
        } => {
            if clear {
                return execute(session, Op::SetTarget { target: None }, dry_run);
            }
            let current = font.target.clone().unwrap_or_default();
            let target = loveletter_font::Target {
                distance: distance.or(current.distance),
                reference: match against {
                    Some(p) => Some(p.display().to_string()),
                    None => current.reference,
                },
                weights: match weights {
                    Some(w) => json_arg("weights", &w)?,
                    None => current.weights,
                },
                review: match review {
                    Some(r) => loveletter_font::RemarkTolerance::parse(&r)?,
                    None => current.review,
                },
                rhythm: rhythm.or(current.rhythm),
                scripts: scripts.unwrap_or(current.scripts),
            };
            if target.distance.is_some() && target.reference.is_none() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "a target distance needs a reference to measure against",
                )
                .with_hint("Add --against <ttf>, the built font the distance is to."));
            }
            execute(
                session,
                Op::SetTarget {
                    target: Some(target),
                },
                dry_run,
            )
        }
        FontCommand::Score {
            against,
            weights,
            frequency_file,
        } => {
            let weights: Option<loveletter_font::Weights> = match weights {
                Some(w) => Some(json_arg("weights", &w)?),
                None => None,
            };
            let list = crate::coverage::frequency_list(frequency_file.as_deref())?;
            let mut score = loveletter_compile::score(
                font,
                source_of(session),
                against.as_deref(),
                weights.as_ref(),
            )?;
            if let Some(list) = &list {
                score.frequency = Some(loveletter_font::han_frequency::HanFrequency::of(
                    font,
                    Some(list),
                    0,
                ));
            }
            to_value(&score)
        }
        FontCommand::Coverage {
            frequency_file,
            save_frequency,
            clear_frequency,
            limit,
        } => crate::coverage::coverage_command(
            session,
            &crate::coverage::CoverageRequest {
                frequency_file: frequency_file.as_deref(),
                save_frequency: save_frequency.as_deref(),
                clear_frequency,
                limit,
            },
            dry_run,
        ),
        FontCommand::Redraw { sheet } => crate::redraw::redraw(session, sheet.as_deref(), dry_run),
        FontCommand::Likeness {
            against,
            face,
            script,
            top,
        } => font_likeness(font, &against, face, script.as_deref(), top),
        FontCommand::Compare {
            against,
            set,
            top,
            least_first,
            sheet,
        } => crate::compare::compare(
            font,
            &crate::compare::Ask {
                against: &against,
                set: set.as_deref(),
                top,
                least_first,
                sheet: sheet.as_deref(),
            },
        ),
        FontCommand::Reading(ReadingCommand::Sheets {
            characters,
            characters_file,
            set,
            against,
            against_style,
            before,
            change,
            since,
            sample,
            out,
            seed,
            size,
            reference_only,
        }) => {
            let store = session.store();
            let font_path = store
                .designspace_path()
                .unwrap_or_else(|| store.ufo_path())
                .to_path_buf();
            // The characters that a change wrote and their users, set in the
            // font right after the change and, as the reference, before it.
            if let Some(id) = change.or(since) {
                let pick =
                    crate::reading_sheets::pick_change(session, id, since.is_some(), sample)?;
                let font = pick.after.as_ref().map_or(session.font(), |(f, _)| f);
                // Characters named as well (the faults of a first read, read
                // again) replace the ones that the change picked.
                let named = characters.is_some() || characters_file.is_some() || set.is_some();
                let mut reply = crate::reading_sheets::sheets(
                    font,
                    &crate::reading_sheets::SheetsAsk {
                        characters: if named {
                            characters.as_deref()
                        } else {
                            Some(&pick.characters)
                        },
                        characters_file: characters_file.as_deref(),
                        set: set.as_deref(),
                        against: &against,
                        against_style: against_style.as_deref(),
                        before: against
                            .is_empty()
                            .then_some((&pick.before, pick.before_steps)),
                        font_path: &font_path,
                        font_changes_back: pick.after.as_ref().map(|(_, n)| *n),
                        change: Some(loveletter_font::blind_reading::KeyChange {
                            id,
                            since: since.is_some(),
                        }),
                        out: &out,
                        seed,
                        size,
                        reference_only,
                    },
                )?;
                reply.change = Some(pick.read);
                return to_value(&reply);
            }
            // The font as it stood some changes ago, as the reference.
            let before = match before {
                Some(0) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "--before counts changes, so it must be at least 1",
                    )
                    .with_hint(
                        "Pass `--before 1` for the font as it stood before the latest change.",
                    ));
                }
                Some(steps) => {
                    let (before, taken) = session.font_before(steps)?;
                    if taken == 0 {
                        return Err(Error::new(
                            ErrorCode::Validation,
                            "the font has no change in its history to read before",
                        )
                        .with_hint(
                            "Make a change first, or name a copy of the font before the change with --against.",
                        ));
                    }
                    Some((before, taken))
                }
                None => None,
            };
            to_value(&crate::reading_sheets::sheets(
            session.font(),
            &crate::reading_sheets::SheetsAsk {
                characters: characters.as_deref(),
                characters_file: characters_file.as_deref(),
                set: set.as_deref(),
                against: &against,
                against_style: against_style.as_deref(),
                before: before.as_ref().map(|(f, n)| (f, *n)),
                font_path: &font_path,
                font_changes_back: None,
                change: None,
                out: &out,
                seed,
                size,
                reference_only,
            },
        )?)
        }
        // Dispatched in `run` before the font is opened.
        FontCommand::Reading(ReadingCommand::Score { .. } | ReadingCommand::Read { .. }) => {
            Err(Error::new(
                ErrorCode::Internal,
                "font reading score and font reading read are answered before the font is opened",
            ))
        }
        FontCommand::Legibility {
            words,
            size,
            languages,
            against,
            features,
            all_characters,
            skip_scripts,
            characters,
            set,
            rounds,
        } => {
            let only = match (characters, set) {
                (Some(chars), _) => Some(chars.chars().filter(|c| !c.is_whitespace()).collect()),
                (None, Some(set)) => Some(crate::compare::characters(font, Some(&set))?),
                (None, None) => None,
            };
            let opts = loveletter_compile::legibility::ReadOptions {
                size,
                languages: (!languages.is_empty()).then_some(languages),
                against,
                features: crate::alternates::feature_args(&features)?,
                all_characters,
                skip_scripts,
                only,
                rounds,
            };
            to_value(&crate::legibility::legibility(font, &words, &opts)?)
        }
        FontCommand::Rhythm {
            text,
            master,
            height,
        } => {
            let drawn = match master {
                Some(name) => loveletter_font::drawn_as(font, &name)?,
                None => font.clone(),
            };
            let layout = loveletter_font::layout_text(&drawn, &text);
            let mut v = line_rhythm(&drawn, &layout, height)?;
            if let Value::Object(m) = &mut v {
                m.insert("text".into(), json!(layout.text));
                m.insert("height".into(), json!(height));
                m.insert(
                    "layout_sha".into(),
                    json!(loveletter_render::layout_sha(&drawn, &layout)),
                );
                m.insert("missing".into(), json!(layout.missing));
            }
            Ok(v)
        }
        FontCommand::Measure { against } => match against {
            Some(ttf) => {
                let bytes = std::fs::read(&ttf).map_err(|e| {
                    Error::new(ErrorCode::Io, format!("cannot read {}: {e}", ttf.display()))
                })?;
                let theirs = loveletter_compile::measure_ttf(&bytes)?;
                // One read of the outlines gives the stems, sidebearings,
                // measured overshoot, set width and kerning. The file is drawn
                // once, not once per quality. The reference is read over the
                // characters that this font draws, so its percentiles describe
                // the same set of glyphs that `font qualities` reports here.
                let shared: Vec<char> = font
                    .ordered_glyphs()
                    .flat_map(|g| g.unicodes.iter().copied())
                    .collect();
                let their_font = loveletter_compile::reference_font(&bytes, Some(&shared))?;
                let their_stems = loveletter_font::measure_font(&their_font)?;
                let their_qualities = loveletter_font::qualities(&their_font, false)?;
                let m = &font.metrics;
                let ratio = |v: f64| v / f64::from(m.upm);
                // A mark takes no room on the line, here or in the built
                // font. Only the glyphs that advance count towards the set width.
                let ours_advances: Vec<f64> = font
                    .ordered_glyphs()
                    .map(|g| g.advance)
                    .filter(|a| *a > 0.0)
                    .collect();
                let ours_mean =
                    ours_advances.iter().sum::<f64>() / ours_advances.len().max(1) as f64;
                // Beside its table numbers, read what a built font stores: the
                // overshoot measured off the round glyphs' outlines, and the
                // kern table. The design intent is not in the file. The
                // overshoot rule, the terminals, the pen angle and join
                // thinning are therefore left out rather than guessed.
                let mut theirs_value = to_value(&theirs)?;
                theirs_value["overshoot"] = json!({
                    "measured_mean": their_qualities.overshoot.measured_mean,
                });
                theirs_value["kerning"] = to_value(&their_qualities.kerning)?;
                theirs_value["set_width"] = to_value(&their_qualities.set_width)?;
                theirs_value["mass_center"] = to_value(&their_qualities.mass_center)?;
                theirs_value["terminals_measured"] = to_value(&their_stems.terminals_measured)?;
                Ok(json!({
                    "ours": {
                        "upm": m.upm, "ascender": m.ascender, "descender": m.descender,
                        "x_height": m.x_height, "cap_height": m.cap_height,
                        "glyph_count": font.glyphs.len(),
                    },
                    "theirs": theirs_value,
                    "theirs_stems": their_stems.vertical_stem,
                    "theirs_sidebearings": {
                        "left": their_stems.left_sidebearing,
                        "right": their_stems.right_sidebearing,
                    },
                    "ratios": {
                        "x_height_to_upm": {
                            "ours": ratio(m.x_height),
                            "theirs": theirs.x_height.map(|x| f64::from(x) / f64::from(theirs.upm)),
                        },
                        "cap_height_to_upm": {
                            "ours": ratio(m.cap_height),
                            "theirs": theirs.cap_height.map(|x| f64::from(x) / f64::from(theirs.upm)),
                        },
                        "set_width": {
                            "ours_mean_advance_to_upm": ours_mean / f64::from(m.upm),
                            "theirs_mean_advance_to_upm": theirs.mean_advance / f64::from(theirs.upm),
                        },
                    },
                }))
            }
            None => to_value(&loveletter_font::measure_font(font)?),
        },
        FontCommand::Foreground {
            text,
            against,
            out,
            fill,
        } => {
            let bytes = std::fs::read(&against).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", against.display()),
                )
            })?;
            let refs = loveletter_compile::reference_outlines(&bytes, &text)?;
            let pad = f64::from(refs.upm) * 0.04;
            let (x0, y0) = (refs.x_min - pad, refs.y_min - pad);
            let (w, h) = (
                (refs.x_max - refs.x_min) + 2.0 * pad,
                (refs.y_max - refs.y_min) + 2.0 * pad,
            );
            let stroke = f64::from(refs.upm) * 0.004;
            let paint = if fill {
                "fill=\"#111\" stroke=\"none\"".to_owned()
            } else {
                format!("fill=\"none\" stroke=\"#111\" stroke-width=\"{stroke}\"")
            };
            let mut svg = String::new();
            svg.push_str(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x0} {y0} {w} {h}\" width=\"{w}\" height=\"{h}\" data-upm=\"{}\">\n",
                refs.upm
            ));
            for g in &refs.glyphs {
                if g.path.is_empty() {
                    continue;
                }
                svg.push_str(&format!("  <path d=\"{}\" {paint}/>\n", g.path));
            }
            svg.push_str("</svg>\n");
            std::fs::write(&out, svg).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot write {}: {e}", out.display()),
                )
            })?;
            Ok(json!({
                "out": out.display().to_string(),
                "upm": refs.upm,
                "ascender": refs.ascender,
                "descender": refs.descender,
                "cap_height": refs.cap_height,
                "missing": refs.missing.iter().map(char::to_string).collect::<Vec<_>>(),
                "glyphs": refs.glyphs.iter().map(|g| json!({ "ch": g.ch, "advance": g.advance })).collect::<Vec<_>>(),
            }))
        }
        FontCommand::Import { against, text } => {
            let bytes = std::fs::read(&against).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", against.display()),
                )
            })?;
            let refs = loveletter_compile::reference_outlines(&bytes, &text)?;
            let scale = f64::from(font.metrics.upm) / f64::from(refs.upm);
            // The reference is y-down (SVG); flip to the font's y-up, scaled.
            let flip = kurbo::Affine::scale(scale) * kurbo::Affine::FLIP_Y;
            let mut ops = Vec::new();
            for g in &refs.glyphs {
                let name = font
                    .ordered_glyphs()
                    .find(|gl| gl.unicodes.contains(&g.ch))
                    .map(|gl| gl.name.clone())
                    .ok_or_else(|| {
                        Error::new(
                            ErrorCode::Validation,
                            format!("no glyph carries `{}`", g.ch),
                        )
                        .with_hint(
                            "Import only characters the font already has, or add them first.",
                        )
                    })?;
                let path = kurbo::BezPath::from_svg(&g.path).map_err(|e| {
                    Error::new(
                        ErrorCode::Format,
                        format!("cannot read the outline for `{}`: {e}", g.ch),
                    )
                })?;
                let path = flip * path;
                // The reference's outline carries its own left sidebearing.
                // Move it sideways so that it sits centred in this glyph's advance.
                let bbox = kurbo::Shape::bounding_box(&path);
                let advance = font.monospace.unwrap_or(g.advance * scale);
                let dx = advance / 2.0 - (bbox.x0 + bbox.x1) / 2.0;
                let path = kurbo::Affine::translate((dx, 0.0)) * path;
                let outline = vec![Contour {
                    path: SvgPath::from_bezpath(&path),
                }];
                ops.push(Op::Bake {
                    glyph: name.clone(),
                });
                ops.push(Op::SetOutline {
                    glyph: name.clone(),
                    outline,
                });
                // A monospace font keeps its shared advance; otherwise take the
                // reference's advance, scaled.
                if font.monospace.is_none() {
                    ops.push(Op::SetAdvance {
                        glyph: name.clone(),
                        advance: g.advance * scale,
                    });
                }
            }
            let n = ops.len();
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(format!("import {} glyphs", refs.glyphs.len())),
                    ops,
                },
                dry_run,
            )?;
            Ok(json!({
                "imported": refs.glyphs.iter().map(|g| g.ch).collect::<Vec<_>>(),
                "ops": n,
                "reply": reply,
            }))
        }
        FontCommand::ImportKerning { against } => {
            let bytes = std::fs::read(&against).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", against.display()),
                )
            })?;
            let pairs = loveletter_compile::kern_pairs(&bytes)?;
            if pairs.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} has no kern pairs", against.display()),
                )
                .with_hint("Choose a font with a GPOS kern feature."));
            }
            // Map a code point to its glyph by name, as `font import` does.
            // When several glyphs carry it, the first glyph is used.
            let mut name_of = std::collections::BTreeMap::<char, String>::new();
            for glyph in font.ordered_glyphs() {
                for &ch in &glyph.unicodes {
                    name_of.entry(ch).or_insert_with(|| glyph.name.clone());
                }
            }
            let mut ops = Vec::with_capacity(pairs.len());
            let mut imported = Vec::with_capacity(pairs.len());
            for (left, right, value) in pairs {
                let left_name = name_of.get(&left).ok_or_else(|| {
                    Error::new(ErrorCode::Validation, format!("no glyph carries `{left}`"))
                        .with_hint("Import kerning only for characters the font already has.")
                })?;
                let right_name = name_of.get(&right).ok_or_else(|| {
                    Error::new(ErrorCode::Validation, format!("no glyph carries `{right}`"))
                        .with_hint("Import kerning only for characters the font already has.")
                })?;
                // An imported value is a choice, not a measurement, so `kern
                // auto` keeps it like a pair set by hand.
                ops.push(Op::SetKern {
                    left: left_name.clone(),
                    right: right_name.clone(),
                    value: Some(value),
                    by_hand: true,
                });
                imported.push(json!({ "left": left_name, "right": right_name, "value": value }));
            }
            let n = imported.len();
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(format!("import {n} kern pairs")),
                    ops,
                },
                dry_run,
            )?;
            Ok(json!({
                "imported": imported,
                "pairs": n,
                "reply": reply,
            }))
        }
        FontCommand::Scan {
            file,
            letters,
            advance,
            annotate,
        } => {
            let chars: Vec<char> = letters.chars().collect();
            // Importing needs names. Writing the ink's boxes for a person to
            // name does not, so `--annotate` alone writes every box unnamed.
            if chars.is_empty() && annotate.is_none() {
                return Err(
                    Error::new(ErrorCode::Validation, "--letters is empty").with_hint(
                        "Give the sheet's letters in reading order, or add \
                         `--annotate boxes.json` to write its shapes unnamed.",
                    ),
                );
            }
            // A stray character that is not a letter would become a glyph
            // named by it. Such a glyph once left a UFO that could not be
            // loaded. Refuse the character by name and code point, so that the
            // person can find it in a string that looks right on screen.
            if let Some(stray) = chars
                .iter()
                .find(|c| !c.is_alphabetic() && !c.is_numeric() && !c.is_ascii_punctuation())
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "`{stray}` (U+{:04X}) in --letters is not a letter",
                        *stray as u32
                    ),
                )
                .with_hint("Remove it, or give the letter it stands for."));
            }
            let img = open_sheet(&file)?;
            let rows = blobs_in(&img, full_frame(&img), LOOSE_GROWTH);
            let found: usize = rows.iter().map(Vec::len).sum();
            if found == 0 {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} has no letters to trace", file.display()),
                )
                .with_hint("Use dark ink on a light page."));
            }
            // `--annotate` writes the ink's own boxes as a file to correct, and
            // fills in the letters where the counts agree. Nothing is imported,
            // and no reader is involved. It therefore works on a face that no
            // recognition model knows, 1707 civil type included.
            if let Some(out) = annotate {
                let agree = found == chars.len();
                let mut boxes = Vec::new();
                let mut next = chars.iter();
                for row in &rows {
                    let baseline = row_baseline(row);
                    for area in row {
                        let ch = if agree { next.next().copied() } else { None };
                        let mut spec = BoxSpec::of(ch.unwrap_or('\u{0}'), *area, baseline);
                        if ch.is_none() {
                            spec.ch = String::new();
                        }
                        boxes.push(spec);
                    }
                }
                let sheet = Boxes {
                    image: file.display().to_string(),
                    boxes,
                };
                let text = serde_json::to_string_pretty(&sheet).map_err(|e| {
                    Error::new(ErrorCode::Internal, format!("cannot write the boxes: {e}"))
                })?;
                std::fs::write(&out, text).map_err(|e| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot write {}: {e}", out.display()),
                    )
                })?;
                let rows_seen: Vec<usize> = rows.iter().map(Vec::len).collect();
                return Ok(json!({
                    "path": out.display().to_string(),
                    "boxes": found,
                    "letters": chars.len(),
                    "named": agree,
                    "unnamed": if agree { 0 } else { found },
                    "rows": rows_seen,
                }));
            }

            // The letters are given in the sheet's reading order, so the
            // count must match exactly. One shape too many (a detached part,
            // a speck) or too few (two letters touching) shifts every later
            // letter into the wrong glyph. The result would be a wrong font
            // without any warning. So the scan refuses, and explains how to
            // name the shapes instead.
            if found != chars.len() {
                let rows_seen: Vec<String> = rows.iter().map(|r| r.len().to_string()).collect();
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "{} shapes on the sheet, {} letters given (rows of {})",
                        found,
                        chars.len(),
                        rows_seen.join(", ")
                    ),
                )
                .with_hint(
                    "Write `font import-glyphs --file <sheet> --annotate boxes.json`, name \
                     each box's letter in that file, then `font import-glyphs --annotations \
                     boxes.json`. Or crop the sheet to one row and scan that.",
                ));
            }
            let mut sheet = Vec::new();
            let mut next = chars.iter();
            for row in &rows {
                let baseline = row_baseline(row);
                for area in row {
                    let Some(ch) = next.next() else {
                        break;
                    };
                    sheet.push(SheetLetter {
                        ch: *ch,
                        ink: *area,
                        baseline,
                        advance: None,
                    });
                }
            }
            let known: Vec<KnownLetter> = sheet.iter().map(|l| (l.ch, l.ink)).collect();
            let scale = line_scale(font, &known, &rows);
            let (imported, reply) =
                import_letters(session, &img, sheet, scale, advance, "scan", dry_run)?;
            Ok(json!({
                "imported": imported,
                "found": found,
                "reply": reply,
            }))
        }
        FontCommand::ImportGlyphs {
            file,
            letters,
            advance,
            languages,
            annotations,
            annotate,
        } => {
            let wanted: Option<Vec<char>> = letters.as_ref().map(|l| l.chars().collect());

            // `--annotate` writes down what the reader found, for a person to
            // correct. It imports nothing, so it returns its own reply at once.
            if let Some(out) = annotate {
                let file = file.ok_or_else(|| {
                    Error::new(
                        ErrorCode::Usage,
                        "--annotate writes down a picture's letters",
                    )
                    .with_hint("Name the picture with --file.")
                })?;
                if annotations.is_some() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "--annotate writes a proposal and --annotations reads one",
                    )
                    .with_hint("Use one or the other."));
                }
                let img = open_sheet(&file)?;
                let read = read_letters(&file, languages.as_deref())?;
                let mut proposed = Vec::new();
                let mut unread = Vec::new();
                for line in &read.lines {
                    let chars = line_chars(&line.text);
                    if chars.is_empty() {
                        continue;
                    }
                    let (split, shapes) =
                        line_shapes(&img, clamp_frame(line.bounds, &img), chars.len());
                    let Some(line_ink) = split else {
                        unread.push(json!({
                            "text": line.text,
                            "letters": chars.len(),
                            "shapes": shapes,
                        }));
                        continue;
                    };
                    let baseline = row_baseline(&line_ink.blobs);
                    for (ch, area) in chars.iter().zip(&line_ink.blobs) {
                        if wanted.as_ref().is_some_and(|w| !w.contains(ch)) {
                            continue;
                        }
                        proposed.push(BoxSpec::of(*ch, *area, baseline));
                    }
                }
                if proposed.is_empty() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("{} held no letters to propose", file.display()),
                    )
                    .with_hint("Check that the picture really holds text."));
                }
                let count = proposed.len();
                let sheet = Boxes {
                    image: file.display().to_string(),
                    boxes: proposed,
                };
                let text = serde_json::to_string_pretty(&sheet).map_err(|e| {
                    Error::new(ErrorCode::Internal, format!("cannot write the boxes: {e}"))
                })?;
                std::fs::write(&out, text).map_err(|e| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot write {}: {e}", out.display()),
                    )
                })?;
                return Ok(json!({
                    "path": out.display().to_string(),
                    "boxes": count,
                    "unread": unread,
                }));
            }

            // Which picture to read: a boxes file names its own, or --file names it.
            let named_boxes = match &annotations {
                Some(annotations) => Some(read_boxes(annotations)?),
                None => None,
            };
            let picture = if let Some((image, _)) = &named_boxes {
                if file.is_some() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "--annotations names the picture itself",
                    )
                    .with_hint("Drop --file, or use it without --annotations."));
                }
                image.clone()
            } else if let Some(file) = &file {
                file.clone()
            } else {
                return Err(Error::new(ErrorCode::Usage, "no picture and no boxes")
                    .with_hint("Give --file to read a picture, or --annotations for boxes."));
            };
            let img = open_sheet(&picture)?;

            let mut sheet = Vec::new();
            let mut rows = Vec::new();
            let mut said = Vec::new();
            let mut unread = Vec::new();
            let mut found: Vec<char> = Vec::new();

            if let Some((_, boxes)) = named_boxes {
                // Each box names its own letter, so nothing is guessed and
                // nothing is left over.
                let mut named = Vec::with_capacity(boxes.len());
                for (number, spec) in boxes.iter().enumerate() {
                    let ch = single_char(&spec.ch).map_err(|e| {
                        let file = annotations
                            .as_deref()
                            .map(|f| f.display().to_string())
                            .unwrap_or_default();
                        Error::new(
                            ErrorCode::Validation,
                            if spec.ch.is_empty() {
                                format!("box {} has no letter", number + 1)
                            } else {
                                format!("box {}: {}", number + 1, e.message)
                            },
                        )
                        .with_hint(format!(
                            "Name it with `loveletter boxes set {file} {} --ch <letter>`, \
                             or take it out with `loveletter boxes remove {file} {}`.",
                            number + 1,
                            number + 1
                        ))
                    })?;
                    // A box drawn by hand is looser than the letter in it, so
                    // the line is read from where the ink is.
                    let area = clamp_frame([spec.x, spec.y, spec.w, spec.h], &img);
                    named.push((ch, ink_within(&img, area)));
                }
                // Each box stands on the line of the row that it was written in.
                // That line is read from the letters around it, so a `p` boxed
                // on its own still hangs below the line that its neighbours sit on.
                let written: Vec<loveletter_font::sheet::WrittenLetter> = named
                    .iter()
                    .map(|(ch, area)| written_letter(Some(*ch), *area))
                    .collect();
                let line = loveletter_font::sheet::WritingLine::read(&written);
                let lines = loveletter_font::sheet::baselines(&written, &line);
                for ((spec, (ch, area)), row_line) in boxes.into_iter().zip(named).zip(lines) {
                    let baseline = spec
                        .baseline
                        .unwrap_or(row_line)
                        .max(0.0)
                        .round()
                        .min(f64::from(img.height().saturating_sub(1)))
                        as u32;
                    found.push(ch);
                    rows.push(vec![area]);
                    sheet.push(SheetLetter {
                        ch,
                        ink: area,
                        baseline,
                        advance: spec.advance,
                    });
                }
            } else {
                let read = read_letters(&picture, languages.as_deref())?;
                // A reader that does not report the picture's size gives no
                // size rather than a wrong one. Only a real disagreement means
                // that its boxes cannot be trusted.
                let disagreed = read.width != 0
                    && read.height != 0
                    && (read.width != img.width() as usize || read.height != img.height() as usize);
                if disagreed {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!(
                            "the reader saw a {}x{} picture, this one is {}x{}",
                            read.width,
                            read.height,
                            img.width(),
                            img.height()
                        ),
                    )
                    .with_hint(
                        "A picture whose pixels move on the way in cannot be traced back \
                         onto; save it without an orientation tag.",
                    ));
                }
                for line in &read.lines {
                    let chars = line_chars(&line.text);
                    if chars.is_empty() {
                        continue;
                    }
                    let (split, shapes) =
                        line_shapes(&img, clamp_frame(line.bounds, &img), chars.len());
                    let Some(line_ink) = split else {
                        // The letters that the reader named and the shapes in
                        // the ink do not match one for one, at any growth.
                        // Naming them anyway would be guessing, so the line is
                        // left out, and the reply reports it.
                        unread.push(json!({
                            "text": line.text,
                            "letters": chars.len(),
                            "shapes": shapes,
                        }));
                        continue;
                    };
                    let baseline = row_baseline(&line_ink.blobs);
                    for (ch, area) in chars.iter().zip(&line_ink.blobs) {
                        found.push(*ch);
                        sheet.push(SheetLetter {
                            ch: *ch,
                            ink: *area,
                            baseline,
                            advance: None,
                        });
                    }
                    said.push(json!({ "text": line.text, "letters": chars.len() }));
                    rows.extend(line_ink.rows);
                }
            }

            let known: Vec<KnownLetter> = sheet.iter().map(|l| (l.ch, l.ink)).collect();
            if let Some(wanted) = &wanted {
                sheet.retain(|letter| wanted.contains(&letter.ch));
            }
            if sheet.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} held no letters that could be traced", picture.display()),
                )
                .with_hint(
                    "Check that the picture really holds text, or write a boxes file \
                     naming the letters.",
                ));
            }
            // The writing line is read before `--letters` narrows the
            // import. One letter taken from a sheet thus keeps the size that it
            // has among all the others.
            let scale = line_scale(session.font(), &known, &rows);
            let (imported, reply) =
                import_letters(session, &img, sheet, scale, advance, "import", dry_run)?;
            let missing: Vec<String> = wanted
                .iter()
                .flatten()
                .filter(|ch| !found.contains(ch))
                .map(|ch| ch.to_string())
                .collect();
            Ok(json!({
                "imported": imported,
                "read": said,
                "unread": unread,
                "missing": missing,
                "reply": reply,
            }))
        }
        FontCommand::Even {
            follow_structure,
            letters,
            script,
        } => {
            if letters {
                let evening = loveletter_font::letter_colour::even_letters(font, &script)?;
                let mut v = to_value(&evening)?;
                let reply = match evening.op {
                    Some(op) => execute(session, op, dry_run)?,
                    None => json!("unchanged"),
                };
                if let Value::Object(m) = &mut v {
                    m.insert("reply".into(), reply);
                }
                return Ok(v);
            }
            let change = if follow_structure {
                loveletter_font::han_evenness::follow_structure(font)?
            } else {
                loveletter_font::even_colour(font)?
            };
            let mut v = to_value(&change)?;
            let reply = match change.op {
                Some(op) => execute(session, op, dry_run)?,
                None => json!("unchanged"),
            };
            if let Value::Object(m) = &mut v {
                m.insert("reply".into(), reply);
            }
            Ok(v)
        }
        FontCommand::WeightPolicy { policy } => {
            use loveletter_font::weight_policy::{WeightPolicy, choose, report};
            let chosen = policy.map(|p| match p {
                WeightPolicyChoice::OnePen => WeightPolicy::OnePen,
                WeightPolicyChoice::EvenColour => WeightPolicy::EvenColour,
            });
            let Some(policy) = chosen else {
                return to_value(&report(font, font.weight_policy, Vec::new()));
            };
            let choice = choose(font, policy);
            // The report is of the font before the change, less the scales
            // that the change removes, so a dry run reports what it would do.
            let mut v = to_value(&report(font, policy, choice.cleared))?;
            // A style with nothing left to change still carries the choice
            // to the styles that have something: a Bold that keeps the
            // scales of its old levelling beside a Regular that is clear.
            let only = FAMILY.with(|f| f.borrow().only);
            let op = match choice.op {
                Some(op) => Some(op),
                None if !only
                    && loveletter_format::family_takes_policy(session.store(), policy)? =>
                {
                    Some(loveletter_font::Op::SetWeightPolicy { policy })
                }
                None => None,
            };
            let reply = match op {
                Some(op) => execute(session, op, dry_run)?,
                None => json!("unchanged"),
            };
            if let Value::Object(m) = &mut v {
                m.insert("reply".into(), reply);
            }
            Ok(v)
        }
        FontCommand::Balance { glyphs } => {
            let glyphs: Vec<String> = crate::arguments::plain(glyphs);
            let only = (!glyphs.is_empty()).then_some(glyphs.as_slice());
            let change = loveletter_font::han_balance::balance(font, only)?;
            let mut v = to_value(&change)?;
            let reply = match change.op {
                Some(op) => execute(session, op, dry_run)?,
                None => json!("unchanged"),
            };
            if let Value::Object(m) = &mut v {
                m.insert("reply".into(), reply);
            }
            Ok(v)
        }
        FontCommand::Review { fix } => {
            // Findings about this style beside the other styles of the family.
            // They are worked out here, outside the review's cache, because
            // they change when another style changes. Reading another style
            // takes seconds when its pens are not remembered, so the styles
            // are read on a thread of their own while the review runs.
            let designspace = session.store().designspace_path().map(Path::to_path_buf);
            let open = session.store().ufo_path().to_path_buf();
            let (reviews, family) = std::thread::scope(|scope| {
                let family = scope.spawn(|| match &designspace {
                    Some(ds) => loveletter_compile::family_findings::family_review(ds, &open, font),
                    None => Ok(Default::default()),
                });
                let reviews = loveletter_compile::score_cache::review(font, source_of(session));
                let family = family
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                (reviews, family)
            });
            let (reviews, family) = (reviews?, family?);
            let family_findings = family.findings();
            // Findings about the font as a whole, such as kerning that waits for
            // `kern auto`.
            let whole = loveletter_font::font_findings(font);
            let count = |s: loveletter_font::Severity| {
                reviews
                    .iter()
                    .flat_map(|r| &r.findings)
                    .chain(&whole)
                    .chain(&family_findings)
                    .filter(|f| f.severity == s)
                    .count()
            };
            let mut v = json!({
                "font": whole,
                "family": family.to_json()?,
                "glyphs": reviews,
                "counts": {
                    "high": count(loveletter_font::Severity::High),
                    "medium": count(loveletter_font::Severity::Medium),
                    "low": count(loveletter_font::Severity::Low),
                },
            });
            if fix {
                let findings: Vec<(Option<&str>, &loveletter_font::Finding)> = reviews
                    .iter()
                    .flat_map(|r| r.findings.iter().map(move |f| (Some(r.glyph.as_str()), f)))
                    .chain(whole.iter().map(|f| (None, f)))
                    .collect();
                v["fixes"] = to_value(&fixes_of(session, &findings, dry_run)?)?;
            }
            Ok(v)
        }
        FontCommand::Suggest { apply, .. } => {
            let suggestion = loveletter_font::suggest(font);
            let mut v = to_value(&suggestion)?;
            if apply {
                let ops = suggestion.ops(font);
                let reply = execute(
                    session,
                    Op::Batch {
                        label: Some("apply suggested style".into()),
                        ops,
                    },
                    dry_run,
                )?;
                if let Value::Object(m) = &mut v {
                    m.insert("applied".into(), json!(true));
                    m.insert("reply".into(), reply);
                }
            } else if let Value::Object(m) = &mut v {
                m.insert("applied".into(), json!(false));
            }
            Ok(v)
        }
        FontCommand::Space {
            from_words,
            words_file,
            ..
        } if from_words || words_file.is_some() => {
            let extra = words_of(words_file.as_deref())?;
            let pairs = loveletter_font::word_pairs(font, &extra)?;
            let (model, voice, source) = loveletter_font::effective_model(font)?;
            let fit = loveletter_font::even_sidebearings(font, &model, None, &pairs)?;
            let spaced: Vec<Value> = fit
                .sidebearings
                .iter()
                .map(|(g, l, r)| json!({ "glyph": g, "left": l, "right": r }))
                .collect();
            let n = fit.ops.len();
            let reply = if n == 0 {
                json!("unchanged")
            } else {
                execute(
                    session,
                    Op::Batch {
                        label: Some(format!("space {n} glyphs from words")),
                        ops: fit.ops,
                    },
                    dry_run,
                )?
            };
            Ok(json!({
                "spaced": spaced,
                "mean_shift": fit.mean_shift,
                "words": pairs.words,
                "lists": pairs.lists,
                "voice": voice_json(&voice, source),
                "reply": reply,
            }))
        }
        FontCommand::Space {
            tightness, glyphs, ..
        } => {
            // A name the font lacks is reported, not a reason to space
            // nothing: an agent that names a template's glyphs gets the ones
            // the font has spaced, and the rest under `missing`.
            let (glyphs, missing): (Vec<String>, Vec<String>) = glyphs
                .into_iter()
                .map(String::from)
                .partition(|g| font.glyphs.contains_key(g));
            if glyphs.is_empty() && !missing.is_empty() {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("none of the glyphs named is in the font ({})", list_words(&missing)),
                )
                .with_detail("missing", missing.clone())
                .with_hint("Run `glyph list` to see the glyphs in this font."));
            }
            let only = (!glyphs.is_empty()).then_some(glyphs.as_slice());
            // When only a few glyphs are spaced again, the font's own rule spaces them.
            let tightness = tightness
                .or(font.spacing.map(|run| run.tightness))
                .unwrap_or(0.6);
            let loveletter_font::Spaced {
                ops,
                spaced,
                placeholders_left,
                full_width,
            } = loveletter_font::space_font(
                font,
                loveletter_font::model::SpacingRun { tightness },
                only,
            )?;
            let spaced: Vec<Value> = spaced
                .iter()
                .map(|(g, l, r)| json!({ "glyph": g, "left": l, "right": r }))
                .collect();
            if ops.is_empty() && placeholders_left > 0 {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "only placeholders have an outline to space, and placeholders never move",
                )
                .with_hint("Run `glyph derive --all` to accept them, or draw glyphs first."));
            }
            if ops.is_empty() {
                return Err(
                    Error::new(ErrorCode::Validation, "no glyph has an outline to space")
                        .with_hint("Run `glyph derive --all` or draw glyphs first."),
                );
            }
            let label = format!("space {} glyphs", spaced.len());
            let em = font.metrics.upm;
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(label),
                    ops,
                },
                dry_run,
            )?;
            let mut v = json!({
                "spaced": spaced,
                "placeholders_left": placeholders_left,
                "reply": reply,
            });
            if !missing.is_empty() {
                v["missing"] = json!(missing);
                v["note"] = json!(format!(
                    "{} named but not in the font, so not spaced: {}",
                    missing.len(),
                    list_words(&missing)
                ));
            }
            if full_width > 0 {
                v["full_width"] = json!({
                    "glyphs": full_width,
                    "advance": em,
                    "because": "ideographs and the marks of Han text stand on the em, set solid: each keeps the em for its advance, centred in the em box, and keeps its place in the box where it already stood on the em",
                });
            }
            Ok(v)
        }
        FontCommand::SetAxes { axes } => {
            let axes: Vec<loveletter_font::Axis> = json_arg("axes", &axes)?;
            execute(session, Op::SetAxes { axes }, dry_run)
        }
        FontCommand::SetMaster {
            name,
            location,
            style,
            pen,
        } => {
            let location: std::collections::BTreeMap<String, f64> =
                json_arg("location", &location)?;
            let style = match (style, pen) {
                (Some(s), _) => json_arg::<Style>("style", &s)?,
                (None, Some(p)) => Style {
                    pen: json_arg("pen", &p)?,
                    rules: font.style.rules.clone(),
                },
                (None, None) => font.style.clone(),
            };
            execute(
                session,
                Op::SetMaster {
                    master: loveletter_font::Master {
                        name,
                        location,
                        style,
                    },
                },
                dry_run,
            )
        }
        FontCommand::RemoveMaster { name } => execute(session, Op::RemoveMaster { name }, dry_run),
        FontCommand::Mark(cmd) => crate::marks::mark_command(session, cmd, dry_run),
        FontCommand::Masters => Ok(json!({
            "axes": font.axes,
            "default": { "name": font.info.style_name, "location": font.default_location(), "style": font.style },
            "masters": font.masters,
        })),
        FontCommand::Hint(cmd) => crate::hinting::hint_command(session, cmd),
        FontCommand::Specimen { web, style, check } => {
            // `--in-style` names one style, in the same way as for `font build`.
            let style = style.or_else(|| {
                FAMILY
                    .with(|f| f.borrow().style_given)
                    .then(|| font.info.style_name.clone())
            });
            crate::specimen::specimen(session, web.as_deref(), style.as_deref(), check.as_deref())
        }
        FontCommand::Proof { last, against, top } => match against {
            Some(against) => crate::proof::proof_against(
                session,
                FAMILY.with(|f| f.borrow().style_given),
                &against,
                top,
            ),
            None => crate::proof::proof(session, FAMILY.with(|f| f.borrow().style_given), last),
        },
        FontCommand::Build {
            out,
            check,
            variable,
            no_hint,
            budget,
        } => {
            refuse_other_formats(&out)?;
            let budget = match budget {
                Some(text) => loveletter_compile::size_budget::parse_size(&text)?,
                None => loveletter_compile::size_budget::DEFAULT_BUDGET,
            };
            let hint = !no_hint;
            let history = session
                .store()
                .root()
                .join(loveletter_font::session::HISTORY_DIR);
            if variable {
                let work = history.join("variable");
                // A web font is made from the TrueType, which is first built in
                // the font's own folder.
                let web = WebFormat::of_path(&out);
                let ttf = match web {
                    Some(_) => loveletter_compile::web_font::truetype_for(&history, &out),
                    None => out.to_path_buf(),
                };
                let built = loveletter_compile::compile_variable(font, &work, &ttf)?;
                let hinting = crate::hinting::hint_built(font, &built.path, hint)?;
                let reply = built_reply(font, &built, check, hinting, budget)?;
                return web_reply(reply, &built.path, &out, web);
            }
            let styles = match session.store().designspace_path() {
                Some(ds) => UfoStore::family_styles(ds)?,
                None => Vec::new(),
            };
            if styles.len() < 2 || FAMILY.with(|f| f.borrow().style_given) {
                return build_style(font, source_of(session), &out, &history, check, hint, budget);
            }
            // A family of several styles: one static font per style, in the
            // family's order. A folder gets one file per style, named for the
            // style. A `.ttf` file gives the base name for every style, with
            // the style's name added before the extension (`out.ttf` →
            // `out-Bold.ttf`).
            let ds = session.store().designspace_path().unwrap_or(Path::new("."));
            let folder = !is_font_file(&out);
            let mut rows = Vec::new();
            for style in &styles {
                let store = UfoStore::open_style(ds, Some(&style.name))?;
                let styled = store.load()?;
                let file = if folder {
                    out.join(format!(
                        "{}-{}.ttf",
                        file_part(&styled.info.family),
                        file_part(&style.name)
                    ))
                } else {
                    styled_path(&out, &style.name)
                };
                let mut row = build_style(
                    &styled,
                    store.build_path(),
                    &file,
                    &history,
                    check,
                    hint,
                    budget,
                )?;
                row["style"] = json!(style.name);
                rows.push(row);
            }
            Ok(json!({ "styles": rows }))
        }
        FontCommand::ReleaseCheck => {
            crate::release::release_check(session)
        }
        FontCommand::Release { out, license } => {
            crate::release::release(session, &out, license, dry_run)
        }
        FontCommand::ReleaseWeb {
            out,
            languages,
            characters,
            characters_from,
            slices,
            the_rest,
        } => {
            let request = loveletter_compile::web_release::Request {
                languages,
                characters: characters.unwrap_or_default(),
                characters_from,
                slices,
                the_rest,
                // The release command fills this from the session's newest
                // change, so the stylesheet names what made the build.
            };
            crate::release::release_web(session, &out, &request, dry_run)
        }
        FontCommand::SetMonospace { advance, off } => {
            if advance.is_none() && !off {
                return Err(Error::new(ErrorCode::Usage, "say what to do")
                    .with_hint("Pass --advance <width> to make the font monospace, or --off."));
            }
            execute(session, Op::SetMonospace { advance }, dry_run)
        }
    }
}

/// The build writes only TrueType outlines (fontc has no CFF writer) and the
/// web fonts made from them. A file named for another format is refused. It
/// is never written as TrueType under that name.
fn refuse_other_formats(out: &Path) -> Result<()> {
    let Some(ext) = out.extension().and_then(|e| e.to_str()) else {
        return Ok(());
    };
    let ext = ext.to_ascii_lowercase();
    let (what, then) = match ext.as_str() {
        "ttf" => return Ok(()),
        "otf" => (
            "an OpenType font with CFF (PostScript) outlines",
            "TrueType installs and works everywhere an .otf does",
        ),
        "ttc" | "otc" => (
            "a font collection",
            "build each style to a folder (--out <folder>) and collect them with a font tool",
        ),
        _ => return Ok(()),
    };
    let ttf = out.with_extension("ttf");
    Err(Error::new(
        ErrorCode::Usage,
        format!("loveletter builds TrueType (.ttf) only, and a .{ext} file is {what}"),
    )
    .with_detail("out", out.display().to_string())
    .with_hint(format!("Build to {} instead; {then}.", ttf.display())))
}

/// Build one style to one static font file and read it back. The file is
/// TrueType, or a web font when `out` ends in `.woff2` or `.woff`. A web font
/// is made from the TrueType built in `history` (the font's `.loveletter` folder).
fn build_style(
    font: &loveletter_font::Font,
    source: &Path,
    out: &Path,
    history: &Path,
    check: bool,
    hint: bool,
    budget: u64,
) -> Result<Value> {
    let web = WebFormat::of_path(out);
    let ttf = match web {
        Some(_) => loveletter_compile::web_font::truetype_for(history, out),
        None => out.to_path_buf(),
    };
    let has_colour = font.glyphs.values().any(|g| !g.layers.is_empty());
    let built = if has_colour {
        loveletter_compile::compile_color(font, &ttf)?
    } else {
        loveletter_compile::compile(source, &ttf)?
    };
    let hinting = crate::hinting::hint_built(font, &built.path, hint)?;
    let reply = built_reply(font, &built, check, hinting, budget)?;
    web_reply(reply, &built.path, out, web)
}

/// A build to a web font: the TrueType at `ttf` is written to `out` as `web`.
/// The reply names the file and its bytes, and in `truetype_bytes` the size of
/// the TrueType that it was made from. A TrueType build's reply is left as it is.
fn web_reply(mut reply: Value, ttf: &Path, out: &Path, web: Option<WebFormat>) -> Result<Value> {
    let Some(web) = web else {
        return Ok(reply);
    };
    let bytes = loveletter_compile::web_font::write_web_font(ttf, out, web)?;
    reply["truetype_bytes"] = reply["bytes"].clone();
    reply["path"] = json!(out.display().to_string());
    reply["bytes"] = json!(bytes);
    reply["format"] = json!(web.name());
    Ok(reply)
}

/// What a build reports: the file, what it holds, and whether every glyph
/// and code point made it in. With `--check`, a build that misses any is refused.
fn built_reply(
    font: &loveletter_font::Font,
    built: &loveletter_compile::BuiltFont,
    check: bool,
    hinting: Value,
    budget: u64,
) -> Result<Value> {
    let bytes = std::fs::read(&built.path)?;
    let verified = loveletter_compile::verify(font, &bytes)?;
    // The colour that the built file carries, not the colour that the build
    // was asked for. It is read back off the built font's COLR and CPAL tables.
    let color = loveletter_compile::read_color(&bytes)?;
    if check && !verified.is_complete() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the built font is missing glyphs or code points",
        )
        .with_detail("missing_glyphs", to_value(&verified.missing_glyphs)?)
        .with_detail("missing_codepoints", to_value(&verified.missing_codepoints)?)
        .with_hint("Run `glyph list --status placeholder` and `check`, fix what they report, then build again."));
    }
    // The file is built from the outlines as the source stores them.
    // Outlines that another drawing engine drew may not be what the strokes
    // draw now, and the file would ship them. A checked build refuses that;
    // a plain build says it in its reply.
    let stale = font.draw_engine != loveletter_font::DRAW_ENGINE
        && font
            .glyphs
            .values()
            .any(|g| !g.baked && !g.strokes.is_empty());
    if check && stale {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the outlines were drawn by drawing engine {} and this tool draws with {}, so the file would ship outlines that the strokes may no longer draw",
                font.draw_engine,
                loveletter_font::DRAW_ENGINE
            ),
        )
        .with_detail("draw_engine", font.draw_engine)
        .with_hint("Run `font redraw`, then build again."));
    }
    let file_name = built
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size = loveletter_compile::size_budget::size_report(font, &bytes, budget, &file_name)?;
    // Apps and browsers show an older installed copy of this family and style
    // in place of the new build. The reply names such a copy and says what to do.
    let installed =
        loveletter_compile::installed_copies::older_installed_copies(&bytes, &built.path);
    let mut reply = json!({
        "path": built.path.display().to_string(),
        "bytes": bytes.len(),
        "glyph_count": built.glyph_count,
        "axes": built.axes,
        "reused_build": built.reused,
        "verified": verified,
        "color": color,
        "hinting": hinting,
        "size": size,
        "installed_older": installed,
    });
    if stale {
        reply["outlines_stale"] = json!({
            "draw_engine": font.draw_engine,
            "tool_draw_engine": loveletter_font::DRAW_ENGINE,
            "fix": "font redraw",
        });
    }
    if let Some(step) = loveletter_compile::installed_copies::next_step(&installed) {
        reply["next_step"] = json!(step);
    }
    Ok(reply)
}

/// A family or style name as it goes into a file name. Letters and digits are
/// kept, and anything else is dropped (`Bold Italic` → `BoldItalic`).
pub(crate) fn file_part(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether a build `--out` names one font file (a `.ttf`, `.otf`,
/// `.woff2` or `.woff` extension) rather than a folder to put files into.
fn is_font_file(out: &Path) -> bool {
    out.extension().is_some_and(|e| {
        ["ttf", "otf", "woff2", "woff"]
            .iter()
            .any(|f| e.eq_ignore_ascii_case(f))
    })
}

/// The file that a style of a family builds to, from the family's `--out`
/// file. The style's name goes before the extension (`out.ttf` →
/// `out-Bold.ttf`), in the folder that holds the `--out` file.
fn styled_path(out: &Path, style_name: &str) -> PathBuf {
    let stem = out
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ttf".to_owned());
    out.with_file_name(format!("{stem}-{}.{ext}", file_part(style_name)))
}

/// The family's first style, when the open font is another style of a
/// family. `overridden` and `match-family` compare with it. `None` in the
/// first style itself, or in a font that is a family of one.
pub(crate) fn family_first_style(
    session: &Session<UfoStore>,
) -> Result<Option<loveletter_font::Font>> {
    let Some(ds) = session.store().designspace_path() else {
        return Ok(None);
    };
    let first = UfoStore::open_style(ds, None)?;
    if first.ufo_path() == session.store().ufo_path() {
        return Ok(None);
    }
    Ok(Some(first.load()?))
}

/// `font styles`: every source of the family, first style first, with the
/// glyphs that each later style draws its own way. Then the masters, which are
/// drawn from the first style's glyphs.
fn font_styles(session: &Session<UfoStore>) -> Result<Value> {
    let path = session
        .store()
        .designspace_path()
        .unwrap_or_else(|| session.store().ufo_path());
    let styles = UfoStore::family_styles(path)?;
    let mut first: Option<loveletter_font::Font> = None;
    let mut rows = Vec::new();
    for style in &styles {
        let font = if style.ufo == session.store().ufo_path() {
            session.font().clone()
        } else {
            UfoStore::open_style(path, Some(&style.name))?.load()?
        };
        let own: Vec<&str> = match &first {
            None => Vec::new(),
            Some(family) => font
                .glyphs
                .values()
                .filter(|g| {
                    family
                        .glyphs
                        .get(&g.name)
                        .is_none_or(|f| !loveletter_font::family::follows_family(&font, f, g))
                })
                .map(|g| g.name.as_str())
                .collect(),
        };
        rows.push(json!({
            "name": style.name,
            "kind": "source",
            "first": style.default,
            "location": style.location,
            "ufo": style.ufo.display().to_string(),
            "glyphs": font.glyphs.len(),
            "overridden": own,
        }));
        if first.is_none() {
            first = Some(font);
        }
    }
    if let Some(family) = &first {
        for master in &family.masters {
            rows.push(json!({
                "name": master.name,
                "kind": "master",
                "first": false,
                "location": master.location,
                "overridden": [],
            }));
        }
    }
    Ok(json!({ "styles": rows }))
}

fn glyph_summary(font: &loveletter_font::Font, g: &Glyph) -> Value {
    json!({
        "name": g.name,
        "script": font.script_of_glyph(g),
        "unicodes": g.unicodes.iter().map(|c| format!("U+{:04X}", *c as u32)).collect::<Vec<_>>(),
        "advance": g.advance,
        "status": g.status,
        "baked": g.baked,
        "strokes": g.strokes.len(),
        // The parts that it places: with strokes as well, the glyph is drawn
        // from both (`ł`), or twice (see `drawn_twice` in its review).
        "parts": g.components.len(),
        "contours": g.outline.len(),
    })
}

pub(crate) fn glyph_command(
    session: &mut Session<UfoStore>,
    cmd: GlyphCommand,
    dry_run: bool,
) -> Result<Value> {
    match cmd {
        GlyphCommand::List { status, baked } => {
            let want = status
                .map(|s| parse_enum::<GlyphStatus>("status", &s))
                .transpose()?;
            let font = session.font();
            let rows: Vec<Value> = font
                .ordered_glyphs()
                .filter(|g| want.is_none_or(|w| g.status == w))
                .filter(|g| !baked || g.baked)
                .map(|g| glyph_summary(font, g))
                .collect();
            Ok(json!({ "glyphs": rows }))
        }
        GlyphCommand::Measure {
            names,
            all,
            against,
            across,
        } if all || names.len() > 1 => {
            let font = session.font();
            let names: Vec<String> = crate::arguments::plain(names);
            let only = (!all).then_some(names.as_slice());
            let measured = loveletter_font::measure_glyphs(font, only)?;
            let glyphs: Vec<&Glyph> = measured
                .iter()
                .map(|m| font.glyph(&m.glyph))
                .collect::<Result<_>>()?;
            let mut rows = measured
                .iter()
                .map(to_value)
                .collect::<std::result::Result<Vec<Value>, _>>()?;
            // Each named glyph's parts and their room, and in the face that
            // --against names. The table of the whole font leaves them out:
            // each part is drawn to measure it, and on Sea of Love that took
            // the table from 10 to 33 seconds.
            match against {
                Some(spec) => {
                    let face =
                        crate::part_measure::open_against(&spec, &glyphs, &font.info.style_name)?;
                    for (row, glyph) in rows.iter_mut().zip(&glyphs) {
                        crate::part_measure::add_parts(font, glyph, Some(&face), row)?;
                    }
                }
                None if !all => crate::part_measure::add_parts_each(font, &glyphs, &mut rows)?,
                None => {}
            }
            // Each named glyph's strokes at their narrowest, as for one glyph.
            // The table of the whole font leaves them out, as it does the parts.
            if !all {
                for (row, glyph) in rows.iter_mut().zip(&glyphs) {
                    if let Value::Object(m) = row {
                        let widths = loveletter_font::stroke_width::stroke_widths(font, glyph)?;
                        m.insert("strokes".into(), to_value(&widths)?);
                        insert_across(m, glyph, &across)?;
                    }
                }
            }
            Ok(json!({ "glyphs": rows }))
        }
        GlyphCommand::Measure {
            names,
            against,
            across,
            ..
        } => {
            let font = session.font();
            let name = names.first().map(GlyphName::as_str).unwrap_or_default();
            let glyph = font.glyph(name)?;
            let mut v = to_value(&loveletter_font::measure_glyph(font, glyph)?)?;
            // Stems crowded in a monospace cell are drawn with relief. Report how.
            if let Some(relief) =
                loveletter_font::crowded_stems::relief(font, glyph, font.style_of(glyph))?
                && let Value::Object(m) = &mut v
            {
                m.insert("crowded_stems".into(), to_value(&relief)?);
            }
            // How wide each stroke is drawn where it is narrowest, against the
            // width that its pen draws there in full.
            if let Value::Object(m) = &mut v {
                let widths = loveletter_font::stroke_width::stroke_widths(font, glyph)?;
                m.insert("strokes".into(), to_value(&widths)?);
                insert_across(m, glyph, &across)?;
            }
            // Each part's room in the glyph, and in the face that --against names.
            let face = against
                .map(|spec| {
                    crate::part_measure::open_against(&spec, &[glyph], &font.info.style_name)
                })
                .transpose()?;
            crate::part_measure::add_parts(font, glyph, face.as_ref(), &mut v)?;
            Ok(v)
        }
        GlyphCommand::Diff { name, steps } => {
            to_value(&crate::glyph_diff::glyph_diff(session, &name, steps)?)
        }
        GlyphCommand::Review { names, fix } => {
            let font = session.font();
            let glyphs: Vec<&Glyph> = names.iter().map(|n| font.glyph(n)).collect::<Result<_>>()?;
            // What the glyphs are measured against is measured once for all.
            let reviews = loveletter_font::review_glyphs(font, &glyphs)?;
            let mut rows = Vec::with_capacity(reviews.len());
            for review in reviews {
                let mut findings = review.findings;
                // How well the glyph can be read, beside how it measures. The
                // platform's recogniser reads it when there is one. Otherwise
                // the reply gives the reason that it was not read.
                let legibility = loveletter_compile::legibility::read_glyph(font, &review.glyph);
                findings.extend(legibility.findings());
                findings.sort_by_key(|f| f.severity);
                rows.push((review.glyph, findings, legibility));
            }
            let fixes = if fix {
                let about: Vec<(Option<&str>, &loveletter_font::Finding)> = rows
                    .iter()
                    .flat_map(|(name, findings, _)| {
                        findings.iter().map(move |f| (Some(name.as_str()), f))
                    })
                    .collect();
                Some(to_value(&fixes_of(session, &about, dry_run)?)?)
            } else {
                None
            };
            let mut v = match rows.as_slice() {
                [(name, findings, legibility)] if names.len() == 1 => {
                    json!({ "glyph": name, "findings": findings, "legibility": legibility })
                }
                _ => json!({
                    "glyphs": rows
                        .iter()
                        .map(|(name, findings, legibility)| {
                            json!({ "glyph": name, "findings": findings, "legibility": legibility })
                        })
                        .collect::<Vec<_>>()
                }),
            };
            if let Some(fixes) = fixes {
                v["fixes"] = fixes;
            }
            Ok(v)
        }
        GlyphCommand::Show { names, all, fields } => {
            crate::glyph_show::glyph_show(session, &plain(names), all, fields.as_deref())
        }
        GlyphCommand::MatchFamily { name } => {
            let Some(default) = family_first_style(session)? else {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "say which style to bring back to the family",
                )
                .with_hint(format!(
                    "Pass --in-style <name>, e.g. `glyph match-family {name} --in-style Bold`; `font styles` lists the styles."
                )));
            };
            let op = loveletter_font::family::match_family(&default, session.font(), &name)?;
            // Matching the family edits this style alone.
            FAMILY.with(|f| f.borrow_mut().only = true);
            execute(session, op, dry_run)
        }
        GlyphCommand::New {
            name,
            code_ligature_of: Some(parts),
            ..
        } => {
            let addition = loveletter_font::code_ligatures::new_code_ligature_op(
                session.font(),
                name.as_deref(),
                &plain(parts),
            )?;
            let reply = execute(session, addition.op, dry_run)?;
            Ok(json!({ "added": addition.added, "reply": reply }))
        }
        GlyphCommand::New {
            name,
            unicode,
            advance,
            ligature_of,
            whole_word,
            calt,
            code_ligature_of: None,
        } => {
            let Some(name) = name else {
                return Err(Error::new(ErrorCode::Usage, "say the new glyph's name")
                    .with_hint("Pass it first, e.g. `glyph new a --unicode U+0061`; only `--code-ligature-of` names the glyph itself."));
            };
            let unicodes = unicode
                .unwrap_or_default()
                .iter()
                .map(|s| parse_unicode(s))
                .collect::<Result<Vec<char>>>()?;
            let Some(parts) = ligature_of else {
                return execute(
                    session,
                    Op::AddGlyph {
                        name: name.into(),
                        unicodes,
                        advance: advance.unwrap_or(500.0),
                    },
                    dry_run,
                );
            };
            let kind = if whole_word {
                loveletter_font::model::LigatureKind::WholeWord
            } else if calt {
                loveletter_font::model::LigatureKind::Calt
            } else {
                loveletter_font::model::LigatureKind::Liga
            };
            let op = loveletter_font::ops::new_ligature_op(
                session.font(),
                &name,
                &plain(parts),
                kind,
                unicodes,
                advance,
            )?;
            execute(session, op, dry_run)
        }
        GlyphCommand::Delete {
            name,
            with_dependents,
            detach,
            recompose,
        } => {
            use loveletter_font::dependents::OnDependents;
            let on_dependents = if with_dependents {
                OnDependents::Delete
            } else if recompose {
                OnDependents::Recompose
            } else if detach {
                OnDependents::Detach
            } else {
                OnDependents::Refuse
            };
            let deletion =
                loveletter_font::dependents::delete_op(session.font(), &name, on_dependents)?;
            let mut reply = execute(session, deletion.op, dry_run)?;

            if let Value::Object(m) = &mut reply {
                m.insert("deleted".into(), to_value(&deletion.deleted)?);
                m.insert("detached".into(), to_value(&deletion.detached)?);
                if recompose {
                    m.insert("recomposed".into(), to_value(&deletion.recomposed)?);
                }
            }
            Ok(reply)
        }
        GlyphCommand::Transform {
            name,
            scale_x,
            scale_y,
            about,
        } => glyph_transform(session, name.into(), scale_x, scale_y, about, dry_run),
        GlyphCommand::Flourish {
            names,
            all_capitals,
            kind,
            reach,
            remove,
        } => {
            use loveletter_font::FlourishKind;
            let request = loveletter_font::flourish::Request {
                glyphs: plain(names),
                all_capitals,
                kind: kind.map(|kind| match kind {
                    crate::FlourishKindArgument::Canopy => FlourishKind::Canopy,
                    crate::FlourishKindArgument::Undersweep => FlourishKind::Undersweep,
                    crate::FlourishKindArgument::Bar => FlourishKind::Bar,
                }),
                reach,
                remove,
            };
            let done = loveletter_font::flourish::flourish(session.font(), &request)?;
            let mut v = to_value(&done)?;
            if let Some(op) = done.op {
                crate::han_compose::take_batch_reply(&mut v, execute(session, op, dry_run)?);
            }
            Ok(v)
        }
        GlyphCommand::SetSidebearings {
            name,
            left,
            right,
            left_by,
            right_by,
        } => {
            if left.is_none() && right.is_none() && left_by.is_none() && right_by.is_none() {
                return Err(Error::new(ErrorCode::Usage, "say which side to set")
                    .with_hint("Pass --left, --right, or both, or move a side with --left-by or --right-by."));
            }
            // A move by an amount starts from the sidebearings as they are,
            // as `glyph measure` reads them (the body of a joining letter).
            let (left, right) = if left_by.is_some() || right_by.is_some() {
                let font = session.font();
                let glyph = font.glyph(name.as_str())?;
                let Some((now_left, now_right)) =
                    loveletter_font::spacing::sidebearings_of(font, glyph)?
                else {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("`{name}` has no ink to measure its sidebearings from"),
                    )
                    .with_hint(
                        "Draw the glyph first, or set its advance with `glyph set-advance`.",
                    ));
                };
                (
                    left.or(left_by.map(|by| now_left + by)),
                    right.or(right_by.map(|by| now_right + by)),
                )
            } else {
                (left, right)
            };
            let letter = name.to_string();
            with_relatives_left_behind(session, &letter, |session| {
                execute(
                    session,
                    Op::SetSidebearings {
                        glyph: letter.clone(),
                        left,
                        right,
                    },
                    dry_run,
                )
            })
        }
        GlyphCommand::Derive { names, .. } if names.len() == 1 => execute(
            session,
            Op::DeriveGlyph {
                glyph: names[0].to_string(),
            },
            dry_run,
        ),
        GlyphCommand::Derive { names, .. } if names.len() > 1 => {
            let label = format!("derive {} glyphs", names.len());
            let ops = names
                .into_iter()
                .map(|glyph| Op::DeriveGlyph {
                    glyph: glyph.into(),
                })
                .collect();
            execute(
                session,
                Op::Batch {
                    label: Some(label),
                    ops,
                },
                dry_run,
            )
        }
        GlyphCommand::Derive { all, .. } => {
            if !all {
                return Err(Error::new(ErrorCode::Usage, "say which glyph to derive")
                    .with_hint("Pass a glyph name, or --all for every placeholder with strokes."));
            }
            let op = loveletter_font::derive_all_op(session.font())?;
            execute(session, op, dry_run)
        }
        GlyphCommand::SetSkeleton { name, strokes } => {
            let strokes: Vec<Stroke> = json_arg("strokes", &strokes)?;
            // A drawing is strokes plus parts. New strokes replace the old
            // strokes, and the parts stay, drawn under them. Say so, and
            // explain how to drop the parts.
            let kept: Vec<String> = session
                .font()
                .glyphs
                .get(name.as_str())
                .map(|g| {
                    let mut parts: Vec<String> = Vec::new();
                    for c in &g.components {
                        if !parts.contains(&c.base) {
                            parts.push(c.base.clone());
                        }
                    }
                    parts
                })
                .unwrap_or_default();
            let mut reply = execute(
                session,
                Op::SetStrokes {
                    glyph: name.to_string(),
                    strokes,
                },
                dry_run,
            )?;
            if !kept.is_empty()
                && let Value::Object(m) = &mut reply
            {
                // The styles that took the strokes place the parts under
                // them too. Dropping the parts here drops them there,
                // except in a style that places them its own way.
                let took: Vec<String> = m
                    .get("styles")
                    .and_then(Value::as_array)
                    .map(|styles| {
                        styles
                            .iter()
                            .filter(|s| s["carried"] == true)
                            .filter_map(|s| s["style"].as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut hint = format!(
                    "`{name}` still places {}, drawn with the new strokes. Drop one with `glyph remove-part {name} <part>`, or all with `glyph set-components {name} --components none`.",
                    kept.join(", ")
                );
                if !took.is_empty() {
                    hint.push_str(&format!(
                        " {} took the strokes too: the same command drops the parts there as well. A style that places the parts its own way keeps them. That command's reply names the style, and the command that gives it the family's drawing.",
                        list_words(&took)
                    ));
                }
                m.insert("kept_parts".into(), json!(kept));
                m.insert("hint".into(), json!(hint));
            }
            Ok(with_drawn_twice(session.font(), &name, reply))
        }
        GlyphCommand::SetPenScale {
            name,
            scale,
            at_most,
        } => execute(
            session,
            Op::SetPenScale {
                glyph: name.into(),
                scale: Some(scale),
                at_most,
            },
            dry_run,
        ),
        GlyphCommand::SetApex { name, kind } => execute(
            session,
            Op::SetGlyphApex {
                glyph: name.into(),
                apex: match kind {
                    crate::ApexChoice::Round => Some(loveletter_font::GlyphApex::Round),
                    crate::ApexChoice::Flat => Some(loveletter_font::GlyphApex::Flat),
                    crate::ApexChoice::Pointed => Some(loveletter_font::GlyphApex::Pointed),
                    crate::ApexChoice::Pen => Some(loveletter_font::GlyphApex::Pen),
                    crate::ApexChoice::Style => None,
                },
            },
            dry_run,
        ),
        GlyphCommand::SetPen { name, pen } => {
            let pen: Pen = json_arg("pen", &pen)?;
            execute(
                session,
                Op::SetGlyphPen {
                    glyph: name.into(),
                    pen: Some(pen),
                },
                dry_run,
            )
        }
        GlyphCommand::SetEnd {
            name,
            stroke,
            at,
            kind,
            terminal,
        } => {
            let at_start = match at.as_str() {
                "start" => true,
                "end" => false,
                other => {
                    return Err(Error::new(
                        ErrorCode::Usage,
                        format!("`--at {other}` is not an end"),
                    )
                    .with_hint("Pass `--at start` or `--at end`."));
                }
            };
            let terminal: Option<loveletter_font::model::Terminal> = match (kind, terminal) {
                (_, Some(json)) => Some(json_arg("terminal", &json)?),
                (Some(kind), None) => {
                    let wanted = kind.replace('-', "_");
                    let Some(choice) = loveletter_font::stroke_end::EndChoice::ALL
                        .into_iter()
                        .find(|c| {
                            to_value(c).ok().and_then(|v| v.as_str().map(str::to_owned))
                                == Some(wanted.clone())
                        })
                    else {
                        return Err(Error::new(
                            ErrorCode::Usage,
                            format!("`{kind}` is not a kind of end"),
                        )
                        .with_hint("Use one of: plain, bare, butt, round, square, flat, ball, serif, bracketed-serif, wedge-serif, beak, flare; or pass --terminal <json>."));
                    };
                    choice.terminal()
                }
                (None, None) => {
                    return Err(Error::new(ErrorCode::Usage, "say what the end becomes")
                        .with_hint("Pass `--kind <kind>` (plain leaves it to the font, bare keeps it without a serif) or `--terminal <json>`."));
                }
            };
            let op = loveletter_font::stroke_end::set_end_op(
                session.font().glyph(&name)?,
                &stroke,
                at_start,
                terminal,
            )?;
            execute(session, op, dry_run)
        }
        GlyphCommand::SetRole { name, stroke, role } => {
            let role = loveletter_font::stroke_role::parse_role(&role)?;
            let op = loveletter_font::stroke_role::set_role_op(
                session.font().glyph(&name)?,
                &stroke,
                role,
            )?;
            execute(session, op, dry_run)
        }
        GlyphCommand::SetWidth {
            name,
            stroke,
            width,
        } => {
            let width: loveletter_font::model::WidthProfile = json_arg("width", &width)?;
            let op = loveletter_font::width_rules::set_width_op(
                session.font().glyph(&name)?,
                &stroke,
                width,
            )?;
            execute(session, op, dry_run)
        }
        GlyphCommand::Join { name, choice } => {
            let joins = match choice {
                crate::JoinChoice::On => Some(true),
                crate::JoinChoice::Off => Some(false),
                crate::JoinChoice::Auto => None,
            };
            let op = loveletter_font::cursive::set_join(session.font(), &name, joins)?;
            execute(session, op, dry_run)
        }
        GlyphCommand::ClearPen { name } => execute(
            session,
            Op::SetGlyphPen {
                glyph: name.into(),
                pen: None,
            },
            dry_run,
        ),
        GlyphCommand::SetAdvance { name, advance } => {
            let letter = name.to_string();
            with_relatives_left_behind(session, &letter, |session| {
                execute(
                    session,
                    Op::SetAdvance {
                        glyph: letter.clone(),
                        advance,
                    },
                    dry_run,
                )
            })
        }
        GlyphCommand::SetUnicodes { name, unicode } => {
            let unicodes = unicode
                .iter()
                .map(|s| parse_unicode(s))
                .collect::<Result<Vec<char>>>()?;
            execute(
                session,
                Op::SetUnicodes {
                    glyph: name.into(),
                    unicodes,
                },
                dry_run,
            )
        }
        GlyphCommand::SetAnchors { name, anchors } => {
            let anchors: Vec<Anchor> = json_arg("anchors", &anchors)?;
            // A baked glyph's marks are read off its shapes, each with an
            // anchor. Setting an anchor somewhere else moves its mark there.
            let moves = loveletter_font::mark_seating::baked_mark_moves(
                session.font(),
                session.font().glyph(&name)?,
                &anchors,
            )?;
            let mut reply = execute(
                session,
                Op::SetAnchors {
                    glyph: name.into(),
                    anchors,
                },
                dry_run,
            )?;
            if !moves.is_empty()
                && let Some(object) = reply.as_object_mut()
            {
                object.insert(
                    "moved_marks".into(),
                    serde_json::to_value(&moves)
                        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?,
                );
            }
            Ok(reply)
        }
        GlyphCommand::Alternate {
            name,
            of,
            feature,
            set_name,
            language,
            remove,
        } => crate::alternates::alternate(
            session,
            &name,
            crate::alternates::AlternateArgs {
                of: of.as_deref(),
                feature: feature.as_deref(),
                name: set_name.as_deref(),
                language: language.as_deref(),
                remove,
            },
            dry_run,
        ),
        GlyphCommand::SetLocaleForm {
            name,
            of,
            locale,
            remove,
        } => crate::locale_forms::set_locale_form(
            session,
            &name,
            of.as_deref(),
            locale.as_deref(),
            remove,
            dry_run,
        ),
        GlyphCommand::SetLigature {
            name,
            of,
            calt,
            whole_word,
        } => execute(
            session,
            Op::SetLigature {
                glyph: name.into(),
                components: of
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
                kind: if whole_word {
                    LigatureKind::WholeWord
                } else if calt {
                    LigatureKind::Calt
                } else {
                    LigatureKind::Liga
                },
            },
            dry_run,
        ),
        GlyphCommand::PlaceMark {
            name,
            mark,
            at,
            scale,
            rotate,
        } => crate::marks::place_mark(session, name.into(), mark, &at, scale, rotate, dry_run),
        GlyphCommand::RemoveMark { name, mark, at } => {
            crate::marks::remove_mark(session, name.into(), mark, at.as_deref(), dry_run)
        }
        GlyphCommand::AddShape { name, shape } => {
            crate::marks::add_shape(session, name.into(), &shape, dry_run)
        }
        GlyphCommand::SetShapes { name, shapes } => {
            crate::marks::set_shapes(session, name.into(), &shapes, dry_run)
        }
        GlyphCommand::Link { name, to } => crate::parts::link(session, &name, &to, dry_run),
        GlyphCommand::Detach { name, part } => {
            crate::parts::detach(session, &name, part.as_deref(), dry_run)
        }
        GlyphCommand::AddPart {
            name,
            part,
            at,
            scale,
            rotate,
        } => crate::parts::add_part(session, &name, &part, at.as_deref(), scale, rotate, dry_run),
        GlyphCommand::RemovePart { name, part } => {
            crate::parts::remove_part(session, &name, &part, dry_run)
        }
        GlyphCommand::SetComponents { name, components } => {
            // `none` clears them, as the help says; `[]` does too.
            let components: Vec<Component> = if components.trim() == "none" {
                Vec::new()
            } else {
                json_arg("components", &components)?
            };
            refuse_a_placement_that_seating_overrides(session.font(), &name, &components)?;
            let reply = execute(
                session,
                Op::SetComponents {
                    glyph: name.to_string(),
                    components,
                },
                dry_run,
            )?;
            let reply = crate::parts::with_part_drawings(session.font(), reply);
            Ok(with_drawn_twice(session.font(), &name, reply))
        }
        GlyphCommand::Compose {
            names,
            ids,
            redraw,
            all,
            stale,
            operator,
        } => match ids {
            Some(ids) => {
                let [name] = names.as_slice() else {
                    return Err(Error::new(
                        ErrorCode::Usage,
                        format!(
                            "--ids gives the structure of one glyph, and {} were named",
                            names.len()
                        ),
                    )
                    .with_hint(
                        "Name one glyph with --ids (`glyph compose uni6D77 --ids ⿰氵每`), or leave \
                         --ids out to lay out each named glyph again from the structure it keeps.",
                    ));
                };
                crate::han_compose::compose_glyph(session, name, &ids, redraw, dry_run)
            }
            None => crate::han_compose::compose_again(
                session,
                &plain(names),
                all,
                stale,
                operator.as_deref(),
                dry_run,
            ),
        },
        GlyphCommand::ComposeFromLetter {
            name,
            from,
            mirror,
            open_bowl,
            close_bowl,
            add_bar,
            bar_at,
            lengthen_tail,
            redraw,
        } => {
            let tweaks = loveletter_font::compose_from_letter::ComposeTweaks {
                mirror,
                open_bowl,
                close_bowl,
                add_bar,
                bar_at,
                lengthen_tail,
            };
            let composed = loveletter_font::compose_from_letter::compose_from_letter(
                session.font(),
                &name,
                &from,
                tweaks,
                redraw,
            )?;
            let mut out = to_value(&composed)?;
            if let Some(op) = composed.op {
                out["reply"] = execute(session, op, dry_run)?;
            }
            Ok(out)
        }
        GlyphCommand::RedrawLigature { name, all } => {
            let redraw = match (name, all) {
                (Some(name), _) => loveletter_font::compose::redraw_op(session.font(), &name)?,
                (None, _) => loveletter_font::compose::redraw_all_op(session.font()),
            };
            let reply = match redraw.op {
                Some(op) => execute(session, op, dry_run)?,
                None => Value::Null,
            };
            let next_step = if !redraw.redrawn.is_empty() {
                "Each redrawn ligature now follows its letters; undo this step to keep the old drawing."
            } else if !redraw.kept.is_empty() {
                "Nothing was redrawn: see `kept` for why each stayed."
            } else {
                "Every ligature is already drawn from its letters as they are."
            };
            Ok(json!({
                "redrawn": redraw.redrawn,
                "unchanged": redraw.unchanged,
                "kept": redraw.kept,
                "next_step": next_step,
                "reply": reply,
            }))
        }
        GlyphCommand::DrawLeftForm { parts } => {
            let drawn =
                loveletter_font::reduced_forms::draw_left_forms(session.font(), &plain(parts))?;
            let mut v = to_value(&drawn)?;
            if let Some(op) = drawn.op {
                crate::han_compose::take_batch_reply(&mut v, execute(session, op, dry_run)?);
            }
            Ok(v)
        }
        GlyphCommand::DrawWideForm { parts } => {
            let drawn =
                loveletter_font::reduced_forms::draw_wide_forms(session.font(), &plain(parts))?;
            let mut v = to_value(&drawn)?;
            if let Some(op) = drawn.op {
                crate::han_compose::take_batch_reply(&mut v, execute(session, op, dry_run)?);
            }
            Ok(v)
        }
        GlyphCommand::PositionForm {
            name,
            of,
            position,
            clear,
        } => crate::han_compose::position_form(
            session,
            &name,
            of.as_deref(),
            position.as_deref(),
            clear,
            dry_run,
        ),
        GlyphCommand::SetShaping { name, shaping, .. } => {
            let shaping: Option<Shaping> = match &shaping {
                Some(json) => Some(json_arg("shaping", json)?),
                None => None,
            };
            execute(
                session,
                Op::SetShaping {
                    glyph: name.into(),
                    shaping,
                },
                dry_run,
            )
        }
        GlyphCommand::SetReordering {
            name, reordering, ..
        } => {
            let reordering: Option<Reordering> = match &reordering {
                Some(json) => Some(json_arg("reordering", json)?),
                None => None,
            };
            execute(
                session,
                Op::SetReordering {
                    glyph: name.into(),
                    reordering,
                },
                dry_run,
            )
        }
        GlyphCommand::Copy {
            name,
            from,
            as_name,
        } => {
            let label = from.display().to_string();
            let source = crate::batch_commands::font_to_borrow_from(&from)?;
            let copied = loveletter_font::glyph_copy::copy_glyph(
                session.font(),
                &source,
                &label,
                &name,
                as_name.as_deref(),
            )?;
            let reply = execute(session, copied.op.clone(), dry_run)?;
            let mut out = to_value(&copied)?;
            out["from"] = json!(label);
            out["reply"] = reply;
            Ok(out)
        }
        GlyphCommand::Override(command) => {
            crate::outline_overrides::override_command(session, command, dry_run)
        }
        GlyphCommand::FitSkeleton { name, tolerance } => {
            crate::skeleton_fit::fit(session, &name, tolerance, dry_run)
        }
        GlyphCommand::Bake { name } => execute(session, Op::Bake { glyph: name.into() }, dry_run),
        GlyphCommand::Unbake { name } => {
            execute(session, Op::Unbake { glyph: name.into() }, dry_run)
        }
        GlyphCommand::ExtractStrokes {
            name: Some(name),
            keep_reference,
            ..
        } => {
            let glyph = session.font().glyph(&name)?;
            let before = glyph.outline.clone();
            let pen = pen_of(session.font(), glyph);
            // When the reference is kept, the outline is first written as the
            // foreground, and both ops go in one batch, as one undo step.
            // A dry run writes nothing, so it previews only the extraction.
            let (op, reference) = if keep_reference && !dry_run {
                let (op, path) = loveletter_font::extract_strokes_keeping_reference(
                    session.font(),
                    session.store().root(),
                    &name,
                )?;
                (op, Some(path))
            } else {
                (
                    Op::ExtractStrokes {
                        glyph: name.to_string(),
                    },
                    keep_reference.then(|| {
                        loveletter_font::reference_file(session.store().root(), &name, "svg")
                    }),
                )
            };
            let reply = execute(session, op, dry_run)?;
            // A batch replies with names, not the glyph, so read the glyph back.
            let after: Glyph = match reply.get("glyph") {
                Some(glyph) => serde_json::from_value(glyph.clone())
                    .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?,
                None => session.font().glyph(&name)?.clone(),
            };
            let mismatch = loveletter_font::mismatch(&before, &after.outline)?;
            Ok(json!({
                "reference": reference.map(|p| p.display().to_string()),
                "strokes": after.strokes.iter().map(|s| json!({
                    "id": s.id,
                    "role": s.role,
                    "width": s.width,
                })).collect::<Vec<_>>(),
                "found": after.strokes.len(),
                "fidelity": (1.0 - mismatch).max(0.0),
                "mismatch": mismatch,
                "off_pen": off_pen(&before, &after.strokes, &pen),
                "reply": reply,
            }))
        }
        GlyphCommand::ExtractStrokes {
            name: None,
            all,
            keep_reference,
        } => {
            if !all {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "say which glyph to extract strokes from",
                )
                .with_hint("Pass a glyph name, or --all for every baked glyph."));
            }
            // What each glyph was before, so that the fidelity can be measured
            // afterwards. Also the glyphs that cannot take part, each with its
            // reason.
            let mut before: Vec<(String, Vec<Contour>, Pen)> = Vec::new();
            let mut skipped: Vec<Value> = Vec::new();
            for g in session.font().ordered_glyphs() {
                let reason = if !g.baked {
                    Some("not baked; its strokes already drive it")
                } else if g.outline.is_empty() {
                    Some("empty outline")
                } else if loveletter_font::mismatch(&g.outline, &g.outline).is_err() {
                    Some("the outline has no ink")
                } else {
                    None
                };
                match reason {
                    Some(reason) => skipped.push(json!({ "glyph": g.name, "reason": reason })),
                    None => {
                        before.push((g.name.clone(), g.outline.clone(), pen_of(session.font(), g)))
                    }
                }
            }
            if before.is_empty() {
                return Err(
                    Error::new(ErrorCode::Validation, "no baked glyph to extract strokes from")
                        .with_hint(
                            "Import or trace glyphs first (`font import-glyphs`, `glyph autotrace`), or bake one with `glyph bake`.",
                        ),
                );
            }
            let batch_of = |session: &Session<UfoStore>, names: &[String]| -> Result<Op> {
                let mut ops = Vec::with_capacity(names.len());
                for name in names {
                    ops.push(if keep_reference && !dry_run {
                        loveletter_font::extract_strokes_keeping_reference(
                            session.font(),
                            session.store().root(),
                            name,
                        )?
                        .0
                    } else {
                        Op::ExtractStrokes {
                            glyph: name.clone(),
                        }
                    });
                }
                Ok(Op::Batch {
                    label: Some(format!("extract strokes of {} glyphs", names.len())),
                    ops,
                })
            };
            let mut names: Vec<String> = before.iter().map(|(n, _, _)| n.clone()).collect();
            let reply = match execute(session, batch_of(session, &names)?, dry_run) {
                Ok(reply) => reply,
                // One glyph's ink gave no strokes, and the batch rolled back.
                // Find the glyphs that failed, set them aside with the reason,
                // and run the batch again.
                Err(e) if e.code == ErrorCode::Validation => {
                    let mut kept = Vec::with_capacity(names.len());
                    for (name, outline, pen) in &before {
                        match loveletter_font::extract_strokes(outline, pen) {
                            Ok(_) => kept.push(name.clone()),
                            Err(err) => {
                                skipped.push(json!({ "glyph": name, "reason": err.message }));
                            }
                        }
                    }
                    if kept.is_empty() || kept.len() == names.len() {
                        return Err(e);
                    }
                    names = kept;
                    execute(session, batch_of(session, &names)?, dry_run)?
                }
                Err(e) => return Err(e),
            };
            // A dry run leaves the font as it was, so there is nothing to
            // measure. The reply lists the glyphs that would change.
            let mut glyphs: Vec<Value> = Vec::with_capacity(names.len());
            for (name, outline, pen) in &before {
                if !names.contains(name) {
                    continue;
                }
                if dry_run {
                    glyphs.push(json!({ "glyph": name }));
                    continue;
                }
                let after = session.font().glyph(name)?;
                let mismatch = loveletter_font::mismatch(outline, &after.outline)?;
                glyphs.push(json!({
                    "glyph": name,
                    "found": after.strokes.len(),
                    "fidelity": (1.0 - mismatch).max(0.0),
                    "off_pen": off_pen(outline, &after.strokes, pen),
                }));
            }
            Ok(json!({
                "glyphs": glyphs,
                "extracted": names.len(),
                "skipped": skipped,
                "reply": reply,
            }))
        }
        GlyphCommand::SetLayers { name, layers } => {
            let layers: Vec<loveletter_font::ColorLayer> = json_arg("layers", &layers)?;
            execute(
                session,
                Op::SetLayers {
                    glyph: name.into(),
                    layers,
                },
                dry_run,
            )
        }
        GlyphCommand::ImportSvg {
            name,
            file,
            unicode,
            advance,
        } => {
            let unicodes = unicode
                .unwrap_or_default()
                .iter()
                .map(|s| parse_unicode(s))
                .collect::<Result<Vec<char>>>()?;
            let svg = std::fs::read_to_string(&file).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot read {}: {e}", file.display()),
                )
            })?;
            let layers = svg_layers(&svg)?;
            if layers.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} has no coloured paths", file.display()),
                )
                .with_hint("SVG paths need a fill, like fill=\"#FF0000\"."));
            }
            let mut ops = Vec::new();
            if !session.font().glyphs.contains_key(name.as_str()) {
                ops.push(Op::AddGlyph {
                    name: name.to_string(),
                    unicodes: unicodes.clone(),
                    advance,
                });
            }
            ops.push(Op::SetLayers {
                glyph: name.to_string(),
                layers,
            });
            execute(
                session,
                Op::Batch {
                    label: Some(format!("import {name}")),
                    ops,
                },
                dry_run,
            )
        }
        GlyphCommand::Autotrace {
            name,
            file,
            unicode,
            advance,
        } => {
            let unicodes = unicode
                .unwrap_or_default()
                .iter()
                .map(|s| parse_unicode(s))
                .collect::<Result<Vec<char>>>()?;
            let img = open_sheet(&file)?;
            let rows = blobs_in(&img, full_frame(&img), LOOSE_GROWTH);
            let blobs: Vec<(u32, u32, u32, u32)> = rows.iter().flatten().copied().collect();
            let Some(ink) = blobs
                .iter()
                .copied()
                .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
            else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} has no ink to trace", file.display()),
                )
                .with_hint("Try a clearer, higher-contrast image."));
            };
            // A letter named by its code point keeps its place among the
            // font's lines. An `a` comes out at the x-height and an `A` at the
            // cap height, rather than every picture at one height.
            let known: Vec<KnownLetter> =
                unicodes.first().map(|ch| (*ch, ink)).into_iter().collect();
            let scale = line_scale(session.font(), &known, &rows);
            // The drawing sits on the baseline, as the font's letters do.
            let outline = trace_letter(&img, ink, ink.3, scale, advance)?;
            if outline.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{} traced to no paths", file.display()),
                )
                .with_hint("Try a clearer, higher-contrast image."));
            }
            let ops = glyph_ops(session.font(), name.to_string(), unicodes, advance, outline);
            execute(
                session,
                Op::Batch {
                    label: Some(format!("trace {name}")),
                    ops,
                },
                dry_run,
            )
        }
        GlyphCommand::SetBackground { name, file } => {
            let background = file.map(|f| f.display().to_string());
            execute(
                session,
                Op::SetBackground {
                    glyph: name.into(),
                    background,
                },
                dry_run,
            )
        }
        GlyphCommand::AddStroke {
            name,
            id,
            role,
            skeleton,
        } => {
            let font = session.font();
            let glyph = font.glyph(&name)?;
            if glyph.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{name}` is baked; its strokes do not drive it"),
                )
                .with_hint("Run `glyph unbake` (or `glyph extract-strokes`) first."));
            }
            if glyph.strokes.iter().any(|s| s.id == id) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{name}` already has a stroke `{id}`"),
                )
                .with_hint("Pick another id, or `glyph delete-stroke` that one first."));
            }
            let role = loveletter_font::stroke_role::parse_role(&role)?;
            let skeleton = match skeleton {
                Some(path) => SvgPath::new(path),
                // A stem that the person can drag into shape, at the glyph's
                // centre, from the baseline to the x-height.
                None => {
                    let x = glyph.advance / 2.0;
                    SvgPath::new(format!("M {x} {} L {x} 0", font.metrics.x_height))
                }
            };
            let stroke = Stroke {
                flourish: None,
                id,
                role,
                skeleton,
                start: None,
                end: None,
                width: loveletter_font::WidthProfile::Uniform,
            };
            let mut strokes = glyph.strokes.clone();
            strokes.push(stroke);
            execute(
                session,
                Op::SetStrokes {
                    glyph: name.into(),
                    strokes,
                },
                dry_run,
            )
        }
        GlyphCommand::DeleteStroke { name, stroke } => {
            let glyph = session.font().glyph(&name)?;
            if glyph.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{name}` is baked; its strokes do not drive it"),
                )
                .with_hint("Run `glyph unbake` (or `glyph extract-strokes`) first."));
            }
            let strokes: Vec<Stroke> = glyph
                .strokes
                .iter()
                .filter(|s| s.id != stroke)
                .cloned()
                .collect();
            if strokes.len() == glyph.strokes.len() {
                let known: Vec<&str> = glyph.strokes.iter().map(|s| s.id.as_str()).collect();
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("glyph `{name}` has no stroke `{stroke}`"),
                )
                .with_hint(format!("Its strokes are: {}.", known.join(", "))));
            }
            execute(
                session,
                Op::SetStrokes {
                    glyph: name.into(),
                    strokes,
                },
                dry_run,
            )
        }
        GlyphCommand::Hint {
            name: None,
            all,
            file,
            alphabet,
            ..
        } => {
            if !all {
                return Err(Error::new(ErrorCode::Usage, "say which glyph to hint")
                    .with_hint("Pass a glyph name, or --all with --alphabet for every letter on the sheet."));
            }
            let Some(alphabet) = alphabet else {
                return Err(
                    Error::new(ErrorCode::Usage, "--all needs the sheet's letters").with_hint(
                        "Pass --alphabet with the letters in the sheet's reading order.",
                    ),
                );
            };
            let img = open_sheet(&file)?;
            let blobs = scan_blobs(&img);
            let letters: Vec<char> = alphabet.chars().filter(|c| !c.is_whitespace()).collect();
            if letters.is_empty() {
                return Err(Error::new(ErrorCode::Validation, "--alphabet is empty")
                    .with_hint("List the sheet's letters in reading order."));
            }
            if blobs.len() < letters.len() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "the sheet has only {} shapes; the alphabet names {} letters",
                        blobs.len(),
                        letters.len()
                    ),
                )
                .with_hint(
                    "Check the alphabet order against the sheet, or `font scan --annotate` to see its boxes.",
                ));
            }
            // One crop for each letter that the font has a glyph for, all in one batch.
            let mut ops = Vec::with_capacity(letters.len());
            let mut hinted: Vec<Value> = Vec::with_capacity(letters.len());
            let mut skipped: Vec<Value> = Vec::new();
            for (ch, &(x0, y0, x1, y1)) in letters.iter().zip(&blobs) {
                let Some(glyph) = session
                    .font()
                    .ordered_glyphs()
                    .find(|g| g.unicodes.contains(ch))
                else {
                    skipped.push(json!({ "ch": ch, "reason": "the font has no glyph for it" }));
                    continue;
                };
                let name = glyph.name.clone();
                let crop = loveletter_font::reference_file(session.store().root(), &name, "png");
                crop_to_png(&img, x0, y0, x1, y1, &crop)?;
                hinted.push(json!({
                    "glyph": name,
                    "ch": ch,
                    "box": [x0, y0, x1 - x0 + 1, y1 - y0 + 1],
                    "background": crop.display().to_string(),
                }));
                ops.push(Op::SetBackground {
                    glyph: name,
                    background: Some(crop.display().to_string()),
                });
            }
            if ops.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "no letter of the alphabet has a glyph in the font",
                )
                .with_hint("Add them with `glyph new --unicode`, or `font add-template`."));
            }
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(format!("hint {} glyphs", ops.len())),
                    ops,
                },
                dry_run,
            )?;
            Ok(json!({
                "hinted": hinted,
                "skipped": skipped,
                "unnamed_shapes": blobs.len() - letters.len(),
                "reply": reply,
            }))
        }
        GlyphCommand::Hint {
            name: Some(name),
            file,
            letter,
            alphabet,
            box_at,
            ..
        } => {
            let img = open_sheet(&file)?;
            let (x0, y0, x1, y1) = match (&box_at, letter, alphabet) {
                // A box on the picture, in the form that a boxes file uses.
                // There is no letter to look up and no alphabet to count through.
                (Some(spec), _, _) => {
                    let (x, y, w, h) = parse_box(spec)?;
                    clamp_frame([x, y, w, h], &img)
                }
                (None, Some(letter), Some(alphabet)) => {
                    let blobs = scan_blobs(&img);
                    let index = alphabet.chars().position(|c| c == letter).ok_or_else(|| {
                        Error::new(
                            ErrorCode::Validation,
                            format!("`{letter}` is not in the alphabet"),
                        )
                        .with_hint("List the sheet's letters in reading order.")
                    })?;
                    *blobs.get(index).ok_or_else(|| {
                        Error::new(
                            ErrorCode::Validation,
                            format!(
                                "the sheet has only {} letters; `{letter}` is #{}",
                                blobs.len(),
                                index + 1
                            ),
                        )
                        .with_hint("Check the alphabet order against the sheet.")
                    })?
                }
                _ => {
                    return Err(Error::new(ErrorCode::Usage, "no letter and no box to take")
                        .with_hint("Give --letter with --alphabet, or --box x,y,w,h."));
                }
            };
            let crop = loveletter_font::reference_file(session.store().root(), &name, "png");
            crop_to_png(&img, x0, y0, x1, y1, &crop)?;
            execute(
                session,
                Op::SetBackground {
                    glyph: name.into(),
                    background: Some(crop.display().to_string()),
                },
                dry_run,
            )
        }
        GlyphCommand::SetForeground { name, file } => {
            let foreground = file.map(|f| f.display().to_string());
            execute(
                session,
                Op::SetForeground {
                    glyph: name.into(),
                    foreground,
                },
                dry_run,
            )
        }
        GlyphCommand::Curve { name, handle, line } => execute(
            session,
            Op::SetSegmentCurve {
                glyph: name.into(),
                handle,
                curve: !line,
            },
            dry_run,
        ),
        GlyphCommand::MoveHandle {
            name,
            handle,
            dx,
            dy,
            alone,
        } => {
            // The same arithmetic that the editors run on a drag. It is
            // recorded as the whole-skeleton op that every surface shares.
            let glyph = session.font().glyph(&name)?;
            let moved = if alone {
                loveletter_font::move_handle_alone(glyph, &handle, dx, dy)?
            } else {
                loveletter_font::move_handle(glyph, &handle, dx, dy)?
            };
            execute(session, moved_op(&name, moved), dry_run)
        }
        GlyphCommand::AddPoint { name, handle } => {
            // As for `move-handle`, the split is worked out here. It is recorded
            // as the whole-skeleton op that every surface shares, in one undo step.
            let glyph = session.font().glyph(&name)?;
            let (moved, new) = loveletter_font::add_point(glyph, &handle)?;
            let mut reply = execute(session, moved_op(&name, moved), dry_run)?;
            if let Value::Object(m) = &mut reply {
                m.insert("handle".into(), to_value(&new)?);
            }
            Ok(reply)
        }
        GlyphCommand::Aperture { names, by } => {
            let (op, changes, skipped) =
                loveletter_font::aperture_op(session.font(), &plain(names), by)?;
            let mut reply = execute(session, op, dry_run)?;
            if let Value::Object(m) = &mut reply {
                m.insert("apertures".into(), to_value(&changes)?);
                m.insert("skipped".into(), to_value(&skipped)?);
            }
            Ok(reply)
        }
        GlyphCommand::DeletePoint { name, handle } => {
            let glyph = session.font().glyph(&name)?;
            let moved = loveletter_font::delete_point(glyph, &handle)?;
            execute(session, moved_op(&name, moved), dry_run)
        }
        GlyphCommand::SetOutline { name, outline } => {
            let outline: Vec<Contour> = json_arg("outline", &outline)?;
            execute(
                session,
                Op::SetOutline {
                    glyph: name.into(),
                    outline,
                },
                dry_run,
            )
        }
        GlyphCommand::Restore { glyph } => {
            let shown: Value = json_arg("glyph", &glyph)?;
            let mut glyphs = crate::glyph_show::restorable(session.font(), shown)?;
            let op = if glyphs.len() == 1 {
                Op::RestoreGlyph {
                    glyph: glyphs.remove(0),
                }
            } else if glyphs.is_empty() {
                return Err(Error::new(ErrorCode::Validation, "no glyph to restore")
                    .with_hint("Pass a glyph as `glyph show` prints it."));
            } else {
                Op::Batch {
                    label: Some(format!("restore {} glyphs", glyphs.len())),
                    ops: glyphs
                        .into_iter()
                        .map(|glyph| Op::RestoreGlyph { glyph })
                        .collect(),
                }
            };
            execute(session, op, dry_run)
        }
        GlyphCommand::Context {
            name,
            with,
            out,
            height,
            show,
            transparent,
        } => glyph_context(
            session.font(),
            &name,
            with,
            out.map(PathBuf::from),
            height,
            &show,
            transparent,
        ),
        GlyphCommand::Plugs { name } => {
            let font = session.font();
            let glyph = font.glyph(&name)?;
            Ok(json!({
                "glyph": name,
                "joined": loveletter_font::cursive::is_joined(font),
                "plugs": loveletter_font::plugs::plugs(font, glyph),
                "ends": loveletter_font::plugs::plug_ends(font, glyph)?,
            }))
        }
        GlyphCommand::Plug {
            name,
            handle,
            height,
        } => {
            let high = match height.as_deref().map(str::trim) {
                None => None,
                Some("low") => Some(false),
                Some("high") => Some(true),
                Some(other) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("`{other}` is not a plug height"),
                    )
                    .with_hint(
                        "Use --height low or --height high, or leave it out for the nearer plug.",
                    ));
                }
            };
            let font = session.font();
            let (plug, moved) =
                loveletter_font::plugs::plug_in(font, font.glyph(&name)?, &handle, high)?;
            let mut reply = execute(session, moved_op(&name, moved), dry_run)?;
            if let Value::Object(m) = &mut reply {
                m.insert("plug".into(), to_value(&plug)?);
            }
            Ok(reply)
        }
    }
}

/// `glyph context`: the glyph in its context line, and the picture of it.
/// `glyph transform`: the op, and in the reply what it moved the glyph by
/// (`transformed`).
fn glyph_transform(
    session: &mut Session<UfoStore>,
    name: String,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    about: crate::TransformAbout,
    dry_run: bool,
) -> Result<Value> {
    if scale_x.is_none() && scale_y.is_none() {
        return Err(Error::new(ErrorCode::Usage, "say how much to scale the glyph")
            .with_hint(
                "Pass --scale-x, --scale-y, or both: `--scale-x 0.9` makes the glyph a tenth narrower.",
            ));
    }
    let before = session.font().glyph(&name)?.clone();
    let op = Op::TransformGlyph {
        glyph: name,
        scale_x: scale_x.unwrap_or(1.0),
        scale_y: scale_y.unwrap_or(1.0),
        about: match about {
            crate::TransformAbout::Left => loveletter_font::glyph_transform::TransformOrigin::Left,
            crate::TransformAbout::Centre => {
                loveletter_font::glyph_transform::TransformOrigin::Centre
            }
        },
    };
    let mut reply = execute(session, op, dry_run)?;
    let after: Option<Glyph> = reply
        .get("glyph")
        .and_then(|g| serde_json::from_value(g.clone()).ok());
    if let Some(after) = after
        && let Some(moved) =
            loveletter_font::glyph_transform::Transformed::between(&before, &after)?
        && let Value::Object(m) = &mut reply
    {
        m.insert("transformed".into(), to_value(&moved)?);
    }
    Ok(reply)
}

fn glyph_context(
    font: &loveletter_font::Font,
    name: &str,
    with: Option<String>,
    out: Option<PathBuf>,
    height: u32,
    show: &[String],
    transparent: bool,
) -> Result<Value> {
    let glyph = font.glyph(name)?;
    let context = with.unwrap_or_else(|| loveletter_font::neighbours::context_for(font, glyph));
    let neighbours = loveletter_font::neighbours::neighbours(font, glyph, &context)?;
    let mut reply = to_value(&neighbours)?;
    if let Some(out) = out {
        let opts = scene_options(show)?;
        let scene = loveletter_render::context_scene(font, glyph, &neighbours, &opts)?;
        let png = write_png(&scene, &out, height, transparent)?;
        if let Value::Object(m) = &mut reply {
            m.insert("image".into(), png);
        }
    }
    Ok(reply)
}

pub(crate) fn kern_command(
    session: &mut Session<UfoStore>,
    cmd: KernCommand,
    dry_run: bool,
) -> Result<Value> {
    // Kerning reads every glyph's sides, and every pair of them. What an
    // earlier run kept does not need to be read again.
    let reads = !matches!(
        cmd,
        KernCommand::Get { .. }
            | KernCommand::List { .. }
            | KernCommand::Set { vertical: true, .. }
            | KernCommand::Delete {
                colliding: false,
                ..
            }
    );
    if reads {
        session.warm_kerning();
    }
    let reply = kern_command_with(session, cmd, dry_run);
    // Keep what this run read for the next run, even when it changed
    // nothing (`kern check`, a `kern auto` with nothing left to do). In a
    // batch of commands, the batch's save keeps it, once.
    if reads && !crate::batch_commands::running() {
        session.keep_kerning();
    }
    reply
}

fn kern_command_with(
    session: &mut Session<UfoStore>,
    cmd: KernCommand,
    dry_run: bool,
) -> Result<Value> {
    let font = session.font();
    match cmd {
        // A column is kerned by its own run. The flags for the line do not
        // apply to it.
        KernCommand::Auto {
            vertical: true,
            tightness,
            pairs,
            words,
            words_file,
            like,
            off,
            ..
        } => {
            if tightness.is_some()
                || pairs.is_some()
                || words
                || words_file.is_some()
                || like.is_some()
                || off
            {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "--vertical kerns every pair a column sets, by the measure alone",
                )
                .with_hint(
                    "Run `kern auto --vertical` on its own; the other flags are the line's.",
                ));
            }
            crate::vertical::kern_vertical(session, dry_run)
        }
        KernCommand::Auto {
            tightness,
            pairs,
            words,
            words_file,
            like,
            off: true,
            ..
        } => {
            if tightness.is_some()
                || pairs.is_some()
                || words
                || words_file.is_some()
                || like.is_some()
            {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "--off only stops kerning following the shapes; it kerns nothing",
                )
                .with_hint("Run `kern auto --off` on its own, or drop --off to kern."));
            }
            if font.auto_kerning.is_none() {
                return Ok(json!({ "follows": false, "state": "stopped", "reply": "unchanged" }));
            }
            let reply = execute(session, Op::SetAutoKerning { run: None }, dry_run)?;
            Ok(json!({ "follows": false, "state": "stopped", "reply": reply }))
        }
        // Kerning the pairs of a text is a one-off. They are kerned by measure
        // now, and the reply does not say whether kerning follows the shapes.
        KernCommand::Auto {
            tightness,
            pairs: Some(pairs),
            words,
            words_file,
            like,
            face,
            ..
        } => {
            if words || words_file.is_some() {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "--words trims the whole table, so --pairs cannot narrow it",
                )
                .with_hint("Drop --pairs, or drop --words to kern only the pairs in a text."));
            }
            let (model, voice, source, mut ops) = kern_model_for(font, like.as_deref(), face)?;
            let auto = loveletter_font::auto_kern_with(&model, font, tightness, Some(&pairs))?;
            let state = loveletter_font::KerningState::of(font);
            let (follows, state) = (state.follows(), kerning_state_name(state));
            let kept = kern_pairs_json(&auto.kept);
            let voice = voice_json(&voice, source);
            // The typed pairs that the policy never kerns, each with its rule.
            let left_alone: Vec<Value> = auto
                .left_alone
                .iter()
                .map(|(left, right, policy)| {
                    json!({
                        "left": left,
                        "right": right,
                        "policy": policy,
                        "because": loveletter_font::left_alone_because(font, left, right, *policy),
                    })
                })
                .collect();
            if auto.ops.is_empty() && ops.is_empty() {
                return Ok(json!({
                    "kerned": [], "kept": kept, "left_alone": left_alone,
                    "pairs": 0, "groups": 0, "removed": 0,
                    "voice": voice, "follows": follows, "state": state,
                }));
            }
            let pairs_count = auto.pairs;
            let kerned = kern_pairs_json(&auto.kerned);
            ops.extend(auto.ops);
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(kern_label(pairs_count, false, like.as_deref())),
                    ops,
                },
                dry_run,
            )?;
            Ok(json!({
                "kerned": kerned,
                "kept": kept,
                "left_alone": left_alone,
                "pairs": pairs_count,
                "groups": auto.groups,
                "removed": auto.removed,
                "voice": voice,
                "follows": follows,
                "state": state,
                "reply": reply,
            }))
        }
        // The whole font is kerned by measure. From now on, its kerning
        // follows its shapes in the way that this run was asked for.
        KernCommand::Auto {
            tightness,
            words,
            words_file,
            like,
            face,
            ..
        } => {
            let extra = words_of(words_file.as_deref())?;
            let run = loveletter_font::AutoKerning::new(tightness, words, &extra);
            let (model, voice, source, mut ops) = kern_model_for(font, like.as_deref(), face)?;
            let ran = loveletter_font::auto_kern_run(&model, font, &run)?;
            let auto = ran.kerning;
            let mut summary = json!({
                "kerned": kern_pairs_json(&auto.kerned),
                "kept": kern_pairs_json(&auto.kept),
                "pairs": auto.pairs,
                "groups": auto.groups,
                "removed": auto.removed,
                "voice": voice_json(&voice, source),
                "follows": true,
                "state": "follows",
            });
            if auto.full_width.glyphs > 0 {
                summary["left_out"] = json!({
                    "glyphs": auto.full_width.glyphs,
                    "pairs": auto.full_width.pairs,
                    "policy": loveletter_font::KernPolicy::Ideographs,
                    "because": "Han text is set solid on the em: an ideograph or a mark of its text is never kerned (squeezing punctuation is the `halt` feature's job, not the kern table's)",
                });
            }
            if run.words {
                summary["dropped"] = json!(ran.dropped);
                summary["words"] = json!(ran.words);
                summary["lists"] = json!(ran.lists);
            }
            let pairs_count = auto.pairs;
            ops.extend(auto.ops);
            if ops.is_empty() {
                summary["reply"] = json!("unchanged");
                summary["other_styles"] = json!(other_styles_kerning(session)?);
                return Ok(summary);
            }
            let reply = execute(
                session,
                Op::Batch {
                    label: Some(kern_label(pairs_count, run.words, like.as_deref())),
                    ops,
                },
                dry_run,
            )?;
            summary["reply"] = reply;
            summary["other_styles"] = json!(other_styles_kerning(session)?);
            Ok(summary)
        }
        // A column's pairs form their own table. The line's hand pairs, marks
        // and voice do not apply to them.
        KernCommand::Set {
            left,
            right,
            value,
            vertical: true,
        } => crate::vertical::kern_set(session, &left, &right, value, dry_run),
        KernCommand::Delete {
            left: Some(left),
            right: Some(right),
            vertical: true,
            ..
        } => crate::vertical::kern_delete(session, &left, &right, dry_run),
        KernCommand::Get {
            left,
            right,
            vertical: true,
        } => crate::vertical::kern_get(session.font(), &left, &right),
        KernCommand::List {
            vertical: true,
            search,
            by_hand,
        } => Ok(narrowed(
            crate::vertical::kern_list(session.font()),
            session.font(),
            true,
            search.as_deref(),
            by_hand,
        )),
        KernCommand::Set {
            left, right, value, ..
        } => {
            let actor = FAMILY.with(|f| f.borrow().actor.clone());
            let no_rekern = FAMILY.with(|f| f.borrow().no_rekern);
            let created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let (ops, suggestions) =
                loveletter_font::hand_pair_ops(font, &left, &right, value, &actor, created)?;
            let op = match ops.as_slice() {
                [single] => single.clone(),
                _ => Op::Batch {
                    label: Some(format!("kern {left} {right} = {value}")),
                    ops,
                },
            };
            // A hand pair teaches the voice, and the voice then kerns the pairs
            // of its kind again. Name those pairs, so that the person sees what
            // moves before it happens. The person can then keep only the pair
            // that was asked for (`--no-rekern`).
            let mut reply = if dry_run {
                let (r, moved) = session.preview_rekern(&op)?;
                let mut v = to_value(&r)?;
                if !moved.is_empty()
                    && let Value::Object(m) = &mut v
                {
                    m.insert("rekerned_pairs".into(), to_value(&moved)?);
                }
                v["dry_run"] = Value::Bool(true);
                v
            } else if no_rekern {
                // Only the hand pair is kept. The reply still names the pairs
                // that the voice would have moved, so nothing happens unseen.
                let (_, would) = session.preview_rekern(&op)?;
                let mut v = execute(session, op, false)?;
                if !would.is_empty()
                    && let Value::Object(m) = &mut v
                {
                    m.insert("would_rekern".into(), to_value(&would)?);
                }
                v
            } else {
                let mut v = execute(session, op, false)?;
                let moved = session.last_rekern_pairs().to_vec();
                if !moved.is_empty()
                    && let Value::Object(m) = &mut v
                {
                    m.insert("rekerned_pairs".into(), to_value(&moved)?);
                }
                v
            };
            if !suggestions.is_empty()
                && let Value::Object(m) = &mut reply
            {
                m.insert("suggestions".into(), to_value(&suggestions)?);
            }
            Ok(reply)
        }
        KernCommand::Voice { command } => {
            // The automatic kerns that were taken back when a `kern auto` was
            // undone right before this. They count as one vote, which the fit
            // reads beside the hand pairs.
            let votes = session.kern_votes()?;
            match command {
                VoiceCommand::Show => {
                    let (voice, source) = loveletter_font::effective_voice(font)?;
                    let mut v = voice_json(&voice, source);
                    let kerning = loveletter_font::KerningState::of(font);
                    v["follows"] = json!(kerning.follows());
                    v["state"] = json!(kerning_state_name(kerning));
                    if let Some(waits) = kerning_waits_json(font) {
                        v["kerning_waits"] = waits;
                    }
                    if !votes.is_empty() {
                        v["note"] = json!(
                            "the change waiting to be redone took back these automatic kerns: `kern voice fit` reads them as one vote beside the hand pairs; `redo` takes the vote back."
                        );
                    }
                    v["votes"] = json!(votes);
                    Ok(v)
                }
                VoiceCommand::Set {
                    capitals,
                    capital_lower,
                    lowercase,
                    lower_capital,
                    punctuation,
                } => {
                    if [
                        capitals,
                        capital_lower,
                        lowercase,
                        lower_capital,
                        punctuation,
                    ]
                    .iter()
                    .all(Option::is_none)
                    {
                        return Err(Error::new(ErrorCode::Usage, "say which number of the voice to set")
                        .with_hint("Pass --capitals, --capital-lower, --lowercase, --lower-capital or --punctuation; 1 is the measure's own."));
                    }
                    // A number left out keeps the value that `kern voice show`
                    // prints. On a font whose voice is fitted from its hand
                    // pairs, that is the fitted value, not the measure's own.
                    // Otherwise naming one number would move the other four.
                    let (mut voice, _) = loveletter_font::effective_voice(font)?;
                    for (slot, value) in [
                        (&mut voice.capitals, capitals),
                        (&mut voice.capital_lower, capital_lower),
                        (&mut voice.lowercase, lowercase),
                        (&mut voice.lower_capital, lower_capital),
                        (&mut voice.punctuation, punctuation),
                    ] {
                        if let Some(v) = value {
                            *slot = v;
                        }
                    }
                    voice.validate()?;
                    let reply = execute(session, Op::SetVoice { voice: Some(voice) }, dry_run)?;
                    Ok(json!({
                        "voice": voice_json(&voice, loveletter_font::VoiceSource::Set),
                        "reply": reply,
                    }))
                }
                VoiceCommand::Reset => {
                    let reply = execute(session, Op::SetVoice { voice: None }, dry_run)?;
                    Ok(
                        json!({ "voice": voice_json(&loveletter_font::Voice::default(), loveletter_font::VoiceSource::Plain), "reply": reply }),
                    )
                }
                VoiceCommand::Fit { like, face } => {
                    let mut read_votes = 0;
                    let (fit, fitted_from) = match like {
                        Some(path) => {
                            let bytes = std::fs::read(&path).map_err(|e| {
                            Error::new(ErrorCode::Io, format!("cannot read {}: {e}", path.display()))
                                .with_hint("Name a built font file to fit the voice from: .ttf, .otf or .ttc.")
                        })?;
                            let fit = loveletter_compile::voice_like(&bytes, face, font)?;
                            (fit, path.display().to_string())
                        }
                        None => {
                            // The hand pairs, and the automatic kerns that were
                            // taken back when a `kern auto` was undone right
                            // before this.
                            let hand = loveletter_font::hand_pair_values(font);
                            if hand.is_empty() && votes.is_empty() {
                                return Err(Error::new(
                                ErrorCode::Validation,
                                "no pairs set by hand to fit a voice from",
                            )
                            .with_hint("Set some with `kern set`, or pass --like <ttf> to fit from a reference font."));
                            }
                            let fit = loveletter_font::fit_voice_with_votes(font, &votes)?;
                            read_votes = votes.len();
                            (fit, "hand pairs".to_owned())
                        }
                    };
                    let (voice, pairs) = (fit.voice, fit.pairs);
                    let reply = execute(session, Op::SetVoice { voice: Some(voice) }, dry_run)?;
                    Ok(json!({
                        "voice": voice_json(&voice, loveletter_font::VoiceSource::Set),
                        "fitted_from": fitted_from,
                        "pairs": pairs,
                        "letter_pairs": fit.letter_pairs,
                        "text": fit.text,
                        "votes": read_votes,
                        "residual": fit.residual,
                        "few": pairs < loveletter_font::VOICE_FIT_MIN,
                        "reply": reply,
                    }))
                }
            }
        }
        KernCommand::Reference { command } => {
            let command = command.unwrap_or(ReferenceCommand::Show {
                set: false,
                fonts: None,
            });
            match command {
                ReferenceCommand::Show { set, fonts } => {
                    let dirs = fonts.unwrap_or_default();
                    let root = session.store().root();
                    let reference = if dirs.is_empty() {
                        // The command runs to the end: nothing stops it but
                        // the process.
                        loveletter_compile::kern_reference::installed_references(
                            font,
                            root,
                            &std::sync::atomic::AtomicBool::new(false),
                        )?
                    } else {
                        let cache_dir = root.join(loveletter_font::session::HISTORY_DIR);
                        std::fs::create_dir_all(&cache_dir).map_err(|e| {
                            Error::new(
                                ErrorCode::Io,
                                format!("cannot make {}: {e}", cache_dir.display()),
                            )
                        })?;
                        loveletter_compile::kern_reference::kern_references(
                            font,
                            &dirs,
                            &font.reference_marks,
                            &cache_dir,
                            &std::sync::atomic::AtomicBool::new(false),
                        )?
                    };
                    let mut reply = serde_json::to_value(&reference).map_err(|e| {
                        Error::new(
                            ErrorCode::Internal,
                            format!("cannot write the reference reply: {e}"),
                        )
                    })?;
                    reply["marks"] = Value::Array(reference_marks_json(font));
                    if set {
                        let Some(voice) = reference.voice else {
                            return Err(Error::new(
                                ErrorCode::Validation,
                                "no reference votes, so there is no voice to keep",
                            )
                            .with_hint(
                                "Run `kern reference` to see why each reference was left out; a `kern reference mark <font> good` lets one vote.",
                            ));
                        };
                        let changed =
                            execute(session, Op::SetVoice { voice: Some(voice) }, dry_run)?;
                        reply["voice"] = voice_json(&voice, loveletter_font::VoiceSource::Set);
                        reply["set"] = json!(true);
                        reply["reply"] = changed;
                    }
                    Ok(reply)
                }
                ReferenceCommand::Mark {
                    file,
                    verdict,
                    note,
                } => {
                    let actor = FAMILY.with(|f| f.borrow().actor.clone());
                    let verdict = match verdict {
                        ReferenceMarkVerdict::Good => {
                            Some(loveletter_font::kern_reference::ReferenceVerdict::Good)
                        }
                        ReferenceMarkVerdict::Bad => {
                            Some(loveletter_font::kern_reference::ReferenceVerdict::Bad)
                        }
                        ReferenceMarkVerdict::Clear => None,
                    };
                    let content =
                        loveletter_compile::kern_reference::content_of(std::path::Path::new(&file));
                    let op = loveletter_font::kern_reference::mark_op(
                        font,
                        &file,
                        verdict,
                        note.as_deref().unwrap_or(""),
                        &actor,
                        content.as_deref(),
                    )?;
                    let reply = execute(session, op, dry_run)?;
                    Ok(json!({
                        "marks": reference_marks_json(session.font()),
                        "reply": reply,
                    }))
                }
                ReferenceCommand::Marks { clear } => {
                    let actor = FAMILY.with(|f| f.borrow().actor.clone());
                    if clear {
                        let Some(op) = loveletter_font::kern_reference::clear_op(font, &actor)
                        else {
                            return Ok(json!({
                                "marks": reference_marks_json(font),
                                "cleared": 0,
                                "note": "no reference marks to clear",
                            }));
                        };
                        let reply = execute(session, op, dry_run)?;
                        return Ok(json!({
                            "marks": reference_marks_json(session.font()),
                            "cleared": true,
                            "reply": reply,
                        }));
                    }
                    Ok(json!({ "marks": reference_marks_json(font) }))
                }
            }
        }
        KernCommand::Delete {
            colliding: true, ..
        } => {
            // Every hand pair whose ink runs together in this style is handed
            // back to the measure in one change.
            let collisions = loveletter_font::hand_collisions(font)?;
            let Some(op) = loveletter_font::hand_back_ops(font, &collisions) else {
                return Ok(json!({
                    "colliding": [],
                    "handed_back": 0,
                    "note": "no pair set by hand is kerned tighter than this style's ink allows: nothing to hand back.",
                }));
            };
            let follows = loveletter_font::KerningState::of(font).follows();
            let handed_back = collisions.len();
            let reply = execute(session, op, dry_run)?;
            let mut v = json!({
                "colliding": collisions,
                "handed_back": handed_back,
                "reply": reply,
            });
            if !follows {
                v["next"] = json!(
                    "this font's kerning does not follow its shapes, so the pairs handed back stay unkerned: run `loveletter kern auto` to kern them by the measure."
                );
            }
            Ok(v)
        }
        KernCommand::Delete { left, right, .. } => {
            let (Some(left), Some(right)) = (left, right) else {
                return Err(Error::new(ErrorCode::Usage, "no pair given to clear").with_hint(
                    "Name the pair (`kern delete <left> <right>`), or hand back every colliding hand pair with `kern delete --colliding`.",
                ));
            };
            // Clearing a pair that the measure kerned is a vote against it. The
            // pair stays at 0 by hand, which `kern auto` keeps and the voice fit
            // reads. Clearing a hand pair takes the hand value back.
            let (op, vote) = loveletter_font::clear_pair_op(font, &left, &right);
            let reply = execute(session, op, dry_run)?;
            let mut v = json!({ "left": left, "right": right, "vote": vote, "reply": reply });
            if vote {
                v["value"] = json!(0.0);
                v["by_hand"] = json!(true);
                v["note"] = json!(
                    "the measure kerned this pair; it now stays at 0 by hand: `kern auto` keeps it and `kern voice fit` reads it as a vote. Run `kern delete` again to take the vote back."
                );
            }
            Ok(v)
        }
        KernCommand::Get { left, right, .. } => {
            let font = session.font();
            let v = font
                .kerning
                .get(left.as_str())
                .and_then(|r| r.get(right.as_str()))
                .copied();
            let by_hand = font.kerned_by_hand(&left, &right);
            // `value` is the pair's own entry. `effective` is what text set in
            // the font shows, which includes the kerning of the pair's classes.
            let effective = loveletter_font::kern_value(font, &left, &right);
            let mut reply = json!({ "left": left, "right": right, "value": v, "effective": effective, "by_hand": by_hand });
            // For a hand pair, the reply names who kerned it and whether it
            // teaches the voice.
            if by_hand {
                let mark = loveletter_font::kern_marks::mark_of(font, &left, &right);
                reply["kerned_by"] = json!(mark.map_or("unknown", |m| m.actor.as_str()));
                reply["teaches"] = json!(loveletter_font::kern_marks::teaches(font, &left, &right));
            }
            Ok(reply)
        }
        KernCommand::Marks { teach } => {
            if teach {
                let actor = session.actor().to_owned();
                let Some(op) = loveletter_font::kern_marks::teach_all_op(font, &actor)? else {
                    let mut v = to_value(&loveletter_font::kern_marks::kern_marks(font))?;
                    v["taught"] = json!(0);
                    v["note"] = json!("no pair an agent kerned is kept apart: nothing to teach");
                    return Ok(v);
                };
                let taught = match &op {
                    Op::Batch { ops, .. } => ops.len(),
                    _ => 1,
                };
                let reply = execute(session, op, dry_run)?;
                let mut v = to_value(&loveletter_font::kern_marks::kern_marks(session.font()))?;
                v["taught"] = json!(taught);
                v["reply"] = reply;
                return Ok(v);
            }
            to_value(&loveletter_font::kern_marks::kern_marks(font))
        }
        KernCommand::Mark {
            left,
            right,
            verdict,
        } => {
            let actor = session.actor().to_owned();
            let verdict = match verdict {
                crate::KernMarkVerdict::Good => loveletter_font::kern_marks::KernVerdict::Good,
                crate::KernMarkVerdict::Clear => loveletter_font::kern_marks::KernVerdict::Clear,
            };
            let row = |font: &loveletter_font::Font| {
                loveletter_font::kern_marks::kern_marks(font)
                    .marks
                    .into_iter()
                    .find(|m| m.left == left && m.right == right)
            };
            let Some(op) =
                loveletter_font::kern_marks::mark_op(font, &left, &right, verdict, &actor)?
            else {
                return Ok(json!({
                    "mark": row(font),
                    "changed": false,
                    "note": "the pair already teaches the voice as yours: nothing to mark",
                }));
            };
            let reply = execute(session, op, dry_run)?;
            Ok(json!({ "mark": row(session.font()), "changed": true, "reply": reply }))
        }
        KernCommand::Explain { left, right } => {
            let explanation = loveletter_font::explain_pair(session.font(), &left, &right)?;
            to_value(&explanation)
        }
        KernCommand::Try {
            left,
            right,
            values,
            size,
            out,
        } => crate::kern_trial::kern_try(session, &left, &right, &values, size, out.as_deref()),
        KernCommand::Compare {
            pairs,
            with,
            system,
            max,
        } => crate::kern_trial::kern_compare(session, &pairs, with, system, max),
        KernCommand::Check { top } => {
            let font = session.font();
            let check = loveletter_font::kern_check(font, top)?;
            let (voice, source) = loveletter_font::effective_voice(font)?;
            let mut v = to_value(&check)?;
            v["voice"] = voice_json(&voice, source);
            v["next"] = json!(
                "look at the first pair in its words (`loveletter render text <word>`), then answer it with its `answer.set_alike` and the kern you want: the value shown as `kern` confirms it. The pair is then by hand, every pair on the same sides follows, the voice learns, and `loveletter kern check` gives the next."
            );
            // Hand pairs whose ink runs together in this style (a copied style
            // keeps its hand pairs). The reply lists them apart from the pairs
            // to look at, with the one change that hands them all back.
            let collisions = loveletter_font::hand_collisions(font)?;
            if !collisions.is_empty() {
                v["collisions_fix"] = json!("kern delete --colliding");
            }
            v["collisions"] = to_value(&collisions)?;
            // Whether the rest of the font changes with an answer.
            let follows = loveletter_font::KerningState::of(font).follows();
            v["follows"] = json!(follows);
            if check.pairs.is_empty() && check.waiting == 0 && top > 0 {
                v["note"] = if check.checked > 0 {
                    json!("nothing left to look at: every pair the measure kerns has an answer.")
                } else {
                    json!(
                        "nothing to look at: no two of this font's drawn glyphs make a pair the measure kerns."
                    )
                };
            } else if !check.kerned {
                v["note"] = json!(
                    "the font has no automatic kerning yet, so an answer reaches its own pair only. Run `loveletter kern auto` first: an answer then reaches every pair whose sides read alike, and the rest of the font is kerned in the voice the answers teach."
                );
            } else if !follows {
                v["note"] = json!(
                    "this font's kerning does not follow its shapes, so an answer moves the pairs on its sides and nothing else. Run `loveletter kern auto` to kern the rest in the voice the answers teach, and to have every later answer do so by itself."
                );
            }
            Ok(v)
        }
        KernCommand::List {
            search, by_hand, ..
        } => {
            let font = session.font();
            let v = kerning_json(font);
            Ok(narrowed(v, font, false, search.as_deref(), by_hand))
        }
    }
}

/// `reply` with `drawn_twice` when `name`'s own strokes draw one of its
/// parts again, and a warning that says how to keep one drawing. Two fixes
/// that each add one leave a glyph heavier, as a blob (item 125).
fn with_drawn_twice(font: &loveletter_font::Font, name: &str, mut reply: Value) -> Value {
    let Some(glyph) = font.glyphs.get(name) else {
        return reply;
    };
    let Ok(twice) = loveletter_font::drawn_twice::parts_drawn_twice(font, glyph) else {
        return reply;
    };
    if twice.is_empty() {
        return reply;
    }
    let parts: Vec<&str> = twice.iter().map(|t| t.part.as_str()).collect();
    if let Value::Object(m) = &mut reply {
        m.insert(
            "drawn_twice".into(),
            json!(
                twice
                    .iter()
                    .map(|t| json!({ "part": t.part, "covered": (t.covered * 100.0).round() / 100.0 }))
                    .collect::<Vec<_>>()
            ),
        );
        m.insert(
            "warning".into(),
            json!(format!(
                "`{name}`'s own strokes draw {} again, so the glyph comes out heavier. Keep one drawing: `glyph set-components {name} --components none` drops the parts, and `glyph set-skeleton {name} --strokes '[]'` drops the strokes.",
                list_words(&parts.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>())
            )),
        );
    }
    reply
}

/// Refuse `components` for `name` when it gives an accent a place by hand
/// that seating would take back. An accent sits on its base by rule, so a
/// redrawn base carries it; a place written into its transform was answered
/// "ok" and dropped (item 326: 128 such calls in Sea of Love, none kept). An
/// accent sent with no place (the identity) is seated as before.
fn refuse_a_placement_that_seating_overrides(
    font: &loveletter_font::Font,
    name: &str,
    components: &[Component],
) -> Result<()> {
    let Ok(glyph) = font.glyph(name) else {
        return Ok(());
    };
    let mut candidate = glyph.clone();
    candidate.components = components.to_vec();
    let Ok(seated) = loveletter_font::mark_seating::seated_components(font, &candidate) else {
        return Ok(());
    };
    const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for (sent, landed) in components.iter().zip(&seated) {
        let given = sent.transform != IDENTITY;
        let moved = sent
            .transform
            .iter()
            .zip(landed.transform)
            .any(|(a, b)| (a - b).abs() > 0.5);
        if given && moved && loveletter_font::mark_seating::is_seated(font, &candidate, sent) {
            let base = components
                .iter()
                .find(|c| !loveletter_font::mark_seating::is_seated(font, &candidate, c))
                .map_or("the base", |c| c.base.as_str());
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` sits on its base by rule in `{name}`, at {},{}, not where it was given ({},{})",
                    sent.base,
                    landed.transform[4],
                    landed.transform[5],
                    sent.transform[4],
                    sent.transform[5]
                ),
            )
            .with_hint(format!(
                "To move it on every letter built on `{base}`, move the anchor that it sits on with `glyph set-anchors {base}`. To place it here alone, run `glyph detach {name}` first, which makes the letter its own drawing."
            )));
        }
    }
    Ok(())
}

/// The kerning of the family's other styles, for the reply of `kern auto`:
/// each style, whether its kerning follows its shapes, and the command that
/// kerns it when it does not. A run kerns one style, and a person who
/// changed letters in a family and ran it once believed the family was
/// kerned (item 328, 2026-11-14). Empty for a font of one style.
fn other_styles_kerning(session: &Session<UfoStore>) -> Result<Vec<Value>> {
    Ok(session
        .store()
        .other_styles_kerning()?
        .into_iter()
        .map(|row| {
            let mut v = json!({ "style": row.style, "state": row.state.word() });
            if row.state != loveletter_format::KerningOfStyle::Follows {
                v["next"] = json!(format!("loveletter kern auto --in-style {}", row.style));
            }
            v
        })
        .collect())
}

/// `run`, a change to the spacing of `letter`, with the relatives that it
/// left behind added to its reply (`relatives_left_behind`): each glyph
/// related to the letter (see `relatives`) whose tied side did not move as
/// far as the letter's, with the command that moves it the rest of the way.
/// The amounts are compared, not the sides: a relative may be spaced apart
/// from its letter on purpose, and i's dot, drawn wider than its stem,
/// gives i other sides than dotlessi. After i, l and j were loosened,
/// dotlessi kept its old sides and nothing said so (2026-11-14).
fn with_relatives_left_behind(
    session: &mut Session<UfoStore>,
    letter: &str,
    run: impl FnOnce(&mut Session<UfoStore>) -> Result<Value>,
) -> Result<Value> {
    let watch = loveletter_font::relatives::Watch::before(session.font(), letter);
    let mut reply = run(session)?;
    let behind: Vec<Value> = watch
        .left_behind(session.font())
        .into_iter()
        .map(|b| {
            json!({
                "glyph": b.glyph,
                "relation": b.relation.words(),
                "side": b.side,
                "letter_moved": b.letter_moved,
                "glyph_moved": b.glyph_moved,
                "next": b.next(),
            })
        })
        .collect();
    if let Value::Object(map) = &mut reply {
        map.insert("relatives_left_behind".into(), Value::Array(behind));
    }
    Ok(reply)
}

/// The pairs of `kern list`, in the reply `reply`: every pair, or the ones
/// that `search` and `by_hand_only` find, by the rule that the apps' Kerning
/// Pairs sheet uses. `total` counts every pair and `by_hand` the hand pairs,
/// whatever the search.
fn narrowed(
    mut reply: Value,
    font: &loveletter_font::Font,
    vertical: bool,
    search: Option<&str>,
    by_hand_only: bool,
) -> Value {
    use loveletter_font::kern_listing;
    let pairs = kern_listing::pairs(font, vertical);
    let by_character = kern_listing::glyphs_by_character(font);
    let found = kern_listing::matching(&pairs, &by_character, search.unwrap_or(""), by_hand_only);
    let (first, second) = if vertical {
        ("upper", "lower")
    } else {
        ("left", "right")
    };
    let listed: Vec<Value> = found
        .iter()
        .map(|p| {
            let mut pair = json!({
                first: p.first,
                second: p.second,
                "value": p.value,
                "by_hand": p.by_hand,
            });
            // A line pair set by hand says who set it and whether the voice
            // learns from it, as `kern marks` does.
            if let Some(actor) = &p.actor {
                pair["actor"] = json!(actor);
                pair["teaches"] = json!(p.teaches);
            }
            if let Some(person) = &p.taught_by {
                pair["taught_by"] = json!(person);
            }
            pair
        })
        .collect();
    reply["total"] = json!(pairs.len());
    reply["by_hand"] = json!(pairs.iter().filter(|p| p.by_hand).count());
    reply["pairs"] = json!(listed);
    reply
}

pub(crate) fn note_command(
    session: &mut Session<UfoStore>,
    cmd: NoteCommand,
    actor: &str,
    dry_run: bool,
) -> Result<Value> {
    use loveletter_font::model::NoteTarget;
    use loveletter_font::notes;
    let font = session.font();
    let (op, note_id) = match cmd {
        NoteCommand::List { open, glyph } => {
            let list: Vec<_> = font
                .notes
                .iter()
                .filter(|n| !open || n.status == loveletter_font::model::NoteStatus::Open)
                .filter(|n| glyph.as_deref().is_none_or(|g| n.target.concerns(g)))
                .collect();
            let list = list
                .into_iter()
                .map(note_json)
                .collect::<Result<Vec<_>>>()?;
            return Ok(json!({ "notes": list }));
        }
        NoteCommand::Show { id } => {
            return Ok(json!({ "note": note_json(notes::note(font, id)?)? }));
        }
        NoteCommand::Add {
            glyph,
            region,
            handle,
            text_run,
            text,
        } => {
            let target = match (glyph, text_run) {
                (Some(glyph), None) => match (region, handle) {
                    (Some(region), _) => {
                        let [x, y, width, height] = parse_region(&region)?;
                        NoteTarget::Region {
                            glyph: glyph.into(),
                            x,
                            y,
                            width,
                            height,
                        }
                    }
                    (None, Some(handle)) => NoteTarget::Handle {
                        glyph: glyph.into(),
                        handle,
                    },
                    (None, None) => NoteTarget::Glyph {
                        glyph: glyph.into(),
                    },
                },
                (None, Some(text)) => notes::text_run(font, &text),
                _ => {
                    return Err(Error::new(ErrorCode::Usage, "say what the note is about")
                        .with_hint("Pass --glyph <name> (with --region or --handle for a part of it) or --text-run <text>."));
                }
            };
            let created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let (op, note) = notes::add(font, target, &text, actor, created)?;
            (op, note.id)
        }
        NoteCommand::Resolve { id, by, text } => {
            // Only the head of the change is read, because the history of a
            // long-lived font can grow to a gigabyte.
            let (entry, cursor) = session.history_head(by)?;
            let Some(entry) = entry else {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("there is no change #{by} in the history"),
                )
                .with_hint("Run `loveletter history` and pass the id of the change that answered the note."));
            };
            if entry.id > cursor {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "change #{by} “{}” was undone, so it answers nothing now",
                        entry.summary
                    ),
                )
                .with_hint(format!(
                    "Run `loveletter redo --id {by}` first, or name the change that is in the font."
                )));
            }
            (notes::resolve(font, id, by, text.as_deref())?, id)
        }
        NoteCommand::Reopen { id } => (notes::reopen(font, id)?, id),
        NoteCommand::Delete { id } => (notes::delete(font, id)?, id),
    };
    let mut reply = execute(session, op, dry_run)?;
    if let Value::Object(m) = &mut reply {
        let note = session.font().notes.iter().find(|n| n.id == note_id);
        m.insert(
            "note".into(),
            note.map(note_json).transpose()?.unwrap_or(Value::Null),
        );
    }
    Ok(reply)
}

/// A note as a reply shows it: the note as the font keeps it, and `when`,
/// the time that `created` counts, as a date and time.
fn note_json(note: &loveletter_font::model::Note) -> Result<Value> {
    Ok(crate::when::with_when(to_value(note)?, "created"))
}

/// `x,y,width,height` in font units.
fn parse_region(text: &str) -> Result<[f64; 4]> {
    let values: Vec<f64> = text
        .split(',')
        .map(|v| v.trim().parse::<f64>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| region_error(text))?;
    <[f64; 4]>::try_from(values).map_err(|_| region_error(text))
}

fn region_error(text: &str) -> Error {
    Error::new(ErrorCode::Usage, format!("`{text}` is not a region"))
        .with_hint("Pass --region x,y,width,height in font units, e.g. --region 100,0,200,300.")
}

pub(crate) fn group_command(
    session: &mut Session<UfoStore>,
    cmd: GroupCommand,
    dry_run: bool,
) -> Result<Value> {
    match cmd {
        GroupCommand::Set { name, members } => {
            let members = plain(members);
            execute(session, Op::SetGroup { name, members }, dry_run)
        }
        GroupCommand::List => Ok(json!({ "groups": session.font().groups })),
    }
}

/// Poll the font every half second. Each change prints one JSON line. With
/// `once`, the first change is the reply instead.
fn watch(session: &mut Session<UfoStore>, once: bool, timeout: u64) -> Result<Value> {
    use std::io::Write;
    let started = std::time::Instant::now();
    let deadline = (timeout > 0).then(|| std::time::Duration::from_secs(timeout));
    let mut changes = 0u64;
    // The font has been read, and every change from here on is reported.
    // The message goes to stderr. Whoever starts a watcher then knows when
    // to make the change that it waits for, and stdout holds only the replies.
    eprintln!(
        "watching: from history position {} (changes from here on are reported)",
        session.cursor()
    );
    loop {
        if let Some(change) = session.reload_if_changed()? {
            if once {
                return Ok(json!({ "changed": change }));
            }
            changes += 1;
            let line = serde_json::to_string(&json!({ "changed": change }))
                .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
            let mut out = std::io::stdout().lock();
            writeln!(out, "{line}")?;
            out.flush()?;
        }
        if deadline.is_some_and(|d| started.elapsed() >= d) {
            if once {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("nothing changed within {timeout} s"),
                )
                .with_hint("Edit the font from another process, or raise --timeout."));
            }
            return Ok(json!({ "changes": changes, "seconds": timeout }));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// The `layout` reply: positions in font units plus each glyph's box.
fn layout_reply(
    font: &loveletter_font::Font,
    text: &str,
    features: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
) -> Result<Value> {
    let layout = loveletter_font::layout_text_in(font, text, features, language);
    let glyphs: Vec<Value> = layout
        .glyphs
        .iter()
        .map(|p| {
            let bbox = p
                .glyph
                .as_deref()
                .and_then(|n| font.glyphs.get(n))
                .and_then(|g| {
                    let mut all = kurbo::BezPath::new();
                    for c in &g.outline {
                        if let Ok(path) = c.path.to_bezpath() {
                            all.extend(path);
                        }
                    }
                    (!all.elements().is_empty()).then(|| {
                        let b = kurbo::Shape::bounding_box(&all);
                        let tidy = |v: f64| (v * 10.0).round() / 10.0;
                        json!([
                            tidy(b.x0 + p.x),
                            tidy(b.y0 + p.y),
                            tidy(b.x1 + p.x),
                            tidy(b.y1 + p.y)
                        ])
                    })
                });
            json!({
                "char": p.ch, "glyph": p.glyph, "x": p.x, "y": p.y, "advance": p.advance, "kern": p.kern,
                "bbox": bbox,
            })
        })
        .collect();
    Ok(json!({
        "text": layout.text,
        "width": layout.width,
        "missing": layout.missing,
        "layout_sha": loveletter_render::layout_sha(font, &layout),
        "glyphs": glyphs,
    }))
}

/// Parse the words of `--show` into scene options.
fn scene_options(show: &[String]) -> Result<loveletter_render::SceneOptions> {
    let mut opts = loveletter_render::SceneOptions {
        outline: false,
        skeleton: false,
        guides: false,
        handles: false,
    };
    for word in show {
        match word.trim() {
            "outline" => opts.outline = true,
            "skeleton" => opts.skeleton = true,
            "guides" => opts.guides = true,
            "handles" => opts.handles = true,
            other => {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{other}` is not something render can show"),
                )
                .with_hint("Use any of: outline, skeleton, guides, handles."));
            }
        }
    }
    Ok(opts)
}

/// Rasterize a scene to `out` and describe the file.
pub(crate) fn write_png(
    scene: &loveletter_render::Scene,
    out: &Path,
    height: u32,
    transparent: bool,
) -> Result<Value> {
    use loveletter_render::{RasterOptions, ink_frame, rasterize_png};
    if height == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "height must be greater than 0",
        ));
    }
    // The picture holds all the ink. An accent over a capital or a mark over
    // a tall letter stands above the ascender, and the band of the line alone
    // would cut it off. The image keeps its height, and the drawing scales to fit.
    let scene = loveletter_render::Scene {
        frame: ink_frame(scene),
        ..scene.clone()
    };
    let png = rasterize_png(
        &scene,
        &RasterOptions {
            height,
            margin: 0.05,
            background: !transparent,
        },
    )?;
    std::fs::write(out, &png).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })?;
    let (width, height) = png_size(&png)?;
    use sha2::Digest;
    Ok(json!({
        "path": out.display().to_string(),
        "width": width,
        "height": height,
        "sha256": hex::encode(sha2::Sha256::digest(&png)),
        "commands": scene.commands.len(),
    }))
}

fn render_command(session: &Session<UfoStore>, cmd: RenderCommand) -> Result<Value> {
    use loveletter_render::{glyph_scene, outline_sha, reference_scene};
    match cmd {
        RenderCommand::Glyph {
            name,
            out,
            master,
            height,
            show,
            transparent,
            ascii,
            cols,
        } => {
            let opts = scene_options(&show)?;
            let drawn = match master {
                Some(name) => loveletter_font::drawn_as(session.font(), &name)?,
                None => session.font().clone(),
            };
            let font = &drawn;
            let glyph = font.glyph(&name)?;

            if ascii {
                // The glyph as text: rasterize its outline and read the
                // numbers, so that an agent can judge a shape without seeing it.
                let mut path = kurbo::BezPath::new();
                for c in &glyph.outline {
                    path.extend(c.path.to_bezpath()?);
                }
                let m = &font.metrics;
                let a = loveletter_render::glyph_ascii(
                    &path,
                    f64::from(m.upm),
                    m.ascender,
                    m.descender,
                    m.x_height,
                    m.cap_height,
                    cols,
                );
                let mut v = json!({
                    "name": name,
                    "advance": glyph.advance,
                    "art": a.art,
                    "bbox": [a.bbox.x0, a.bbox.x1, a.bbox.y0, a.bbox.y1],
                    "ink_share": a.ink_share,
                    "counters": a.counters.iter().map(|k| json!({
                        "bbox": [k.bbox.x0, k.bbox.x1, k.bbox.y0, k.bbox.y1],
                        "width": k.bbox.width(),
                        "height": k.bbox.height(),
                        "area": k.area,
                    })).collect::<Vec<_>>(),
                    "runs": a.runs.iter().map(|r| json!({
                        "y": r.y, "from": r.from, "to": r.to, "width": r.to - r.from,
                    })).collect::<Vec<_>>(),
                });
                if let Some(out) = &out {
                    let mut scene = glyph_scene(font, glyph, &opts)?;
                    let reference = reference_scene(font, glyph);
                    reference.commands.into_iter().rev().for_each(|c| {
                        scene.commands.insert(0, c);
                    });
                    let png = write_png(&scene, out, height, transparent)?;
                    if let Value::Object(m) = &mut v {
                        m.insert("png".into(), png);
                    }
                }
                return Ok(v);
            }

            let out = out.ok_or_else(|| {
                Error::new(
                    ErrorCode::Validation,
                    "render glyph needs --out (or use --ascii to read it as text)",
                )
            })?;
            let mut scene = glyph_scene(font, glyph, &opts)?;
            // The reference outline sits under the glyph's own drawing.
            let reference = reference_scene(font, glyph);
            reference.commands.into_iter().rev().for_each(|c| {
                scene.commands.insert(0, c);
            });
            let mut v = write_png(&scene, &out, height, transparent)?;
            if let Value::Object(m) = &mut v {
                m.insert("outline_sha".into(), json!(outline_sha(glyph)));
                m.insert("foreground".into(), json!(glyph.foreground));
                m.insert("background".into(), json!(glyph.background));
            }
            Ok(v)
        }
        RenderCommand::Text {
            text,
            out,
            master,
            location,
            height,
            size,
            width,
            line_height,
            show,
            transparent,
            measure,
            against,
            before,
            features,
            language,
            vertical,
            kern,
            ascii,
            cols,
        } => {
            let opts = scene_options(&show)?;
            // The font as it stood some changes ago, for the second line.
            let before = match before {
                Some(0) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "--before counts changes, so it must be at least 1",
                    )
                    .with_hint(
                        "Pass `--before 1` for the font as it stood before the latest change.",
                    ));
                }
                Some(steps) => Some(session.font_before(steps)?),
                None => None,
            };
            let features = crate::alternates::feature_args(&features)?;
            let language = crate::alternates::language_arg(language.as_deref())?;
            let out = if ascii {
                None
            } else {
                Some(out.ok_or_else(|| {
                    Error::new(
                        ErrorCode::Validation,
                        "render text needs --out (or use --ascii to read it as text)",
                    )
                })?)
            };
            let drawn = match (master, location) {
                (Some(name), _) => loveletter_font::drawn_as(session.font(), &name)?,
                (None, Some(text)) => {
                    let at: std::collections::BTreeMap<String, f64> =
                        json_arg("location", &text.0)?;
                    loveletter_font::interpolate(session.font(), &at)?
                }
                (None, None) => session.font().clone(),
            };
            // Trial kerns are set on a copy, as the pairs' own entries. The
            // picture then shows them, and the font keeps what it holds.
            let trials = match kern.as_deref() {
                Some(spec) => crate::kern_trial::parse_trial_kerns(&drawn, spec)?,
                None => Vec::new(),
            };
            let drawn = if trials.is_empty() {
                drawn
            } else {
                crate::kern_trial::with_trial_kerns(&drawn, &trials)
            };
            // The text output shows the same drawing as the picture would: the
            // master that was asked for, the kerns on trial, and the column
            // when the text is vertical.
            let Some(out) = out else {
                let mut v = render_text_ascii(
                    &drawn,
                    &text,
                    cols,
                    &features,
                    language,
                    vertical,
                    line_height,
                )?;
                if !trials.is_empty()
                    && let Value::Object(m) = &mut v
                {
                    m.insert("trial_kerns".into(), to_value(&trials)?);
                }
                return Ok(v);
            };
            let mut v = crate::render_text::render_text(
                &drawn,
                &crate::render_text::TextPicture {
                    text: &text,
                    out: &out,
                    height,
                    size,
                    width,
                    line_height,
                    opts,
                    transparent,
                    measure,
                    against: against.as_ref(),
                    before: before.as_ref().map(|(font, steps)| (font, *steps)),
                    features: &features,
                    language,
                    vertical,
                },
            )?;
            if !trials.is_empty()
                && let Value::Object(m) = &mut v
            {
                m.insert("trial_kerns".into(), to_value(&trials)?);
            }
            Ok(v)
        }
        RenderCommand::Rows {
            text,
            rows,
            out,
            size,
            width,
            line_height,
            features,
            language,
        } => {
            let features = crate::alternates::feature_args(&features)?;
            let language = crate::alternates::language_arg(language.as_deref())?;
            to_value(&crate::text_rows::rows(
                session,
                &crate::text_rows::RowsAsk {
                    text: &text,
                    rows: &rows,
                    out: &out,
                    size,
                    width,
                    line_height,
                    features: &features,
                    language,
                },
            )?)
        }
    }
}

/// A line of text printed as text: the ink of every glyph, laid out as the
/// renderer lays it, printed as a grid with the baseline marked. It is the
/// same output that `render glyph --ascii` gives for one glyph, but for a word
/// or a line.
fn render_text_ascii(
    font: &loveletter_font::Font,
    text: &str,
    cols: usize,
    features: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
    vertical: bool,
    line_height: Option<f64>,
) -> Result<Value> {
    let opts = loveletter_render::SceneOptions::default();
    let scene = if vertical {
        // A column, as `--vertical` sets the picture: the vertical forms are
        // on, and the columns are `line_height` ems apart.
        let columns = loveletter_render::break_columns(font, text, None, features, language);
        let upm = f64::from(font.metrics.upm.max(1));
        let pitch = line_height.map_or_else(
            || loveletter_render::natural_line_height(font),
            |em| em * upm,
        );
        loveletter_render::column_scene(font, &columns, pitch, None, &opts)?.0
    } else {
        let layout = loveletter_font::layout_text_in(font, text, features, language);
        loveletter_render::text_scene(font, &layout, &opts)?
    };
    let mut path = kurbo::BezPath::new();
    for cmd in &scene.commands {
        if let loveletter_render::DrawCmd::Fill { path: p, .. } = cmd {
            path.extend(p.clone());
        }
    }
    let frame = scene.frame;
    let m = &font.metrics;
    let a = loveletter_render::glyph_ascii(
        &path,
        frame.width().max(1.0),
        frame.y1,
        frame.y0,
        m.x_height,
        m.cap_height,
        cols,
    );
    Ok(json!({
        "art": a.art,
        "bbox": [a.bbox.x0, a.bbox.x1, a.bbox.y0, a.bbox.y1],
        "ink_share": a.ink_share,
    }))
}

/// `font likeness`: every character of the font (of `script`, when one
/// is named) compared with the same character in the built font at `path`.
/// The least alike come first.
fn font_likeness(
    font: &loveletter_font::Font,
    path: &Path,
    face: u32,
    script: Option<&str>,
    top: usize,
) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("cannot read {}: {e}", path.display()),
        )
        .with_hint("Pass a built font (.ttf, .otf or .ttc) with --against.")
    })?;
    let mut chars: Vec<char> = font
        .ordered_glyphs()
        .filter(|g| g.alternate.is_none())
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| script.is_none_or(|s| loveletter_font::score::script_of_char(*c) == Some(s)))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    if chars.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            match script {
                Some(s) => format!("the font draws no character of the {s} script"),
                None => "the font draws no character to compare".into(),
            },
        )
        .with_hint("`font coverage` names the scripts the font draws."));
    }
    let theirs = loveletter_compile::import_ttf(&bytes, face, Some(&chars), None, None)?.font;
    let mut compared = loveletter_render::likeness_of(font, &theirs, &chars);
    compared.sort_by(|a, b| a.likeness.total_cmp(&b.likeness));
    let floor = loveletter_render::LIKENESS_FLOOR;
    let below = compared.iter().filter(|l| l.likeness < floor).count();
    let median = compared.get(compared.len() / 2).map(|l| l.likeness);
    let worst: Vec<&loveletter_render::Likeness> = compared.iter().take(top).collect();
    let next_step = match worst.first() {
        Some(w) if w.likeness < floor => {
            let shown: String = worst.iter().take(12).map(|l| l.ch).collect();
            format!(
                "Look at the least alike beside the reference: `render text \"{shown}\" --against {}`. A composed character may be built from the wrong structure or squeezed (`glyph show {}` names its parts); a drawn one may be drawn wrong.",
                path.display(),
                w.glyph
            )
        }
        _ => "Every character reads like the reference's.".to_owned(),
    };
    Ok(json!({
        "against": path.display().to_string(),
        "compared": compared.len(),
        "reference_lacks": chars.len() - compared.len(),
        "floor": floor,
        "below_floor": below,
        "median": median,
        "worst": worst,
        "next_step": next_step,
    }))
}

/// This font's line over the same text set in the built font at `path`, each
/// with its name as a caption. The result also holds what the reference line holds.
pub(crate) fn proof_against(
    font: &loveletter_font::Font,
    text: &str,
    path: &Path,
    opts: &loveletter_render::SceneOptions,
    features: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
) -> Result<(loveletter_render::Scene, Value)> {
    let proof = loveletter_compile::proof_against(font, text, path, opts, features, language)?;
    let glyphs: Vec<Option<&str>> = proof
        .theirs
        .glyphs
        .iter()
        .map(|g| g.glyph.as_deref())
        .collect();
    let against = json!({
        "path": path.display().to_string(),
        "labels": proof.labels,
        "layout_sha": proof.their_layout_sha,
        "line_width": proof.their_width,
        "missing": proof.theirs.missing,
        "glyphs": glyphs,
        // How far each glyph stands above the baseline, as the reference's
        // own engine set it: a mark stacks, a letter stays on the line.
        "heights": proof.theirs.glyphs.iter().map(|g| g.y).collect::<Vec<_>>(),
    });
    Ok((proof.scene, against))
}

/// The word's rhythm, read off an outline-only raster of the line at
/// `height` pixels. The numbers are the same whether a person asked for a
/// picture with guides or for no picture at all. `render text --measure` and
/// `font rhythm` therefore agree to the digit.
pub(crate) fn line_rhythm(
    font: &loveletter_font::Font,
    layout: &loveletter_font::Layout,
    height: u32,
) -> Result<Value> {
    use loveletter_render::{RasterOptions, SceneOptions, rasterize, rhythm_of, text_scene};
    if height == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "height must be greater than 0",
        ));
    }
    let scene = text_scene(font, layout, &SceneOptions::SHAPE)?;
    let opts = RasterOptions {
        height,
        margin: 0.05,
        background: true,
    };
    let pixmap = rasterize(&scene, &opts)?;
    to_value(&rhythm_of(font, layout, &pixmap, &opts))
}

/// Width and height from a PNG's IHDR chunk.
pub(crate) fn png_size(png: &[u8]) -> Result<(u32, u32)> {
    let be = |i: usize| -> Option<u32> {
        png.get(i..i + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    match (be(16), be(20)) {
        (Some(w), Some(h)) if png.starts_with(b"\x89PNG") => Ok((w, h)),
        _ => Err(Error::new(
            ErrorCode::Internal,
            "rendered file is not a PNG",
        )),
    }
}

/// The pen that draws a glyph: its own, its script's, or the font style's.
fn pen_of(font: &loveletter_font::Font, glyph: &Glyph) -> Pen {
    font.pen_of(glyph)
}

/// The strokes whose ink, measured in `outline`, is wider or narrower than
/// the pen by more than a third. There the one-pen model is wrong, and the
/// list shows a person which widths to look at.
fn off_pen(outline: &[Contour], strokes: &[Stroke], pen: &Pen) -> Vec<Value> {
    loveletter_font::skeleton::measure_strokes(outline, strokes, pen)
        .unwrap_or_default()
        .into_iter()
        .filter(loveletter_font::Extracted::off_pen)
        .map(|m| json!({ "stroke": m.stroke.id, "width": m.width, "pen": m.pen }))
        .collect()
}

/// What `settings show` and every settings change reply: the stored value,
/// the value in effect, and why. The CLI reads the system's language from the
/// locale variables. An app asks its platform, so the two can differ.
fn settings_reply(settings: &Settings) -> Value {
    let (effective, source) = settings.language_in_effect(Language::of_environment());
    json!({
        "language": settings.language.map(Language::tag),
        "effective": effective.tag(),
        "source": source,
        "languages": Language::ALL.iter().map(|l| json!({"tag": l.tag(), "name": l.own_name()})).collect::<Vec<_>>(),
        "path": Settings::path().display().to_string(),
        "reader": settings.reader,
    })
}
