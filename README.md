<p align="center">
  <img src="assets/icon-256.png" width="192" height="192" alt="A cream envelope lying flat, sealed with a heart-shaped red wax seal">
</p>

<h1 align="center">loveletter</h1>

<p align="center">A font design tool for humans and AI harnesses.</p>

Letters are drawn as skeletons swept by a pen, so one change to the pen
restyles the whole font. The font is plain text on disk (UFO 3 and a
designspace), and three surfaces work on the same font at the same time:

- **The CLI** is for people and agents. Every command answers in JSON, every
  error says what happened and what to do next, and `loveletter schema`
  describes all of it, so an agent can learn the tool from the binary alone.
- **The macOS, Linux and Windows apps** are for people: watch an agent's
  changes land live, steer it with notes, and correct what it did. The apps
  offer the same operations as the CLI and nothing more.

<p align="center">
  <img src="assets/screenshots/cli.svg" width="100%" alt="A terminal: loveletter makes the font Demo, sets the advance of the letter a, and runs check, answering each command in JSON; undo without a number says which change is the latest and how to undo it">
</p>

<p align="center">
  <img src="assets/screenshots/macos.png" width="32%" alt="The macOS app with the font Demo open: the style menu, the words Fonts are set in the font, and the grid of its letters, each one accepted">
  <img src="assets/screenshots/linux.png" width="32%" alt="The Linux app with the same font open: a header bar, the word about set in the font, and the grid of its letters">
  <img src="assets/screenshots/windows.png" width="32%" alt="The Windows app with the same font open: the envelope icon in the title bar, the File, Edit and Help menus, the word love set in the font, and the grid of its letters. The three pictures read: Fonts are about love">
</p>

<p align="center"><sub>The CLI, and the macOS, Linux and Windows apps, on the same font.</sub></p>

Start with [a first font](#a-first-font-in-five-minutes), then [start from
your script](#start-from-your-script) ([Latin, Cyrillic and
Greek](#latin-cyrillic-and-greek), [Han](#han), [kana](#japanese-kana),
[Hangul](#hangul), [Arabic](#arabic), [Devanagari](#devanagari), [coding
fonts](#coding-fonts-and-terminals), [handwriting](#handwriting-joined-script)),
[draw](#drawing), [space and kern](#spacing-and-kerning), add
[styles](#families), [check that it reads](#check-that-it-reads) and [ship
it](#ship-it). [Every command](#every-command) lists the whole CLI by what it
is for, with the app's menu item beside it.

## Build

macOS, Linux (GTK 4 and libadwaita) and [Windows](#windows) (WinUI 3).
Rust is pinned to 1.100.0 in `rust-toolchain.toml`; rustup installs it on
first build.

```sh
cargo run -p loveletter-ui-macos                       # the macOS app  # (app)
cargo run -p loveletter-ui-gtk                         # the Linux app  # (app)
cargo run -p loveletter-ui-windows                     # the Windows app, inside Windows  # (app)
cargo run -p loveletter-cli -- version                 # the CLI; `loveletter` below means this
```

`loveletter version` reports the tool's name, its author, its repository
(`https://github.com/nettsundere/loveletter`), its description and the
versions of its engines. The About window of each app shows the same name,
version, author and repository. There the repository is a link: it opens in
your web browser when you press it, and loveletter sends nothing anywhere
before that. The Linux app shows the link as the Website row of the
dialog's Details page. It also offers Report an Issue, which opens the
repository's list of issues.

Every app carries the same icon, the sealed envelope of `assets/`:

- **macOS:** the bundle's `Loveletter.icns`, in the Dock, the app
  switcher and Finder.
- **Linux:** the icon `loveletter` of the icon theme, in the dash, the
  window switcher and the About dialog. To have GNOME list the app, copy
  `assets/nettsundere.loveletter.desktop` to
  `~/.local/share/applications` and `assets/icons/hicolor` into
  `~/.local/share/icons`.
- **Windows:** `Loveletter.ico`, in the title bar, on the taskbar and,
  for the program file, in File Explorer.

### Windows

The CLI, the crates and the Windows app build for Windows on ARM64 and on
x86_64. The build uses llvm-mingw, the open-source LLVM toolchain, so it
needs no Microsoft build tools and no licence to accept.

The Windows app (`loveletter-windows.exe`) is WinUI 3, the UI of the
Windows App SDK, written in Rust. Each view's layout is XAML markup that
the app reads at run time, and the Rust code wires the controls that the
markup names. It runs on Windows 11
with the Windows App Runtime installed, in the release that the app was
built against (2.6.5) or a newer one of the same family. An older runtime
is not used: the app built from 2.6.5 ended when a menu opened on 2.2. On
a PC without that release, the app says so at start and offers
[Microsoft's
installer](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads)
(`WindowsAppRuntimeInstall-<arch>.exe`). The app asks Windows to add the
installed runtime to itself (the Dynamic Dependency API of Windows 11), so
it ships no DLL of Microsoft's beside its own file. It reaches WinUI through
`crates/loveletter-ui-windows/src/bindings.rs`, which `windows-bindgen`
writes from the Windows App SDK's metadata for the types that
`crates/loveletter-ui-windows/winappsdk-filter.txt` names; `cargo xtask
winappsdk-bindings` writes the file again after a change to that list
(it downloads the SDK's NuGet packages once, into
`~/Library/Caches/Loveletter/winappsdk`). The same step writes the
release beside the bindings, and the app asks Windows for that release or
a newer one. The app is a window per font with the family and the style
in its title bar, a menu bar (File, Edit, Font, Glyph and Help, each
opened with Alt and its first letter, and the Windows shortcuts Ctrl+Z
and Ctrl+Y), the style
switcher, the glyph grid, the preview, and the status line of the other
two apps, and it follows the system's light or dark mode and its accent
colour. File › Open… (Ctrl+O) shows the file picker of Windows: choose a
`.designspace`, or a `.plist` file inside a `.ufo` folder to open that
UFO. The picker starts in the folder that holds the open font. The chosen
font takes the place of the open one. Settings
(File › Settings…, Ctrl+,) is a page of the window with a Back button, as
Windows apps have it; the language chosen there is the one that
`loveletter settings` reads and writes, and a choice made from the CLI
reaches the open window. Every
control carries the identifier that the blackbox scenarios find it by
(UI Automation's `AutomationId`) and a name in words that Narrator reads.
The sheets and windows of the other two apps run from its menus. Each
sheet is a Windows dialog. Compare Text, Import Letters from a Picture
and the glyph editor are windows of their own beside the main window.
Edit opens the glyph that the field names in the editor. The editor
draws the glyph and puts a control on every point. Narrator reads which
point a control is, and the control's value is where the point stands.
The arrow keys and the mouse move the selected point. A panel beside the
drawing holds the pen, the strokes, the ligature and the family.
Every command of the CLI runs from the Windows app, as it does from the
other two: `COMMANDS_ON_MACOS_AND_LINUX_ONLY` in
`crates/loveletter-ui-ids/src/command_controls.rs` is empty, and a check
keeps it so.

The same steps work on a Mac, which cross-compiles, and inside Windows:
1. Add the two targets with rustup (below).
2. Get llvm-mingw. On a Mac, `cargo xtask windows-toolchain` fetches the
   release that the Windows test machine gets into
   `~/.cache/loveletter/`, checks it against its SHA-256, and `cargo xtask
   merge` finds it there. By hand,
   download it from [its releases](https://github.com/mstorsjo/llvm-mingw/releases):
   on a Mac `llvm-mingw-<date>-ucrt-macos-universal.tar.xz`, in Windows
   `llvm-mingw-<date>-ucrt-aarch64.zip` or `-ucrt-x86_64.zip`.
3. Unpack it anywhere and put its `bin` folder on the PATH (the fetched
   release is at `~/.cache/loveletter/llvm-mingw-<date>/bin`).
   `.cargo/config.toml` names the linker and the C compiler by their plain
   names (`aarch64-w64-mingw32-clang`), so cargo finds them on either system.
   It also links the C runtime into each program, so `loveletter.exe` runs
   on any Windows 10 or 11 without a DLL of llvm-mingw's beside it. And it
   gives each program's main thread 8 MB of stack, as macOS and Linux do:
   Windows gives 1 MB unless the program asks for more, and a debug build
   of the CLI needs more.
4. Inside Windows, make the host the same toolchain with `rustup set
   default-host aarch64-pc-windows-gnullvm` (or `x86_64-pc-windows-gnullvm`),
   so that build scripts link with llvm-mingw too.

```sh
rustup target add aarch64-pc-windows-gnullvm x86_64-pc-windows-gnullvm
export PATH="$HOME/llvm-mingw/bin:$PATH"                 # where llvm-mingw was unpacked
cargo build --target aarch64-pc-windows-gnullvm -p loveletter-cli   # target/aarch64-pc-windows-gnullvm/debug/loveletter.exe
cargo test --no-run --target x86_64-pc-windows-gnullvm --workspace --exclude loveletter-ui-blackbox   # the tests build; they run inside Windows
```

On Windows the CLI does what it does elsewhere, with these differences:
- `font reading read` runs the reader through `cmd /C`, so the reader
  names the sheet as `%LOVELETTER_SHEET%`.
- Each reader runs in a job object. Stopping a reader stops everything
  that it started. When loveletter ends, however it ends, its readers end
  with it.
- A word that starts with `~\` or `~/` names a place in the home folder,
  as in a Unix shell.
- The settings live in `%APPDATA%\Loveletter`, the readings in
  `%LOCALAPPDATA%\Loveletter\readings`, and the installed fonts come from
  `C:\Windows\Fonts` and the person's own Fonts folder.
- Windows has no CUPS, so `print sample` writes the pages to files
  (`--out`) for another program to print.
- `loveletter-ocr` reads with Windows.Media.Ocr, the text recogniser that
  Windows provides. Windows reads one language at a time, with the
  recognisers that come with the languages added in Settings (Time &
  language, Language & region). So the reader reads in the first language
  of `--languages` that this machine has a recogniser for. Without one, the
  reading fails and names the PowerShell command that adds a recogniser.
  `loveletter-ocr --can-read` names the languages that this machine reads,
  so `font legibility` leaves out the scripts that it cannot read.
- loveletter finds an installed font by its name through DirectWrite, the
  font service of Windows. DirectWrite knows a family by its name in any
  language, so `--against 微软雅黑` finds Microsoft YaHei. A name can also be
  a family and its face, such as `Segoe UI Semibold`. Without `--against`,
  `font compare` tries Microsoft YaHei, Yu Gothic, Malgun Gothic, Segoe UI,
  Leelawadee UI, Nirmala UI and Arial.

## A first font in five minutes

```sh
loveletter font new ~/Fonts/Demo --family Demo         # 439 placeholder letters: Latin, accents, Ø Ł ß Æ…, Vietnamese, ¿ ¡, £ © ½
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace   # so the commands below need no --font
loveletter glyph derive --all                          # accept the placeholders into the font
loveletter font set-style --pen '{"shape":"ellipse","width":90,"contrast":0.2,"angle_deg":0}'
loveletter font space                                  # sidebearings from the shapes
loveletter kern auto                                   # kerning from the shapes
loveletter kern check --top 5                          # the five pairs most worth a look, in words
loveletter check                                       # problems that will bite later; must be empty
loveletter font review                                 # what a designer would say, each remark with its fix
loveletter --dry-run font review --fix                 # the fixes that are complete commands on one glyph, as they would run; without --dry-run each runs as its own undo step
loveletter glyph measure --all                         # every glyph's stems, sidebearings and ink box, one table
loveletter glyph diff o --steps 1                      # what moved in o since the last change: the points, by how much, parts and anchors, and the farthest place of the outline
loveletter render text "Hamburgefonstiv" --out word.png
loveletter font build --out Demo.ttf --check
```

In the app: **File › New Font…**, then **Glyph › Derive Glyph**, the pen
fields in the editor, **Font › Space All Glyphs**, **Font › Auto Kern**,
**Font › Check…** and **File › Export…**. Every step is one undo.

Placeholders keep the template's look until you draw or accept them, so a
grey letter in the grid is one nobody has worked on yet. Right-click a cell
to copy its character or its glyph name (`uniXXXX`) to the clipboard — the
way to type a rare character you found by eye.

A font fresh from any template, every letter accepted, is `check`-clean.
`check` and `font review` measure an italic upright, in the frame its
letters were drawn in: a slanted top crossing the advance, or an accent
seated along the slant, is the italic, not a fault. `font space` spaces an
italic in the same upright frame and carries the sidebearings back to the
slanted drawing, so a font slanted with `font set-metrics --italic-angle`
and then spaced is `check`-clean too. A part (a glyph with no
code point that other glyphs place, such as a tail several letters share or
a mark from `font mark set`) takes the room of the letters that place it,
so its advance of 0 is no fault; an unencoded glyph that nothing reaches (no
letter places it, no ligature, feature or form leads to it) still is.

## Agents and people on the same font

### For agents

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter prompt                                      # the briefing to read first
loveletter schema                                      # every command, op, reply and error, as JSON Schema
loveletter note list --open                            # what the person asked for; answer these first
loveletter --actor designer glyph set-skeleton o --strokes '[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,200,250,0,360)"}]'
loveletter glyph show o n --fields pen_scale,joins     # several glyphs at once, only the fields asked for
loveletter batch --ops @ops.json --label "recompose"   # ops from a file; --ops - reads them from stdin  # (example)
printf 'glyph derive n\nglyph derive m\n' > fix.txt   # commands as you type them, one a line
loveletter batch --commands @fix.txt                   # run in one session: every style opens and saves once
loveletter history                                     # who changed what, newest first
loveletter history --since 2026-11-14                  # only the changes made on that day or later
loveletter history --since 2026-11-14T18:48 --until 2026-11-15   # a stretch of time: from that minute to the end of the next day
loveletter history --id 12                             # what change 12 recorded: its op, the inverse for undo, their glyphs and sizes  # (example)
loveletter undo --id 12                                # undo names the change it takes back  # (example)
loveletter note resolve 1 --by 12                      # the change that answered the note  # (example)
```

- Name yourself with `--actor` (or `LOVELETTER_ACTOR`), so the person and
  other agents can tell whose change is whose.
- `undo` and `redo` take the history ids they mean and refuse when someone
  else's change is on top, so nobody takes back more than they meant. Each
  change in the reply names the glyphs stepping it changed (`glyphs`).
  `undo --latest` takes back the latest change when the same `--actor` made
  it, so an agent need not look up its own last id.
- `loveletter prompt` works before any font exists: it explains the tool
  and lists the templates to start from.
- `schema` lists the arguments of each command under `arguments`, read from
  the parser itself. Each argument has its flag (or its place on the line),
  its help, its default, its choices, whether the command needs it, and
  how to give several values. Its `kind` says what it holds: `glyph`,
  `open_path`, `save_path`, `folder`, `choice`, `flag`, `number`, `json` or
  `text`. The kind comes from the type that the argument parses to, so a
  name cannot make it wrong. Every argument has help.
- Each argument also says how it goes with the others, as the parser
  checks them. `conflicts_with` names the arguments that the command
  refuses together with it, both ways. `requires` names what it needs as
  well. `required_unless` names the arguments that can stand in for it when
  it is left out. A row's `groups` lists the groups of arguments that limit
  what the command takes: `required` when the command needs one of them,
  and `multiple: false` when it takes one at most. The flags that every
  command takes are listed once, under `global_arguments`. The apps draw
  **Font › More Commands…** from these.
- `batch` applies several ops as one undo step. `--ops` takes the JSON
  inline, `@ops.json` from a file, or `-` from stdin, so a batch of
  thousands of ops is not limited by the shell. What follows the ops (the
  glyphs built on what they changed, the composed characters whose parts
  moved) is drawn once at the batch's end, side by side on every core,
  and its reply's `glyphs` names those too; an op on a glyph whose parts
  an earlier op moved sees it drawn again first.
- `batch --commands` runs commands as one change. It takes them as you
  type them after `loveletter`: one command a line, with `#` comments, or
  a JSON array of argument lists (`[["glyph","set-skeleton","a","--strokes","[…]"]]`).
  Like `--ops`, it reads them inline, from `@file`, or from stdin (`-`).
  Every style of the family opens once and saves once. When the commands
  run one at a time, each of them opens and saves every style. On a family
  of 27,000 glyphs that takes 10 to 30 seconds a command. Each command is
  worked out from the font as the commands before it left it, as if each
  had been saved. A command may give its own `--in-style` and `--only`, and
  a shared edit reaches the other styles as it does on its own. A batch
  runs the commands that edit glyphs, `batch --ops`, and the commands that
  edit kerning pairs, the voice, groups and notes (`kern set`, `kern
  delete`, `kern auto`, `kern voice set`, `group set`, `note add`, `note
  resolve` and the like). It refuses any other command before it changes
  anything, and says why for each one: it only reads the font, it steps the
  history, it changes the font as a whole (a `font` command), or it edits
  from a file or a picture. A command that fails stops the batch, and
  nothing is saved. The reply gives each command's own
  reply under `commands`, and each style's history entry under `styles`.
  Undoing the first entry undoes the batch in every style. With
  `--keep-existing`, a `glyph new` for a glyph that is already there keeps
  that glyph. A batch reads each font that its `glyph copy --from`
  commands name once, and reads it again only when another process saves
  it meanwhile. So a batch of many copies from a large font takes seconds,
  where the same copies one by one read the font for each copy.
- `glyph show` reads several glyphs (`glyph show o n`) or all of them
  (`--all`) in one call, with every setting an op can store, unset ones as
  null, [] or false; `--fields pen_scale,advance` keeps only those.
  A name that is not a glyph does not spoil the call: the reply lists it
  under `not_found`, beside the glyphs that it found. Only a call that
  finds none of its names fails.
  `used_by` lists the glyphs built on each one (`glyph show uni4E8D
  --fields used_by`: every character composed with 亍), so after a part
  is redrawn you know which characters to read again.
  `glyph restore --glyph @shown.json` takes back exactly what it printed,
  one glyph or all of them in one undo step.
- `watch` prints every change another process makes to the font as a line
  of JSON, so an agent can follow the person as the app follows the agent.
  Once it has read the font it says so on stderr (`watching: from history
  position …`): a change made after that line is reported, once its history
  entry is written, however long a save under load takes.
- Reading a font never writes it. A font an older loveletter saved is
  upgraded in memory (its line outlines drawn again as curves); the next
  change writes the upgrade first, as an entry of its own by `loveletter`
  that undo takes back like any other.
- `font info` names the format that the font is written at and the one that this
  build reads (`format.written`, `format.reads`; `version` reports the
  latter as `format`). A font is saved in the newest format that the build
  knows. A font that an older build saved is read as it is, and its first
  save by this build writes it in the newest format: that is the whole
  migration, and nothing is asked of you. A font a
  newer Loveletter saved — a format number this build does not read, or a
  field, a stroke role or a history op it does not know — is refused with
  `newer_format` (exit 8), the member named and "update" as the next step,
  never a serde dump; the apps show the same words.
- A flag given without its value, or with a wrong one, says the values it
  takes in the error's hint.

### In the app

- **File › Open…** shows the file dialog of the system. The dialog starts in
  the folder that holds the open font, so the font and the fonts beside it
  are in view. With no font open, the dialog starts where the system puts
  it: in the folder that you used last.
- The app follows every change live and says who made it. The last-change
  line at the bottom of the window names the newest change in the words of
  `history`: `Changed by cli: derive glyph B` for an agent's command, and
  `Changed by gui-macos: make monospace at 600` (`gui-gtk` on Linux,
  `gui-windows` on Windows) for a change that the person made in the app.
  A change that was taken back reads `undo` and its summary, under the
  actor who made the change, whether **Edit › Undo** or an agent's `undo`
  took it back. A change that was made again reads as it did at first.
  Some menu items write a fuller line of their own instead (Join Letters
  counts the letters), and the app adds what else the change did after a
  semicolon: the pairs kerned again, the other styles reached.
  The app takes a change
  in without holding the font, reading only the files that moved, so an
  agent's command never waits for the app: only a save holds the font, for
  the moment of its write. When the app's own change finds the font held (an
  agent mid-save, or one running command after command), it waits off the
  main thread for as long as the font is held: the window keeps answering,
  the status line says "Waiting for another process to finish changing the
  font…", and the change lands once the font is free, never refused for
  having waited (a hold cannot outlast the process that holds it); changes
  made meanwhile land after it, in order. A change that cannot be written
  for another reason is reported in plain words with what to do next.
- A save (the app's or a command's) writes only the files the change moved:
  the glyphs it changed and those drawn on them, and whichever of the font's
  own files differ; the rest are neither made nor compared, and the files
  end up exactly as a whole save would leave them. The history keeps its
  line boundaries beside itself (`.loveletter/history.lines`), so a change
  appends to a gigabyte of history without reading it. A one-glyph change
  to a 5,600-glyph font costs its read and a few file writes.
- **Edit › Undo** names the change it will take back, and refuses if an agent's
  change landed in between. Undo and Redo scroll the grid to the first
  glyph they changed, so the change is in view, even at the far end of a
  long grid. Undo pressed twice in a row takes back two changes: on
  Windows, where a step is made off the window's thread, a menu item that
  is chosen while an undo or a redo is on its way waits for that step, and
  then acts on the font as the step left it. Exit never waits.
- The window's top holds two rows: the font's (the style switcher, **This
  style only**, and the glyph to open in the editor) and the preview's (the
  line of text, which takes the width, then **Features**, **Vertical** and
  the master). The window is never narrower than both rows need.
- With **Vertical** ticked, the preview moves into a pane at the window's
  right edge. The pane is as tall as the window, and the column fills it.
  The rows and the glyphs keep the room on the left. The pane starts as
  wide as the column needs. Drag its divider to change that, and the app
  keeps the width for next time. Unticked, the preview is the strip above
  the glyphs again.
- Every text field (the preview line, the glyph to edit, a sheet's fields)
  cuts, copies, pastes and selects all from the keyboard (⌘X ⌘C ⌘V ⌘A,
  Ctrl+X/C/V/A), from **Edit** and from its right-click menu. ⌘Z (Ctrl+Z)
  in a field takes back its typing first, and only then the font's
  changes; typing is never a change to the font.
- **Keyboard Shortcuts** in the Linux app's primary menu (Ctrl+?) lists the
  keys that the app answers, on one page. Escape closes it. The macOS app
  writes the same keys beside the menu items that they run.
- The main window opens at the size that it had when the app was last
  quit or the window closed, and on the Mac also in the same place, unless
  that place is on a display that is no longer connected. The app keeps
  this in its own `settings.json`, beside the language. On the Mac, ⌘M
  minimizes the window, as in every Mac app, and **Font › Masters…** is
  ⌥⌘M.
- **Glyph › Notes…** (⌥⌘N, Ctrl+Alt+N) pins a note to a glyph, a point, a
  Shift-dragged region or the preview's text. Agents read it with
  `note list` and answer with the change that addressed it; the note shows
  that change, by the name `history` gives it, and offers **Undo That
  Change**. **Resolve** answers the chosen open note with the newest change
  made since it was written, as `note resolve --by` does; with no change
  since, it says so and changes nothing. The sheet opens at once: a resolved note's change is named
  from the history in the background, "reading its name from the
  history…" until it is.
- **Edit › History…** (⌘Y, Ctrl+H; ☰ › History… on Linux) lists the font's
  changes, newest first, as `history` does: each change's number, what it
  did and who made it, so a person sees what an agent did. Each row ends
  with the time of its change, which `history` gives in `at` and `when`.
  The system's own formatter writes it, in your language and on your
  clock: the time of day for a change of today, and the date for an older
  one. A long line is cut short before the time, and the row's tooltip
  shows the whole line with the date and the time of day. **Since** and
  **Until**, above the list, cut it to a stretch of days, as `history
  --since` and `--until` do with a date; both days are included. Each app
  takes a date the way of its system. On the Mac a check box turns the
  date on, and a date field holds it. On Linux and on Windows a text
  field takes the day as your system writes a short date (`14/11/2026`
  or `11/14/2026`), and as the CLI writes a date (`2026-11-14`). The
  system's own reader decides the order of the day and the month, and
  what a year of two digits means. A day needs its year: `3/4` and
  `14 Nov` are no dates here, and `3/4/2026` and `14 Nov 2026` are. A year
  typed with two digits is of this century (`26` is 2026), since no
  font's history holds a change from before 2000; a year of three digits
  is no date.
  After Enter the field shows the day in your system's form with the
  year in full, so you see what it read. A button beside the
  field opens a calendar, and the day chosen there is written into the
  field. An empty field cuts nothing and shows today's date as an
  example. A text that is no date cuts nothing either; Enter on such a
  text says why. The list holds the newest 50 changes of those days, and
  follows the font while it is open. When those days hold more changes,
  a line beside the list says how many, as `history` does in `in_range`.
  **Undo Back to This Change** takes back the
  chosen change and every change after it, as `undo --id` does for each.
  An undone change stays in the list, marked "(undone)", and **Edit ›
  Redo** brings it back.
- **Font › Check…** (⇧⌘K, Ctrl+Shift+K) lists every problem and review
  remark; a row opens its glyph. **Fix** runs the fixes that are complete
  commands on one glyph through the `loveletter` command, as `font review
  --fix` does (each its own undo step, recorded under the app's actor), and
  the status line says how many ran and how many wait for the designer.
  **Release Check** reads the family as a foundry's gate reads it, as `font
  release-check` does: every style is built, the status line says how many
  findings in how many styles, and each finding is a row at the top of the
  list with its fix until the font changes. The command is looked for
  beside the app (the app bundle ships it), then on the PATH, else in
  `LOVELETTER_CLI`.
- In the editor, **Stroke:** says what the selected point's stroke is (a
  Latin role or a Han kind such as 撇 or 钩) and sets it, as `glyph
  set-role` does; **End:** below it says who drew each end, the kind
  included.
- In the macOS editor, the points of the drawn outline show beside the
  skeleton's handles. Drag one, or select it and press the arrow keys, to
  correct the outline there while the glyph stays drawn from its skeleton
  (see [Outline overrides](#outline-overrides)).
- The style switcher above the preview picks Regular, Bold, Italic…;
  **This style only** in the editor keeps an edit in one style.
- **Font › Join Letters**, **Hinting Check…**, **Natural Variation**,
  **Even the Colour**, **Even the Letters**, **Compose Han…**, **Lay Out
  Stale Han Characters**,
  **Add Code Ligatures**, **Add
  Glyphs from Template…**, **Glyph › Make Alternate…**, **Parts in Glyph…** and
  **Compose from Structure…** match their CLI commands; long work runs in
  the background with Cancel, and an agent's edit made meanwhile is kept
  (Join Letters works its forms out again from the newer font). Long work
  that ends after the window has opened another font wrote the font that it
  started on; the status line names it, and the window shows nothing of it.
- **File › Import Letters from a Picture…** proposes boxes round the letters
  a picture holds and imports what they name, as `font import-glyphs` does;
  the reading and the import run in the background with a spinner and
  Cancel, which leaves the boxes and the font as they were (an import
  already saving the font finishes, and says what it imported).
- **Glyph › Delete Glyph** on a glyph others are built on asks what to do
  with them, with the three answers `glyph delete` has (see
  [Drawing](#drawing)).
- **Font › More Commands…** runs the commands that have no menu item of
  their own, such as `font info`, `glyph set-components` or `font release`.
  It also lists `font redraw`, whose menu item takes no arguments: the form
  offers the file of its sheet.
  It lists them by what they do, with the CLI's name for each under it. The
  sheet draws a field for each argument that `schema` lists: a glyph field
  starts with the glyph in view (and on the Mac completes the font's glyph
  names), a path has **Choose…**, a choice is a menu, a switch is a check
  box. **Run** (Return) runs the command through the `loveletter` command
  on the open font, with a spinner and Cancel while it works. The reply
  shows under the fields: values as rows, lists of records as tables,
  written pictures with their description, and the command's next step. A
  command that changes the font is one change, which **Edit › Undo** takes
  back, and **Preview** runs it with `--dry-run` first, so nothing is saved.
  A field that the command would refuse (broken JSON, a word where a number
  goes, an empty field that the command needs) is named before anything
  runs, and the keyboard goes to it. So is a combination that the command
  would refuse: a field without the field that it needs, or a set of fields
  of which none is filled in. A filled field greys out the fields that the
  command refuses with it, and the tooltip of each says why. A field left
  at the command's default is left out of the command line.
- Every menu item matches a CLI command; [Every command](#every-command)
  pairs them.

## Start from your script

A font starts from the placeholder skeletons of one template, and `font
add-template` (**Font › Add Glyphs from Template…**) adds another script
later. In a monospace font, every glyph that it adds takes the cell (see
[Coding fonts and terminals](#coding-fonts-and-terminals)). In a family, the script reaches every style. Each style draws it with
the pen of a script whose template was drawn with the same pen: Thai added to
a family whose Latin has a pen of its own in each style takes the Latin pen of
each style. Without such a script, the new one follows the font's own pen.

Every script template draws in the Sea of Love face's style: a slightly
elliptical pen 78 units wide (a tenth lighter across), round ends, and the
letters spaced by the rule at tightness 0.8, as Sea of Love is; the Latin
one with tabular figures. Its zero has no stroke across it, so a year reads
as a year: `font features add zero` makes the slashed zero for code.
The Sea of Love skeletons are the defaults, so a
font that gathers several scripts from the templates reads as one face.
A font that starts from no template (`font new --template none`) takes its
lines from `font set-metrics` and its pen from `font set-style`; that is
how the Sea of Love face itself was founded, on the Han em box (ascender
880) over a Latin descender (-250), with an ellipse pen of 60, before its
scripts were added from their templates.

| Template | Glyphs | What a fresh font of it sets |
|---|---|---|
| `latin-basic` (the default) | 763 | ASCII; the Latin-1 and Latin Extended-A letters but the archaic ĸ ŉ ſ (Western and Central European, Turkish, Baltic, Romanian, Maltese Ħ, Dutch Ĳ, Catalan Ŀ, Sami Ŋ Ŧ), Latvian Ķ Ļ Ņ Ŗ Ģ with the comma below (U+0326) and ģ with the turned comma above (U+0312), as Latvian is set, where Turkish ş keeps its cedilla, and Romanian Ș ș Ț ț with the comma below; every Vietnamese letter (146, tones stacked); the Latin-1 signs ¢ £ ¥ ¤ © ® ± × ÷ ¬ ¦ ¶ § µ ª º, the superiors ¹ ² ³ and fractions ¼ ½ ¾ built from the figures; € № ™ – — “ ” „ ‚ ‹ › … • † ‡ ‰ ′ ″; the no-break space, the hyphens ‐ and ‑ of Unicode, and the spaces of a set width (en, em, figure, punctuation, thin, hair and narrow no-break); the currencies ₽ ₹ ₩ ₫ ₪ ₴, the whole Mathematical Operators block U+2200–U+22FF (∀ ∂ ∃ ∈ ∩ ∪ ∫ − ≅ ≢ ⊂ ⊆ ⊕ ⊗ ⊥ ⊢ ⊤ ∴ …), the arrows ← ↑ → ↓ ↖ ↗ ↘ ↙ and the doubled ⇐ ⇑ ⇒ ⇓ ⇔, the dingbats ★ ☆ ✓ ✗ ● ○, the chess pieces ♔–♟ and the musical notes ♩ ♪ ♫ ♬ ♭ ♮ ♯. |
| `latin-cursive` | 426 | The same letters drawn to join (see [Handwriting](#handwriting-joined-script)), with every Vietnamese letter (146, tones stacked; the horn of ơ grows out of the o's way out, never across the join) and ¡ ¿. |
| `cyrillic-basic` | 137 | Russian, Ukrainian, Belarusian, Bulgarian (ѐ ѝ), Serbian and Macedonian (with their `б` under `sr` and `mk`), Kazakh; Bashkir and Tatar partly. |
| `cyrillic-cursive` | 192 | A joined Russian school hand with Ukrainian, Belarusian, Serbian and Macedonian, whose italic б г д п т text tagged `sr` or `mk` takes, and Kazakh (Ә Ғ Қ Ң Ө Ұ Ү Һ І). |
| `greek-basic` | 75 | Modern (monotonic) Greek: all 68 letters with tonos and dialytika, final ς, the Greek `· ;`. |
| `cjk-basic` | 1893 | A start for a Simplified Chinese text face, with every part the block is built on (see [Han](#han)), the position forms that Sea of Love draws for 208 of those parts (立 马 目 山 on the left, 气 户 鬼 on the outside), the 200 most frequent characters the shipped structures leave whole (温 静 养 黄 … and Japan's 円 図 実 …), and Japanese forms of 12 of its characters (冫 次 角 解 今 念 令 器 房 直 骨 曜), which text tagged `ja` takes (see [Regional forms](#regional-forms)). |
| `kana-basic` | 198 | Every hiragana and katakana, small and voiced forms, Japanese punctuation (see [kana](#japanese-kana)). |
| `hangul-basic` | 240 | Korean jamo, from which the 11,172 syllables are composed, with the archaic compatibility jamo (ㆍ ㅿ ㆁ …) and the old-Hangul Extended-A/B jamo for `--hangul old` (see [Hangul](#hangul)). |
| `arabic-basic` | 240 | Arabic, Persian and Urdu: the 28 letters, the hamza seats, پ چ ژ ک گ ی and ٹ ڈ ڑ ں ہ ھ ے, each in every position it takes, lam-alef, harakat, Arabic-Indic and Persian digits with the Persian and Urdu forms `fa` and `ur` text takes (see [Arabic](#arabic)). |
| `devanagari-basic` | 130 | Hindi and Marathi: every consonant and nukta letter with ळ ऴ, the vowels with ऑ, the vowel signs, half forms, six conjuncts, digits and dandas, and the Marathi ल श text tagged `mr` takes (see [Devanagari](#devanagari)). |
| `bengali-basic` | 115 | Bengali and Assamese, drawn in the Sea of Love manner: the consonants with খণ্ড ত and the nukta letters ড় ঢ় য়, the vowels, the vowel signs (ি ে ৈ drawn before their consonant, ৗ for the split ৌ), the ya-phala ্য, the reph and the rakar, ক্ষ, digits (see [Bengali and the other Indic scripts](#bengali-and-the-other-indic-scripts)). |
| `gurmukhi-basic` | 78 | Punjabi, drawn in the Sea of Love manner under a headline that joins across the word: the consonants with ਲ਼ and the nukta letters ਖ਼ ਗ਼ ਜ਼ ੜ ਫ਼, the vowels, the vowel signs (ਿ drawn before its consonant), the subscript ਹ ਰ ਵ, ਂ ਿ ਾ ੀ ੁ ੂ ੇ ੈ ੋ ੌ, digits. |
| `gujarati-basic` | 108 | Gujarati, drawn in the Sea of Love manner: the consonants with ળ, the vowels, the vowel signs (િ drawn before its consonant), half forms (the letter without its stem), the reph and the rakar, ક્ષ, digits. |
| `tamil-basic` | 61 | Tamil, drawn in the Sea of Love manner: the 18 consonants with ழ ள ற ன and the grantha letters ஜ ஶ ஷ ஸ ஹ, the vowels, the vowel signs (ெ ே ை drawn before their consonant), the pulli ், digits. |
| `telugu-basic` | 114 | Telugu, drawn in the Sea of Love manner: the consonants with ఱ ళ ఴ, the vowels, the vowel signs that grow out of the check mark over their consonant (ి ీ ె ే ై ొ ో ౌ), the vattu subscripts at two thirds of their letter, క్ష, digits. |
| `kannada-basic` | 114 | Kannada, drawn in the Sea of Love manner: the consonants with ಱ ಳ, the vowels, the vowel signs that grow out of the headstroke's hook over their consonant, the vattu subscripts at two thirds of their letter, the ra under a consonant as a hook that falls at the right and runs left (ಪ್ರ), the sign ಿ as a loop that curls back from the hook over the headstroke (ಪಿ), the virama as a flag that rises to the right of the hook (ಕ್), ರ before a consonant as the mark that stands after it (ರ್ಕ), the tail of ೈ as a curl under its consonant (ಕೈ), ಕ್ಷ, digits. ಪ and ಸ are ವ and ನ with the right arm ending under the headstroke, as the script tells them apart. |
| `malayalam-basic` | 133 | Malayalam, drawn in the Sea of Love manner: the consonants with ഩ റ ള ഴ and the chillu ൺ ൻ ർ ൽ ൾ ൿ, the vowels, the vowel signs (െ േ ൈ drawn before their consonant), half forms, the rakar, ക്ഷ, digits. |
| `thai-basic` | 90 | Thai: the 44 consonants with ฤ ฦ, every vowel and sign, the tone marks, the Thai digits, ฯ ๆ ๏ ๚ ๛ and ฿ (see [Thai](#thai)). |
| `lao-basic` | 10 | A stub, not support yet: the letters the script's shaping needs to start from. |
| `emoji-basic` | 5 | Colour glyphs, a start. |
| `terminal` | 424 | Box drawing, blocks and braille, generated for a monospace font's cell (see [coding fonts](#coding-fonts-and-terminals)). |

`loveletter template list` gives the same counts, read off the templates.

```sh
loveletter template list                               # every template with its script and glyph count
loveletter template show greek-basic                   # one template: its frame and every glyph's strokes
loveletter font new ~/Fonts/Han --family Han --template cjk-basic   # a Han font: its ideographs and parts, built from live radicals, and its punctuation
loveletter font new ~/Fonts/Kana --family Kana --template kana-basic   # a Japanese font: every kana, its voiced forms placed live, and Japanese punctuation
loveletter font new ~/Fonts/Hellas --family Hellas --template greek-basic   # a Greek font; with latin-basic in it too, Α Β Ε … follow the Latin letters
```

### Latin, Cyrillic and Greek

`latin-basic` carries Vietnamese: `ơ ư` with their horn, and every vowel
with its tone, a tone over a circumflex or a breve stacked on it (`ế ẳ`), a
dot under the letter (`ệ ợ`). `cyrillic-basic` carries Ukrainian (`є ї ґ
і`) and Serbian and Macedonian (`ђ ћ џ ј љ њ ѓ ќ ѕ`), with the Serbian and
Macedonian `б` that text tagged `sr` or `mk` takes (see [Regional
forms](#regional-forms)), and the Bulgarian and Macedonian `ѐ ѝ`. The
joined `cyrillic-cursive` writes the same letters, and there the Serbian
and Macedonian italic forms differ from the Russian ones more: under `sr`
or `mk` its `б` is drawn like a δ, `г` as ı̄, `д` as g, `п` as ū and `т`
as m̄, each still joined to its neighbours. `greek-basic` has the alphabet with final `ς`,
the tonos (`ά Ώ`), the dialytika (`ϊ ΰ`) and the Greek `· ;`; the capitals
drawn like Latin ones (Α Β Ε Ζ Η Ι Κ Μ Ν Ο Ρ Τ Υ Χ) and `ο` are the Latin
letters placed whole, so redrawing `A` redraws `Α`. `font link-lookalikes`
does the same for any look-alike a font already has.

```sh
loveletter --font ~/Fonts/Demo/Demo.designspace layout "ế"   # one letter, its acute stacked on its circumflex
```

An accent typed after a letter (`q̂́`, or Vietnamese typed with combining
tones) lands where the drawn letters put theirs: the built font gives every
Latin, Greek and Cyrillic letter a place for each combining accent the font
has, read off its ink as an accented letter is seated, and each accent a
place for the next to stack on (`mark` and `mkmk`); `layout`, `shape` and
Core Text agree. The places are the build's, not the glyph's: redrawing a
letter moves them, and `glyph show` lists only the anchors you set
(`glyph set-anchors`, **Glyph › Anchors…**). The second accent of a stack
stands 0.055 em above the ink of the first, so that the two are told apart
at text sizes. To put it elsewhere, give the lower accent an anchor named
after its group (`top` on `brevecomb`): the next accent then stands there in
every letter and every style. A mark with no letter to attach
to — a specimen row of accents, say — stands on a carrier instead of
stacking into one blob: on the dotted circle ◌ (U+25CC) when the font draws
one, by the circle's anchors or centred over its ink, else on room as wide
as its own ink and a gap either side, lifted to the x-height. `layout`,
`render text`, the proof and the web specimen's character rows all show it
so; a mark after a letter is placed exactly as before.

```sh
loveletter layout "́́́"   # three lone accents stand side by side, each on its own room
```

### Han

`cjk-basic` starts a Simplified Chinese text face: 811 ideographs, every one
of the 500 most frequent characters (the order `font coverage` judges by)
among them, built from 126 radicals and components with code points of their
own (氵 亻 扌 讠 钅 纟 艹 宀 辶 彳 攵 灬 礻 衤 …) and 273 position forms (日, 木
and 口 as a left half, 心 as a base, 气 around its inner part …) placed as live parts; and 232 more
parts, drawn because most of the rest of the block is built on them (虫 ⺼ 貝
鳥 魚 車 𧾷 馬 羽 門's halves 𠁣 𠃛 皿 頁 雨 虍 …, the most waited on first),
so `font compose --han --missing` composes 17,486 of the block's characters
where it composed 8,217 and only 1,796 still wait on a part to draw; with the 15
full-width marks Chinese text is set with (，。、；：？！“”《》（）……——) and
the ideographic space; each a full em wide on an em from 880 to −120 (an
em hangs from the ascender, so a font whose Latin descender reaches further
composes and balances its ideographs on the same em), every
stroke with its Han kind, and each character at the share of the pen `font
even` gives it (heavier for 一, lighter for 量), so a new font sets an even
grey from the start.

208 of the position forms come from Sea of Love, the font that the
templates follow. With them, a new font lays its characters out as Sea of
Love does: 丬 stands narrow on the left of 壮, and 气 wraps 分 in 氛. The
template's own 列 删 刻 站 睛 睡 睁 峥 place them too. Sea of Love drew the
forms for a lighter pen with round ends. At the template's pen, 86 of them
would leave a crack between two strokes, so each of those is drawn alone at
the largest share of the pen that keeps its white open (0.7 to 0.95).
Inside a character, a form is drawn with the character's own pen. Fifty
more forms (金 魚 馬 黑 羽 …) close up at every share and wait for a
drawing of their own; until then a new font squeezes those parts.

The template takes Sea of Love's later drawings as well. When Sea of Love
redraws a character or a part, the template takes the new drawing if it
still draws clean at the template's heavier pen. The characters that
place a redrawn part take Sea of Love's placements with it, so they keep
the look that Sea of Love gives them. A drawing that crowds at the
template's pen stays as the template drew it, and so do its users.

A character built from radicals keeps them live and keeps their weight: a
part placed squeezed, stretched, turned or mirrored (`glyph set-components`,
`glyph add-part --scale`) has its skeleton placed so and drawn with the
glyph's own pen, so 日 squeezed into 明 keeps the font's stems and bars, and
an edit of 日 redraws 明 in the same change. A part placed squeezed keeps
the box that it filled when its drawing changes: 攵 drawn three times as
wide still fits its slot in 改, in every style of the family, until the
character is composed again. Undo fits no box: a glyph that the change
fitted comes back as it was, and a glyph that the change left alone keeps
its place. A part placed whole follows the drawing as it
is. A part only moved (the `e` of
`é`), a mark, a baked outline or exact shapes are placed by their outline.
An accent in an accented letter sits on its base by rule, so a redrawn base
carries it. `glyph set-components` refuses to give such an accent a place
of its own and names the two ways that work: move the base's anchor with
`glyph set-anchors`, or run `glyph detach` to make the letter its own
drawing.
`glyph show` says which under `parts`. The saved `.glif` holds what the pen
drew, so every UFO tool sees the same drawing; only outline-placed parts
stay UFO components, and a baked glyph keeps none: its outline is its whole
drawing, what it placed included, and the build ships it once, as `render`
draws it. A name that the font lacks does not stop `font space`: the glyphs
it has are spaced, and the rest are listed under `missing`.
`font space` leaves a part (no code point, placed by other glyphs)
where its letters put it.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph set-components uni660E --components '[{"base":"uni65E5","transform":[0.45,0,0,1,0,0]},{"base":"uni6708","transform":[0.45,0,0,1,500,0]}]'   # 明 = 日 + 月, each squeezed to 0.45 of the width
```

#### Strokes and their kinds

A stroke's `role` can be a Han stroke kind: `heng` 横, `shu` 竖, `pie` 撇,
`na` 捺, `dian` 点, `ti` 提, `zhe` 折, `gou` 钩 (the JSON also takes the
character). Write the skeleton and its kind, and the pen draws the shape: a
撇 tapers, a 捺 swells into a foot cut nearly level, a 点 swells to its end,
a 提 rises from a heavy start, a 钩 flicks out of the skeleton's last piece
(its corner cut across, not mitred, and drawn long enough that its tip
stands clear of the stroke it leaves under any pen, so a hook drawn for a
light pen still reads as a hook, not a jog, under a heavier one), and
every other corner turns as a
square 折 at full weight. A compound stroke is one skeleton named by how it
ends (横折钩 is a `gou`, 横撇 a `pie`, 竖提 a `ti`). How far each shape goes
is the pen's: a monoline or low-contrast pen (contrast up to 0.3) draws a
sans (黑体) with the restraint a text face needs at reading sizes, a 撇
narrowing to half the pen and a 捺 a third wider; a pen of high contrast
(from 0.6, a Song face) or a pointed pen (a brush) draws the brush's own
shapes, a 撇 to a point, a 捺 flaring to half again the pen into a broad
foot, a teardrop 点; between the two the shapes follow the contrast, so
`font set-style --pen` restyles every stroke and there is no other setting.
A template's skeletons were drawn for one pen width (its `frame` says
which, `template_pen` in the reply): a pen moved off it is answered with
the review to run, since a junction may read as a crack at the new weight.
Shapes are relative to the pen, so its width, contrast and a glyph's pen
scale still set the weight; a width profile or an end set on the stroke
wins over its kind. `cjk-basic` starts with kinds on every stroke.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph show uni6C38 --fields strokes   # 永 comes with cjk-basic (a part the block is built on); the next line redraws it
loveletter --font ~/Fonts/Han/Han.designspace glyph set-skeleton uni6C38 --strokes '[{"id":"dian","role":"dian","skeleton":"M 450 840 L 540 750"},{"id":"hengzhegou","role":"gou","skeleton":"M 300 650 L 540 650 L 540 40 L 430 120"},{"id":"hengpie","role":"pie","skeleton":"M 150 470 L 380 470 L 120 140"},{"id":"pie","role":"stem","skeleton":"M 830 650 L 600 470"},{"id":"na","role":"na","skeleton":"M 600 500 L 920 70"}]'   # 永, the eight principles in five strokes
loveletter --font ~/Fonts/Han/Han.designspace glyph set-role uni6C38 --stroke pie --role 撇   # one stroke's kind; `loveletter schema` describes each
```

#### Song and Kai

Which face the Han kinds are drawn in follows from the pen, and nothing else:
`font info` and `glyph show` say which under `han_style`. A round pen, or a
broad nib (`ellipse`, `rect`) of contrast up to 0.3, is the sans (黑体)
above. A broad nib of contrast 0.6 or more is a Song face (宋体, 明朝), the
face of running text in books: the nib gives the hairline 横 under heavy
竖, and the kinds add the terminals a knife cuts: a 顿笔, the triangular
knob standing on the right end of every 横 (a `beak` in `terminals`, drawn
by the `kind`), a level cap at the top and foot of every 竖, an upright cut
where a 横 begins, a 撇 run to a point, a 捺 flaring into its foot, a
teardrop 点, a short strong 钩; between 0.3 and 0.6 the shapes come in by
degrees with the contrast. A `pointed` pen is the brush, and the brush
writes Kai (楷体): every stroke sets down with a press and lifts with one
(a 横 and a 竖 rounded at both ends, a 提 from a heavy head), a fuller 撇
and 捺, a 折 turned with a rounded shoulder, and the whole character lifted
about its middle so its 横 rise five degrees while every 竖 stays upright,
as an italic is slanted; the pen's `hairline` sets how much lighter a 横 is
than a 竖 (0.6 reads as a text Kai). What the brush's strokes cannot carry
is said below. A width or an end set on a stroke still wins over its kind,
and a glyph with its own pen (`glyph set-pen`) takes that pen's face.

```sh
loveletter --font ~/Fonts/Han/Han.designspace font set-style --pen '{"shape":"ellipse","width":80,"contrast":0.7}'   # Song: the nib's contrast brings the cut terminals in
loveletter --font ~/Fonts/Han/Han.designspace font info                                                               # han_style: song
loveletter --font ~/Fonts/Han/Han.designspace glyph show uni6C38 --fields terminals,han_style                          # the 横's end: a beak, from the kind
loveletter --font ~/Fonts/Han/Han.designspace font set-style --pen '{"shape":"pointed","width":80,"hairline":0.6}'    # Kai: the brush
loveletter --font ~/Fonts/Han/Han.designspace render text 永 --size 48 --out ~/Fonts/Han/kai.png
loveletter --font ~/Fonts/Han/Han.designspace font set-style --pen '{"shape":"ellipse","width":80,"contrast":0.1}'    # the sans again, drawn exactly as before
```

What the brush writes that the stroke kinds cannot carry, and so a Kai
drawn here does without: the curled 藏锋 entry (the brush touching down
backwards before it runs), which is a change of direction, not of width,
and is drawn as a rounded press; the 顿 at a 折, the shoulder the brush
leaves by pressing before it turns, which a corner draws as one rounded
join; the 捺脚's trailing toe, the foot thinning again to a point past its
flare, which needs a turn the skeleton does not have; and the lean and
proportion a hand gives a whole character, beyond the rise.

#### Composing characters

A Han character is composed from its structure: an ideographic description
sequence, the Unicode operators ⿰ ⿱ ⿲ ⿳ ⿴ ⿵ ⿶ ⿷ ⿸ ⿹ ⿺ ⿻ with their parts,
nested as deep as the character goes (`⿰氵每` for 海, `⿱口⿰口口` for 品).
`glyph compose` lays the parts out for the glyph's pen and em and places
them as live parts, each drawn from its own skeleton with the glyph's pen:
side by side and stacked, a part's share follows its width and its density
(how many stems or bars a line across it meets), the gap between parts is a
pen and a quarter across and a pen down, a little more between dense parts,
and a gap grows where the parts' ink would keep less white between them than
a quarter of a pen across or a whole pen down (the dot of 主 stands clear of
its 王);
a part that is drawn from parts side by side and is squeezed into a slot
keeps the white between them: the template's 阿 is 阝 beside 可, and
where the squeeze in 啊 takes more than a tenth of a pen of that white, 阝
and 可 are placed one by one in 阿's box, each a little narrower, and the
gap between them grows back;
an enclosure's inner part keeps a pen of white below a closed top and
above a closed bottom (玉 in 国, 㐅 in 区, 木 under the bar of 广) and a
quarter of a pen beside a stem (㐅 beside the stem of 匚); inside a frame
(囗 门 凵 匚) it sits a gap inside a closed side and a fixed share in from
an open one (门 holds its part in the upper middle, and a part inside 門
starts below the bottom bars of its two windows and takes the counter's
full width, 丁 in 閅); a part wrapped from a corner takes the room that
the outer part's drawing leaves, so a bar drawn higher gives it more room:
it stands below the outer part's bar and above its floor as a part stands
in a stack, beside its wall as a part stands in a row, and reaches the
slot's edge on its two open sides (工 under the bar of 𠂇 in 左, 方 under
the box of 户 in 房, 口 right of the 丿 of 勹 in 句, 井 above the tail of 辶
in 进, 羊 under the bars of 气 in 氧);
an outer part wrapping from the upper left that is a whole character
rather than a frame opens up for the inner part: 摩 (⿸麻手) sets 手 under
林 inside 广, 倏 (⿸攸犬) sets 犬 under 攵, and 塵 (⿸鹿土) sets 土 under
鹿 where the font draws no outer form of 鹿 (`cjk-basic` draws one, and
土 stands inside it);
every part's ink centre of gravity
goes to its slot's centre; a fully enclosed character (⿴, 国 回) is drawn
six per cent smaller; the face stays within 92 % of the em. A slot takes a position form where the font has one,
in this order: a glyph that says it is one (`glyph position-form uni6C35
--of uni6C34 --position left`), a glyph named for the slot (`uni6728.left`,
`uni4EBA.roof`, `uni5FC3.bottom`, as `cjk-basic` names its 273 (`uni8D70.outer`, 走 drawn to wrap the part beside it, among them), 丶's
four among them; such a form is a part, so `check` asks it for no code
point even before a character places it), or a form
Unicode encodes that the font draws (氵 for 水 on the left, 灬 for 火
below, 艹 for 艸 on top: the CJK Radicals Supplement and Kangxi Radicals,
code point facts only); a form keeps the size it was drawn at, except that
a whole character's form standing beside narrow radicals only (至's left
form beside 阝 in 郅) grows across to fill its slot, up to twice the
width it was drawn at. Where the forms in a row leave a base too little
width for its stretch (鸟 beside 行's left form in 鸻), each form gives up
width, as far as it can and keep its height. The
simplified script's forms (钅 讠 纟 饣) stand only where a structure writes
them: a traditional character keeps its own (鏅 takes 釒 or a squeezed 金,
never 钅). The tool's own structure for a character writes a form itself
wherever it means the form (刂 in 列, 灬 in 照). So where that structure
writes the base in such a place, the base stays whole: 灾 is 宀 over a whole
火, and 叨 has a whole 刀. A structure that you write may name the base and
mean the form (`⿰水每` for 海 still takes 氵). A radical drawn as the whole character (the whole 王 standing for
玉) takes the font's narrow drawing for the slot (`uni738B.left`) where
there is one, and is squeezed like any base where there is not. Otherwise
the base itself is squeezed, and `notes` says so with the form to draw; a
whole 糸, 言 or 金 standing on the left where its narrow form goes is given
a form's share of the width, not a character's, and any other whole
character squeezed onto the left edge of the character (虫 火 魚 馬 車)
gives up a fifth of its weight to what stands beside it. In the middle of a
character it gives up nothing (育 in 撤, ⿰扌⿰育攵). In a row of three
parts, a squeezed part may be three times taller than wide, and more where
it has more bars than stems, so the 育 of 撤 keeps the height of its
neighbours. Except for a whole character's form beside narrow radicals, a
part is never drawn larger than it was drawn (the 丶 atop 鮝 stays a dot). A part wrapped from the lower left
whose outer part fills the corner it would wrap (鼠 in 鼫, 毛 in 毯) is set
beside it instead; one the font draws a wrapping form of (`uni8D70.outer`)
wraps. A part squeezed on the left for want of a form gets one with `glyph
draw-left-form` (**Glyph › Draw Left Form**, offered while the glyph field
names a Han part with no left form): the part's own strokes narrowed by how
many stems a line across it meets (言 to a narrow column, 馬 and 魚 less),
set the full height of the face, a free bottom bar (not the floor of a box,
as in 目) turned into a rising tick and the right-falling stroke into a
dot, as `<part>.left`; every character with the part on its left is
composed again with it, as one undo step.
`font review` names each character that still holds a part squeezed on its
left (`part_squeezed_on_left`), with this command as its fix. Where the
font draws the part's left form already, the character was laid out
without it: the template places 将 by hand with the whole 丬, and a
character composed before its form came keeps the whole part. The fix
then composes the character again with the form. A character that keeps
its structure is laid out again from it (`glyph compose <name>`). A
character placed by hand is composed from the structure that its parts
show, read off where they stand (`glyph compose uni5C06 --ids ⿰丬⿱夕寸`,
with `--redraw` once it is accepted). The composer takes a left form only
for a part on the left of ⿰ or ⿲. So where the part stands elsewhere
(册 under 口 in 嗣), or the character draws strokes of its own beside it,
the fix places the form by hand with `glyph set-components`. A part inside
another part (the two 幺 inside 山 in 幽) is not named.

A whole part squeezed flat at the top or the bottom of a stack shrinks
sideways too, so the character comes out narrow (大 and 目 in 督).
`glyph draw-wide-form` (**Glyph › Draw Wide Form**, offered while the
glyph field names a Han part with no form for the top) draws the part's
wide form from its own strokes. It sets them across the full width of the
face, in a band as tall as the part's bars need (大 low, 目 taller), as
`<part>.wide`. Every character with the part in a stack is composed again
with it, as one undo step. The form is a start to redraw by hand: read
the characters before and after with `font legibility`, because a form
that is only flattened can read worse than the part it replaces.
Whether it reads better is the font's to judge: `font likeness` against a
reference face says so per character. The
glyph remembers its structure (`structure` in `glyph show`), so it is
composed again whenever a part, its pen or its em changes, and composing
it again from the same structure changes nothing; a hand edit to its
strokes or parts makes the drawing yours and the structure is forgotten.
A part named in the structure counts even where the character does not
place it. So 啊, which places the 阝 and 可 of 阿, follows 阿 too.

A composed character also keeps the version of the layout rule that laid
it out (`layout_engine` in `glyph show`; `version` names this build's).
When a new version of loveletter places parts differently, the characters
that an older rule laid out stay as they were. `font review` counts them
in one finding (`layout_stale`) and names the command that lays them out
again. `glyph compose` without `--ids` lays characters out again from the
structures that they keep:

- `glyph compose uni82C1 uni82FE` takes the characters named;
- `--all` takes every composed character;
- `--stale` takes only those that an older rule laid out;
- `--operator ⿱⿳` (or `above_to_below,above_to_middle_and_below`) takes
  only those whose structure uses one of the operators, at any depth.

The choices combine, and `--stale` and `--operator` also narrow a list of
names. A glyph drawn by hand keeps no structure, so these never touch it.
The layouts are worked out side by side, and the whole change is one undo
step. In a family, the open style makes the choice, and the change
reaches the other styles as any edit does. A change of 256 steps or more
reaches them one after another: loveletter holds one style in memory at a
time and drops it once it is saved. A smaller change reaches them side by
side. To lay out a character that
only another style composes, name that style with `--in-style`. The reply counts
the characters `composed` (their parts moved) and `unchanged`. Of the unchanged ones, `version_updated` counts those that
only had the rule's version recorded. In each style where its parts stay
where they are, such a character is not drawn again, and undo puts back only
its old version. `sample` names up to 20 composed
characters, and `left` lists each one left as it was, with why.

In the app, **Font › Lay Out Stale Han Characters** does what `glyph
compose --stale` does, as one undo step. A sheet shows how many characters
are laid out, of how many, with **Cancel**, which leaves the font as it was
until the font is being written. The line under the window then counts the
characters laid out again and those that only took the new version, and
names the first one left as it was, with why.

`font compose --han` composes a set from the 20,397 structures that
loveletter ships. Most of them are Henry Chan's ideographic description
sequences ([hfhchan/ids](https://github.com/hfhchan/ids), his own work under
the MIT License). Their notice is in `crates/loveletter-font/src/han_ids.txt`,
which `cargo xtask han-ids <file>` writes again. They cover China's 8,105,
their traditional forms, Japan's 常用漢字 and 人名用漢字, Korea's 교육용 기초 한자
and the parts that they are built from, in every block (䏝 is in Extension
A, 𬉼 in Extension E). The rest come from the tool's own supplement,
`crates/loveletter-font/src/han_ids_extra.txt`, which is written by hand
(its notice is at the top). The supplement decomposes 333 characters of the
main block that hfhchan leaves whole, with GlyphWiki and CHISE as references
only (澘 is ⿰氵替, 徳 is ⿰彳⿱十⿱罒心). It also decomposes 24 characters of
China's 8,105 that the release has no structure for (㧐 is ⿰扌双).
Give it the characters (`--han 海品林`), a number, that many of the characters the font lacks in
the order `font coverage` lists them, or `--han` alone (or `--han all`),
every character the structures decompose, in parts-before-users order; a
part the font lacks that is composed in turn (每 in 海) is composed before
the characters it serves, and what it leaves whole (一 王 革) is atomic, to
draw. A character that the built-in table has no structure for is
`no_structure`, not atomic. 253 of the 8,105 have no structure, because
the release gives them a part that Unicode cannot encode (乱). The hint
says how to compose such a character from a structure of your own. The other public
tables are GPL (CHISE, cjkvi-ids), CC BY-SA (Wikimedia, KanjiVG) or LGPL
(makemeahanzi), which an MIT tool cannot carry. `font compose --ids-file`
composes from a file of your own instead, one line per character,
`U+6D77<TAB>海<TAB>⿰氵每`, in file order. Either replies a row per character
(composed, unchanged, missing parts with how to add each, drawn by hand
and left alone unless `--redraw` (a template's own drawing accepted as
designed or derived among them; `glyph compose` refuses such a character
outright and names `--redraw`), atomic, no structure, part of itself: a character whose
part the font draws with the character itself, 耂 cut from 老, keeps its
drawing) and is one undo step.
**Glyph › Compose from Structure…** composes the open glyph from the
structure it remembers, or one you write, as `glyph compose` does.

`glyph measure` says how much room each part gets. For each glyph named,
`parts` lists every part that the glyph places (the `--all` table leaves
them out), with its ink box as the glyph draws it: in em
(`ink`: x and y from the origin and baseline, then width and height) and in
font units (`ink_units`). Each part also names the character and the slot
that the structure gives it (票, `inner` in ⿸𭤨票). `--against` measures the
same character in another face, found as `render rows` finds it
(`font:Hiragino Sans GB`, a font file, another loveletter font). loveletter
splits that face's outline into the same parts, one contour at a time: each
contour goes to the part whose ink lies nearest it. Each part then gives its
box in that face under `against`. Where the face draws two parts in one
contour, no split can tell them apart, and `why` says so instead of a box.

`font compose --han --missing` fills a block: every character of
`--block` (U+4E00..U+9FFF, the CJK Unified Ideographs, unless you give
another range, `U+3400-U+4DBF` or one code point) that the font lacks,
parts before the characters built on them, one undo step. A part the font
lacks and the structures leave whole is drawn from one the font draws that
looks like it, and added as a glyph of its own built from it (`stand_ins`:
戶 from 户, the same character in another glyph; ⻀ from 艹 and 氺 from 水,
the same part in another place; ⺲ from 罒, the ideograph Unicode draws the
radical as), so drawing it later moves every character built on it. Only
look-alikes count (Unicode's `EquivalentUnifiedIdeograph`, Unihan's
`kZVariant` and `kSpoofingVariant`, and the position forms that the tool knows),
never a simplified or semantic variant: 贝 for 貝 would change what each
character reads as. The reply says why each character left out is left:
`undecomposable`, whole in the structures (drawn, not composed);
`no_structure`, not in the built-in table; or a part
nothing in the font looks like, which `to_draw` lists up front, the most
waited on first, with the characters that wait on it; `--placeholders`
adds each as a placeholder cross, so those characters compose now and
follow the part once it is drawn. `--dry-run` says all of it before
anything is written. On the cjk-basic template the whole block is 19,543
characters lacking: 19,601 composed (parts included), 28 whole in the
structures (the template draws the 200 most frequent of those it found
whole), 79 with no structure in the built-in table (丄 棄 縁), 18 parts and
characters drawn from look-alikes, and no part left to draw: the template
draws every part the block is built on (齊 黽 and the 330 others). 丶 comes with top,
middle, bottom and inner forms, so a dot is set at its own size, never
blown up to its slot; an overlaid part is centred, so the characters that
hold 丶 elsewhere (压 圡 氷 㕚, and 冭 枣 with their long dots) come
composed of their live parts with the dot placed by hand. **Font › Compose Han…** does the
same, or the most frequent the font lacks, off the main thread with
progress and Cancel, and saves a frequency list with the font as `font
coverage --save-frequency` does.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph compose uni6D77 --ids '⿰氵每'          # 海: 氵 at its drawn width on the left, 每 squeezed beside it, both at the pen
loveletter --font ~/Fonts/Han/Han.designspace glyph compose uni54C1 --ids '⿱口⿰口口'      # 品, nested
loveletter --font ~/Fonts/Han/Han.designspace glyph measure uni6D77                   # 海's `parts`: 氵 left, 每 right, each part's ink box in em and in units
loveletter --font ~/Fonts/Han/Han.designspace glyph measure uni6D77 --against "font:Hiragino Sans GB"   # the same boxes in Hiragino Sans GB, its outline split by contour  # (macOS)
loveletter --font ~/Fonts/Han/Han.designspace glyph review uni6C35 uni6D77     # 氵 drawn as its lightest and heaviest users draw it, and 海, in one call  # (example)
loveletter --font ~/Fonts/Han/Han.designspace --dry-run glyph compose --stale   # the characters an older layout rule laid out: how many would move, and a sample
loveletter --font ~/Fonts/Han/Han.designspace glyph compose --stale --operator ⿱⿳   # lay out again the stale stacked ones, in one undo step
loveletter --font ~/Fonts/Han/Han.designspace glyph position-form uni6C35 --of uni6C34 --position left   # the font's own word on which glyph is the left form of 水
loveletter --font ~/Fonts/Han/Han.designspace --dry-run glyph draw-left-form 虫   # 虫's left form from its own strokes; the characters with 虫 on the left would take it
loveletter --font ~/Fonts/Han/Han.designspace --dry-run glyph draw-wide-form 目   # 目's wide form; the characters with 目 on top of a stack would take it (cjk-basic draws 目's bottom form)
printf 'U+660E\t明\t⿰日月\nU+56FD\t国\t⿴囗玉\nU+6797\t林\t⿰木木\n' > ~/han-structures.txt   # your own lines, or a file under a licence you can use
loveletter --font ~/Fonts/Han/Han.designspace font compose --ids-file ~/han-structures.txt   # a row per line; one undo step; a second run changes nothing
loveletter --font ~/Fonts/Han/Han.designspace font compose --han 50       # the 50 most frequent the font lacks, from the shipped structures; the hint names the parts to draw
loveletter --font ~/Fonts/Han/Han.designspace font compose --han          # every character the shipped structures decompose, in parts-before-users order  # (example)
loveletter --font ~/Fonts/Han/Han.designspace --dry-run font compose --han --missing --block U+6797..U+67A6   # what filling the block would do: composed, stand_ins, to_draw (the parts to draw, most waited on first), undecomposable
loveletter --font ~/Fonts/Han/Han.designspace font compose --han --missing --placeholders   # every missing character of U+4E00..U+9FFF; the parts to draw added as crosses  # (example)
```

#### Han text on the em

Han is set solid on the em, and every command asks how a glyph stands on a
line before it applies a rule. An ideograph, a mark of Chinese punctuation
(，。、 and the other full-width forms) and kana are full width; so, in a Han
font, are the quotes, ellipsis, dash and middle dot it shares with Latin, and
a part without a code point. A shared mark that is built on a Latin glyph
stands as that glyph does: `latin-basic` draws the middle dot as its period,
lifted, so that middle dot is spaced as Latin. A font whose target names a
Latin-like script first (`font set-target --scripts latin,han`) sets the
shared marks narrow, as its Latin text needs, and gives Chinese and Japanese
text its full-width ones as locale forms (`glyph set-locale-form
quoteright.loclZHS --of quoteright --locale zh-Hans`): a locale form of a
shared mark for a language written in Han, kana or Hangul is full width
whatever the font's own script, so `font space` keeps it on the em.

- `font space` stands each on the em. One already there keeps its place in
  the em box; one off it is put back, an ideograph centred, a mark at the
  corner it was drawn in. A composed character is put back by its advance,
  and the composer places its parts as they stand then. A character drawn
  on a part that moves keeps its drawing where it was. So one run puts
  parts and the characters built on them back together. The Latin in the
  same font is spaced by its shapes.
- `kern auto` leaves them out and says how many glyphs and pairs under
  `left_out`: the kern table never moves Han text off its grid (squeezing
  punctuation is the `halt` feature's job). Latin pairs still kern.
- `font build` derives the punctuation compression from the glyphs: `halt`
  halves each full-width punctuation glyph's advance on a line, `chws`
  halves the space set beside one, and `vhal` halves the column glyph's
  advance down a column. All three are on-demand features, off by default,
  so the grid stands until a text engine asks for them (`shape --features
  halt,chws`, `shape --vertical --features vhal`).
- `font review` judges them as Han: `advance_off_em` where one has left the
  em, and the outline remarks (strokes that nearly touch or poke through,
  steps, slivers), none of the Latin ones (a spacing rule, marks, feet,
  terminals, stems against the pen).
- `font build` hints them by their stems alone (`stems_only`): no x-height
  or cap-height zone pulls an ideograph's strokes, and a font of Han alone
  has no zones.
- `font score` and `prompt` count the punctuation Chinese text is set with
  (，。、；：？！“”《》（）): `cjk-basic` brings them, a mark taken out is
  missed (`punctuation_missing`) until it is drawn again, and they say how
  many ideographs and marks are still the template's placeholders.
- `font add-template latin-basic` into a Han font leaves out what the font
  already draws (`skipped`: its own “ ” … — under other names) and draws the
  Latin into the em box (`fitted_to_lines`: descenders from −250 up to −120).

```sh
loveletter --font ~/Fonts/Han/Han.designspace font score                     # coverage han: punctuation 13 of 13, and how many glyphs are still placeholders
loveletter --font ~/Fonts/Han/Han.designspace font add-template latin-basic  # Latin drawn into the em box
loveletter --font ~/Fonts/Han/Han.designspace glyph derive --all
loveletter --font ~/Fonts/Han/Han.designspace font space                     # ideographs stay on the em; Latin spaced by its shapes
loveletter --font ~/Fonts/Han/Han.designspace kern auto                      # Latin kerned; `left_out` names the Han left alone
```

Han text reads as a line of equal cells, and the tool measures the set by what
the eye catches there: the size of each character's face (字面, the ink's box
as a share of the em), the colour it sets (the share of its em cell that is
ink) and the openness of its centre (中宫, the white in the middle ninth of
the face). `glyph measure` gives one ideograph's numbers under `han`, with
`boxy` for an enclosed character (口 国 日, expected six per cent smaller);
with `--against`, `han.against` gives the same numbers for the reference
face, read with the same pen,
and a letter's grey and darkest spot under `letter` (see `colour_off` in
[Check that it reads](#check-that-it-reads)).
`font review` says `face_off` (a face larger than the set's, or smaller on
both axes, with the skeleton scaled to fit), `too_dense` and `too_light`
(with the share of the pen that brings it to the set's colour, within the
0.8 to 1.25 a stroke survives text size in) and `inner_space_closed`. `font
score` and `prompt` carry `evenness`: the spread of colour and of face across
the full characters, even enough at 0.20 and 0.07 (Hiragino Sans GB and
PingFang SC measure 0.19 and 0.06 the same way), and a set far off that is
the first thing in the way. `font even` levels the colour in one undo step:
every ideograph gets the share of the pen that meets the set's median, held
at the band's edge where it cannot (`held`), and a second run changes nothing.
A share that would open a crack in the glyph backs off toward the share it
has, and keeps the furthest step that opens none; a character built on a
glyph whose share moved is measured again in the same run, so the run ends
where the next would start.
A share set with `glyph set-pen-scale --at-most` is the most that the glyph
may be drawn at. Use it for a glyph that reads badly with a heavier pen.
`font even` may lower such a share but never raises it. It lists the glyph
under `held_at_most` when the set's colour asks for more. `font review` does
not ask for more either, and `font even --follow-structure` keeps the share.
`glyph show` reports the mark as `pen_scale_at_most`, and the editor's pen
caption reads "Follow font style at 72% at most". A plain `--scale` clears
the mark. A font with the mark needs format 23 to open.
In the editor's pen panel, **Pen share** holds one glyph's share in
percent; **Set** applies it as `glyph set-pen-scale --scale` does, and an
empty field draws the glyph with the whole pen again.
In the app, **Font › Even the Colour** does the same off the main thread,
with Cancel, and the last-change line says what it set.

Letters have a colour of their own, and `font even --letters` levels it the
same way: each lowercase letter, capital or figure takes the pen scale that
brings the weight of its main strokes to its set's (a script and a kind),
within 0.8 to 1.25, and a letter that would crack at its new scale keeps
the one it has. The weight of a letter is the thickness of its strokes,
read the shortest way through the ink in any direction, so a diagonal or
the top of a bowl reads as thick as a stem drawn with the same pen. It is
taken at the upper quartile, because a letter is as heavy as its stems:
a bowl drawn thin where it leaves the stem does not make the letter read
light. The set's weight is the median of what its letters would read with
no pen scale of their own, so a run does not follow the letters that an
earlier run moved. `glyph measure` reports the same number as
`letter.weight`. It levels a whole font in one undo step, and a second run
changes nothing.
A scale that a person set outside that range is left where it is unless
the letter's weight asks for a move toward the median. In the apps,
**Font › Even the Letters** does the same off the main thread; the status
line says that it works, and the last-change line counts the letters and
the sets.

A font may instead draw every ideograph with the style's pen, so that a
dense character sets a darker grey on purpose. `font weight-policy one-pen`
records that choice, and `font weight-policy even-colour` takes it back.
Without a choice, the command shows the policy: `even_colour` for a font that
never chose, with the `band` of 0.8 to 1.25. Under one pen:
- `font review` reports no `too_dense` or `too_light`;
- `font score` and `prompt` report no uneven colour;
- `font even` refuses to undo the choice, and `font even --follow-structure`
  still runs;
- a crowded character is still drawn with a thinner pen, to keep its white.

The choice is one undo step and reaches every style of the family. A font
that chose one pen needs format 25 to open. In the app, **Font › One Pen for
Ideographs** is checked under one pen, and **Even the Colour** is grey then.

Choosing one pen also removes, in the same undo step, the pen scales that the
ideographs store. The radicals (⺮, U+2EAE) count as ideographs. So does each
form of an ideograph that has no code point of its own:
- a part that a character places whole, with the part's own pen
  (`uni7AF9.top`, `uni7530.left`);
- a form for one language (`uni4ECA.ja`, the Japanese 今).

Each style removes its own scales: a style
that `font even` levelled keeps a scale on each of its ideographs, and the
font would otherwise say one pen while drawing the old levelling. A style
with nothing left to remove still carries the choice to the styles that keep
scales. Two kinds of pen stay, because a person set them:
- a share set with `glyph set-pen-scale --at-most`;
- a pen of a glyph's own (`glyph set-pen`).

A placeholder keeps the pen of its template until a person accepts it
(`glyph derive`), and is then drawn with the style's pen. The choice removes
a placeholder's stored scale but leaves its template pen and its status.

The reply lists the scales that it removed (`cleared`, with each glyph's
old `pen_scale`). It also lists every ideograph that the style still draws
with another pen (`off_the_pen`). Each row there has its `kind` (`pen_scale`,
`at_most` or `own_pen`), its `pen_width` beside the `style_pen_width`, why it
has that pen, and the `fix` that draws it with the style's pen.
`font weight-policy` without a choice reports the same list. In a font that
chose one pen before, choosing it again removes the scales that are left.

Under one pen, `font review` reports an ideograph, or a form of one without a
code point, that its style draws with another pen (`off_one_pen`):
- a stored pen scale, as medium, with the fix `glyph set-pen-scale <name>
  --scale 1` (or `font weight-policy one-pen` for every ideograph of the
  style at once);
- a pen of the glyph's own, as low, with the fix `glyph clear-pen <name>`.

A most that a person set with `--at-most` gets no remark, since the review
never asks for more than that most. A crowded ideograph (`crowded_strokes`)
is sent to a most (`glyph set-pen-scale <name> --scale <k> --at-most`), which
the choice of one pen keeps, not to a plain scale. A crowded ideograph that
stores a scale gets only the `off_one_pen` remark: once the scale is removed,
the expander thins the pen as far as its white needs. The Check window lists
these remarks with their fixes, as it lists every finding of the review.
In the app, the last-change line says how many scales the choice removed in
the style and how many pens it kept. A large font is changed off the main
thread, and the status line reports the work meanwhile. While a style that
chose one pen still keeps pen scales, **One Pen for Ideographs** shows a
mixed state, and its tooltip says how many. Choosing it then removes them and
keeps one pen.

`font balance` sets each character in its em cell as a shipping face does:
its face centred, then pulled a quarter of the way against its centre of
gravity (a character heavy at the top, 下 丁, sits a little lower; one heavy
on the left a little to the right), at most 3% of the em and inside the 92%
band, the pull Hiragino Sans GB and STHeiti show (0.17 to 0.32 of the way)
and cjk-basic as drawn lacked down the cell (0.04). A face larger or smaller
than the set's (`face_off`) is scaled to it, unless scaling would bring two
of its parts within a crack of each other: then it is only moved and listed
as `held`. A boxy face (口 国 日) is drawn slightly smaller whatever it is
now, never larger; a boxy part is scaled but never moved, and every character
that places it keeps its ink (its component is compensated by the inverse
scale). A centre crowded where the set's is open (中宫) is spaced apart
between its parts, so `font review` names a crowded centre that can be spaced
`inner_space` (fix `font balance <name>`) and one that needs a redraw
`inner_space_closed`. Strokes, parts and shapes move, or a baked outline; a
composed character (its structure lays it out), a part others are built from,
a radical or top form drawn as a character (亠 䒑), a rare character of
Extension B and up (most often a part, unless named) and a placeholder are
left alone with why. One undo step; a second run changes nothing, and `font
review` names a face more than 3% of the em off its place (`off_centre`). On
a fresh cjk-basic it sets 824 characters, `off_centre` 110 → 0 and
`inner_space` 1 → 0, with no new crack; run `font even` after, since a face
scaled up sets more ink. In the app, **Font › Balance the Set** does the same
off the main thread, with Cancel, and the last-change line says how many
characters it set and how many stood off their place before and after.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph measure uni53E3          # `han`: face 0.68 × 0.73 of the em, ink, inner_space, boxy
loveletter --font ~/Fonts/Han/Han.designspace font even                      # after redrawing: each changed character's share set again; a fresh cjk-basic is level already
loveletter --font ~/Fonts/Han/Han.designspace font weight-policy             # even_colour, as a font that never chose; `one-pen` draws every ideograph with the style's pen
loveletter --font ~/Fonts/Han/Han.designspace --dry-run font weight-policy one-pen   # `cleared`: the pen scales that choosing one pen would remove; `off_the_pen`: the pens that stay
loveletter --font ~/Fonts/Han/Han.designspace glyph set-pen-scale uni4E2D --scale 1.1   # one character a tenth heavier
loveletter --font ~/Fonts/Han/Han.designspace glyph set-pen-scale uni4E2D --scale 0.9 --at-most   # at most nine tenths: `font even` may lower it, never raise it
loveletter --font ~/Fonts/Han/Han.designspace --dry-run font balance 中    # where 中 belongs in its cell: `moved`, `off_before`, `off_after`
```

#### Han coverage

A Han font is judged on the text people read, not only on its template.
`font score` and `prompt` say how many of the 500, 1000 and 2500 most
frequent characters it draws and how many of each level of the 通用规范汉字表
(3500 in common use, 3000, 1605), and name the ten most frequent it lacks;
`font coverage` lists the missing ones band by band, most frequent first
(`--limit`, 100 by default), each with its code point, glyph name, rank,
level, strokes and radical, and the radicals most of a band's missing
characters share: a part that, drawn once, serves them all through `font
compose`. A font that draws the traditional forms (們 個 說) is judged on
them. The order ships with the tool: Unihan's `kHanyuPinlu` counts (现代汉语
频率词典) and `kTGH` levels, with `kRSUnicode`, `kTotalStrokes` and the
simplified and traditional forms, from Unicode 18.0 under the Unicode
License v3 (MIT-compatible; the notice travels in
`crates/loveletter-font/src/unihan.txt`, which `cargo xtask unihan <dir>`
writes again from an unpacked `Unihan.zip` and `CJKRadicals.txt`).

The lists follow what the font writes (`language` in the reply). A font
that draws kana, or targets them, is Japanese: it is judged on the kana
template's kana, the 2,136 常用漢字 (`kJoyoKanji`; 剥 counts for the list's
剝) and the 人名用漢字 (`kJinmeiyoKanji`), not on Chinese frequency. A font
that draws Hangul, or targets it, is Korean: the 2,350 syllables of KS X
1001, all 11,172 and, once it writes Han too, Korea's 1,800 교육용 기초 한자
(`kKoreanEducationHanja`). Unihan carries no Japanese or Korean frequency
and no school grade (its `kGradeLevel` is Hong Kong's primary grades, not
Japan's 教育漢字), so those kanji and hanja come fewest strokes first.

Your own list, one character per line, most frequent first (a count may
follow after a tab), stands in for the built-in ones: for one command with
`--frequency-file`, or for good with `font coverage --save-frequency`,
which keeps it in the font (one undo step; `font info` shows its name and
length) so `font score`, `prompt`, `font compose --han <n>` and the apps'
briefing judge on it too, until `--clear-frequency`. **Font › Compose
Han…** shows the list that the font is judged on and saves or forgets one that the
same way.

```sh
loveletter --font ~/Fonts/Han/Han.designspace font coverage --limit 10      # cjk-basic draws all 500 most frequent, 649 of the 1000, 821 of level 1; 娘 音 严 … missing
printf '的\t7922\n一\t3166\n国\t1260\n龘\t1\n' > ~/my-frequency.txt          # your own list, most frequent first
loveletter --font ~/Fonts/Han/Han.designspace font score --frequency-file ~/my-frequency.txt   # `frequency`: 3 of all 4; 龘 missing
loveletter --font ~/Fonts/Kana/Kana.designspace font coverage --limit 5     # Japanese: 186 of 186 kana, 0 of 2136 常用漢字; 一 乙 七 … first missing
loveletter --font ~/Fonts/Han/Han.designspace font coverage --save-frequency ~/my-frequency.txt   # kept with the font: score, prompt and the apps judge on it
loveletter --font ~/Fonts/Han/Han.designspace font info                     # `frequency_list`: my-frequency.txt, 4 characters
loveletter --font ~/Fonts/Han/Han.designspace font coverage --clear-frequency   # back to the built-in lists; one undo step
```

### Japanese kana

`kana-basic` puts Japanese kana on the same em as `cjk-basic`: every
hiragana and katakana with its small form, the voiced and semi-voiced forms
built live from the base kana and a placed ゛ or ゜ (the combining marks
carry anchors, so they attach in text too), the long vowel mark ー, 々 and
the iteration marks, and the punctuation 。、「」『』・！？… with the
ideographic space. Hiragana are drawn with the brush's kinds (a sweep
tapers, a hook flicks, a stop ends plain), katakana with square ends; the
kana face is about four fifths of the em, as kana sit smaller than kanji.
The small kana are drawn with nine tenths of the pen, so ぇ ゃ ァ keep their
white at two thirds of the size. ゛ and ゜ sit where each kana's `top` anchor
puts them, by the upper right corner of the em box, the same height over
ド as over べ, and never above the em (an alphabet's accent, by contrast,
rides on its letter's ink). The kana are drawn after a Gothic reference, so
a text recogniser tells them apart at 24 pixels (の from 0, ぬ from め, れ
from ね, セ from ヒ, タ from ク); `font legibility` with Japanese words is
the measure.
Add `cjk-basic` for the kanji (`font add-template cjk-basic`). Kana stand
on the em like Han, a font that draws them is judged on Japanese lists
([Han coverage](#han-coverage)), and Japanese is often set
[vertically](#vertical-text).

### Vertical text

Japanese runs down the page as a matter of course, Chinese sometimes. `font
vertical on` sets the font vertically too: every full-width bracket, dash,
ellipsis, long vowel mark and wave dash gets a form turned a quarter
clockwise about the centre of the em box, and the full stop and the commas
a form moved to the upper right of the cell (the Unicode vertical forms),
each a part of the glyph it stands for, so an edit to 「 draws 「.vert again
in the same change. Each is an alternate under `vert`, and the built font
carries `vhea` and `vmtx`: every glyph advances the em down the column from
the top of the em box, read off the metrics that the font has, nothing set by
hand. `render text --vertical` sets a column, top to bottom, the next
column to the left at every newline, and names where each column's axis
and top fall in the picture (`axis_px`, `top_px`); `shape --vertical`
shapes one with the built font, the forms standing in and each glyph's
`y_advance` the em. The build also carries `vhal`, which halves the column
glyph's advance down a column (`shape --vertical --features vhal`), the
vertical counterpart of `halt`. One undo step takes every form and the
metrics away, as `font vertical off` does; a second `on` changes nothing.
In the app, **Vertical** beside the preview shows the same column, in a
pane at the window's right edge.

The em grid stays the default, and a kana face can also be set
proportionally, as headlines and captions are. `font proportional on`
gives every kana and mark of punctuation on the em an advance of its own,
read off its ink by the style's sidebearing rule: on a line its `advance`
and how far the drawing moves (`shift`), down a column the same ink turned
a quarter (`height`, `rise`). Ideographs stay on the grid. The advances are
kept on the font and derived again whenever a glyph's drawing changes; the
build carries them as `palt` and, set vertically, `vpal`, off until a text
engine asks for them (`shape --features palt`, `shape --vertical --features
vpal`). `kern auto --vertical` kerns a column: every pair vertical text
sets (a kana above or below a kana, a kana beside a mark; never an
ideograph, never two marks, which `vhal` compresses), top to bottom, by the
kerning measure turned a quarter, in the proportional cells, against the
white two flat stems spaced by the rule show. The build carries the table
as `vkrn`; `vpal` and `vkrn` together set the column it was measured in,
and `vkrn` alone on the grid never brings ink nearer. `layout --vertical`
lists each glyph's cell down the column with the `vertical_kern` above it
and how many kerned pairs the column set (`vertical_pairs`), and `render
text --vertical` draws it so; their `layout_sha` reads the vertical kerns
in, so a column the kerning moved is named apart. The build writes `vkrn`
with classes where pairs share values, as a line's kerning is written. One
undo step each; `font vertical off` takes the vertical kerning with the
forms.

A column pair can be kerned by hand: `kern set <above> <below> <value>
--vertical` (a glyph name or a character; the column's vertical form stands
in), read with `kern get --vertical` and listed with `kern list
--vertical`. `kern auto --vertical` keeps it (`kept` in its reply). `kern
delete <above> <below> --vertical` hands a hand pair back to the measure,
and holds a measured pair at 0 by hand, which the measure keeps; clearing it
again hands it back. Once `kern auto --vertical` has kerned the column, the
table follows the drawings, as a line's kerning follows the shapes: an edit
that redraws a glyph a column holds (its strokes, its pen, its proportional
cell, a glyph it is drawn on) measures that glyph's pairs again in the same
change, so undo takes both back; hand pairs stay.

In the app, **Font › Vertical Text** and **Font › Proportional Advances**
are checked while the font is set so and switch it, one undo step each, as
`font vertical on|off` and `font proportional on|off` do. **Font › Auto
Kern Vertical** does what `kern auto --vertical` does, off the main thread
in the Auto Kern sheet with Cancel; it is offered only while the font is
set vertically, and its tooltip says why otherwise. The preview's
**Vertical** shows the column with its vertical kerns, and a caption under
it says how many pairs of the column they moved. **Kern › Set Pair…** has a
Vertical box: ticked, its captions say Upper and Lower, the preview draws
the pair as a column at the value being typed, and Apply is `kern set
--vertical` — one undo step, nothing re-kerned, so the sheet closes once
the pair is set.

```sh
loveletter --font ~/Fonts/Kana/Kana.designspace font vertical on                      # 7 forms: 「」『』ー turned, 。、 at the upper right; vhea and vmtx on the next build
loveletter --font ~/Fonts/Kana/Kana.designspace render text "「ー。」" --vertical --out column.png --size 64
loveletter --font ~/Fonts/Kana/Kana.designspace shape "「ー。」" --vertical           # uni300C.vert, uni30FC.vert, …, each y_advance −1000
loveletter --font ~/Fonts/Kana/Kana.designspace font proportional on                  # an advance per kana and mark: palt and vpal on the next build
loveletter --font ~/Fonts/Kana/Kana.designspace shape "あの。" --features palt         # each x_advance the glyph's own, not the em
loveletter --font ~/Fonts/Kana/Kana.designspace kern auto --vertical                  # the pairs a column sets, kerned top to bottom: vkrn
loveletter --font ~/Fonts/Kana/Kana.designspace layout "ノぴ。" --vertical             # each cell down the column, with its vertical_kern
loveletter --font ~/Fonts/Kana/Kana.designspace kern set ノ ぴ -60 --vertical          # by hand: kern auto --vertical keeps it
loveletter --font ~/Fonts/Kana/Kana.designspace kern get ノ ぴ --vertical
loveletter --font ~/Fonts/Kana/Kana.designspace kern list --vertical                  # every column pair, by_hand, and whether the table follows the drawings
loveletter --font ~/Fonts/Kana/Kana.designspace kern delete ノ ぴ --vertical           # back to the measure
loveletter --font ~/Fonts/Kana/Kana.designspace shape "ノぴ。" --vertical --features vpal,vkrn
loveletter --font ~/Fonts/Han/Han.designspace font vertical on                        # 11 forms: （）《》…— turned, 。、， at the upper right
loveletter --font ~/Fonts/Han/Han.designspace font vertical off
```

### Hangul

A Hangul syllable is its jamo, by Unicode's own arithmetic: 한 is the
initial ᄒ, the vowel ᅡ and the final ᆫ, so the 11,172 syllables need no
structure data, only the jamo. `hangul-basic` draws the 14 consonants and
10 vowels once each; the doubles (ㄲ is two ㄱ), the compound vowels (ㅘ is
ㅗ and ㅏ), the finals and their clusters (ㄳ) and the compatibility jamo
text types alone (ㅎ) are live parts of them, and so are the archaic ones
the basic block lacks: the 42 compatibility jamo of U+3165–U+318E — ㆍ
(arae-a), ㆎ (arae-ae), ㅿ, ㆁ, ㆆ, ㆀ and the rest, each drawn or built
from its parts. `font compose --hangul` composes the 2,350 syllables of KS
X 1001 that Korean text uses (`--hangul all` every one), each in one of six
layouts its vowel and final decide:
beside a vertical vowel (가, 각), above a horizontal one (고, 곡), in the
corner a mixed one leaves (과, 곽). The vowel takes the width or height its
drawing asks for, the initial what is left a pen's white away, the final
the foot of the face; each jamo is a live part drawn from its skeleton with
the syllable's pen, so a squeezed ㅇ keeps the font's weight. Where a
layout changes a jamo's shape, not just its size, a form drawn for it is
taken: `uni1100.beside` (ㄱ's leg sweeps beside ㅏ), `uni1100.beside_final`
for that layout alone, a vowel's `uni116A.final` over a final; the
template draws those for ㄱ ㅋ ㅅ ㅈ ㅊ and their doubles beside a vertical
vowel, a wide ㅎ over a level one (`uni1112.above`), and the mixed vowels
over a final, and `forms` in the reply counts what was taken. A form is a
drawing of its own: editing ㅎ reaches 하 and 한, not 호. Each syllable
remembers its jamo (`structure`), so editing ㅎ lays out every syllable
with it again in the same change, and composing again changes nothing; a
hand edit makes a syllable yours (`--redraw` composes it again). The
syllables and jamo stand on the em, set solid and never kerned, like Han;
`font legibility` reads Korean test words in `ko-KR` (Tesseract's `kor` on
Linux), and North Korean text in `ko-KP` — the same jamo, so it is the same
reading under another locale. `font compose --hangul old` composes the
old-Hangul blocks: every leading consonant of Hangul Jamo Extended-A with
every vowel of Hangul Jamo Extended-B, each a glyph named for its jamo
(old Hangul has no precomposed syllable to name it after), so ㆍ and the
other archaic letters form blocks. The 2,350 take a few seconds, all 11,172
about half a minute.

```sh
loveletter font new ~/Fonts/Korean --family Korean --template hangul-basic   # the jamo: 24 letters drawn, the rest built live from them
loveletter --font ~/Fonts/Korean font compose --hangul       # the 2,350 syllables Korean text uses, one undo step; again changes nothing
loveletter --font ~/Fonts/Korean glyph show uniD55C          # 한: ᄒ ᅡ ᆫ placed as live parts, its structure the three jamo
loveletter --font ~/Fonts/Korean render text "다람쥐 헌 쳇바퀴에 타고파" --size 32 --out korean.png
loveletter --font ~/Fonts/Korean font coverage --limit 5       # Korean: 2350 of 2350 KS X 1001 syllables, 2350 of 11172 in all
loveletter --font ~/Fonts/Korean font compose --hangul all   # every one of the 11,172  # (example)
```

### Arabic

`arabic-basic` seeds an Arabic font: the 28 letters, teh marbuta, alef
maksura, hamza on its own and on its seats (أ إ آ ؤ ئ), the tatweel, each
in every position its joining type takes: a letter that joins both ways
(ب ج س ص ط ع ف ك ل م ن ه ي) has its initial, medial and final forms
(`beh.init`, `beh.medi`, `beh.fina`) beside the isolated letter, one that
joins only the letter before it (ا د ذ ر ز و ة) its final form, hamza
none. Lam-alef (لا) is one glyph, alone and after a joining letter, and so
are lam with أ إ آ. The harakat (fatha, kasra, damma, sukun, shadda and the
three tanwin) are marks that attach to every letter's `top` or `bottom`
anchor, a vowel stacking on a shadda; a hamza or a madda placed on a
letter stands one gap (0.05 of the em) from the ink under it, over an
alef as over a lam-alef, and the hamza of إ hangs that far under the
alef. A hamza over a cup (final ئ, over the bowl of its yeh) stands
that far over the lower rim of the cup, not down in it. The
Arabic-Indic digits ٠–٩, the
decimal and thousands separators and ، ؛ ؟ ٪ come with them. Persian and
Urdu are written with it too: پ چ ژ ک گ ی, the Urdu ٹ ڈ ڑ ں ہ ھ ے (the
small tah of ٹ ڈ ڑ is the mark U+0615), and the Persian digits ۰–۹. Text
tagged `fa` or `ur` takes its own digits under `locl`: the Arabic-Indic
٤ ٥ ٦ become the Persian ۴ ۵ ۶ (Urdu keeps its ٦), and in Urdu ۴ ۶ ۷ take
the Urdu shapes. Letters that
share a body are built from it with their dots placed as parts (ب ت ث پ
ٹ and the teeth of ن ي ی; ج ح خ چ; د ذ ڈ; ر ز ژ ڑ; س ش; ص ض; ط ظ; ع غ;
ف ق; ک گ, whose head is kaf's opening form), so an edit of the body
reaches the whole family in the same change. Each form says which
sides it joins on (`glyph set-shaping`, the Shaping sheet in the apps), and
the build turns that into `init`, `medi` and `fina`, the lam-alef into
`rlig` (required, looking past a vowel on the lam), the anchors into `mark`
and `mkmk`, and each join's `entry` and `exit` into `curs`, all under
`arab`. A join is the baseline stroke itself, run a little past the edge
into the next letter: `font space` spaces only a form's open side and kerning
never touches a joined form, so nothing opens a join. `layout` and `render
text` set a line right to left with its numbers left to right, the same
glyphs in the same places as `shape` and Core Text. A line that reads both
ways (an Arabic word in a Latin sentence, a Latin name in an Arabic one) is
set as the bidirectional algorithm orders it: the line reads the way of its
first letter, each run is set in its own direction with its joining forms,
and the runs stand side by side as a text engine draws them. `font
legibility` reads Arabic test words in `ar-SA` (Tesseract's `ara` on Linux).

```sh
loveletter font new ~/Fonts/Arabic --family Arabic --template arabic-basic   # 238 glyphs: every letter in every position, Persian and Urdu too, lam-alef, harakat, digits
loveletter --font ~/Fonts/Arabic glyph derive --all
loveletter --font ~/Fonts/Arabic shape "كتاب"              # beh, alef.fina, teh.medi, kaf.init: drawn right to left
loveletter --font ~/Fonts/Arabic shape "لَا"                # fatha on lam_alef's top anchor: rlig looks past the vowel
loveletter --font ~/Fonts/Arabic layout "مدرسة ١٢٣"        # the same glyphs and places, the number left to right
loveletter --font ~/Fonts/Arabic render text "بِسْمِ اللَّهِ" --size 32 --out bismillah.png
loveletter --font ~/Fonts/Arabic glyph show teh.init        # dotlessBeh.init and twoDots, placed as parts
loveletter --font ~/Fonts/Arabic shape "پاکستان"           # Persian and Urdu letters join as the Arabic ones do
loveletter --font ~/Fonts/Arabic shape "٤٥٦" --language fa  # the Persian four, five and six (four-ar.loclFAR …)
loveletter --font ~/Fonts/Arabic font add-template latin-basic   # Latin beside the Arabic
loveletter --font ~/Fonts/Arabic layout "كتاب ١٢٣ hello"      # both ways: hello at the left, then the number, then the Arabic word drawn right to left
```

### Devanagari

`devanagari-basic` starts a Hindi and Marathi font: the 33 consonants क to
ह, Marathi's ळ, the nukta letters (क़ ख़ ग़ ज़ ड़ ढ़ फ़ य़ ऩ ऱ ऴ), the vowels अ to औ and the ऑ of
English loans, the vowel signs (ा ि ी ु ू ृ े ै ो ौ ॉ), anusvara,
candrabindu, visarga, the virama ् and the nukta ़, the digits ०–९ and the
dandas । ॥. Every letter hangs from one part, `headline`, placed across
it, so an edit of the headline (its height, its weight, a curve) reaches
every letter in the same change, and in a word the headlines meet with no
gap. थ ध भ break theirs over the left part, as the hand writes them, so
they are not read as य घ म; the letters drawn to be told apart (ख थ ध भ ह
ऋ ए इ न च र and १ ४ ५ ७) read as themselves alone and in words through
`font legibility`. A consonant before another takes its half
form (`ka.half`, the letter without its stem), and क्ष ज्ञ त्र श्र द्य द्ध
are conjuncts of their own; र before a consonant becomes the reph over the
base (`ra.reph`), and after one the rakar under it (`ra.below`). Each form
says what it is (`glyph set-reordering`, the Reordering sheet in the apps),
and a nukta letter's code point says what it is made of, so the build
writes `nukt`, `akhn`, `rphf`, `blwf` and `half` from the glyphs, the
anchors into `abvm` and `blwm`, all under both `dev2` and `deva`. The
i-matra ि is typed after its consonant and drawn before it, its hook
reaching over to the consonant's stem: glyphs named after it
(`i_matra.long`, `i_matra.wide` …) are the same sign drawn to reach
further, and before each consonant, or a half form and its consonant, the
build picks the one whose hook lands nearest the consonant's `top` anchor
(`pres`), so redrawing a letter picks again. `layout` and `render text`
reorder a cluster as HarfBuzz and Core Text do, with the same glyphs in the
same places; `font legibility` reads Hindi test words in `hi-IN`
(Tesseract's `hin` on Linux). Text tagged Marathi (`mr`) takes Marathi's
own ल and श (`la.loclMAR`, `sha.loclMAR`, the left part of each hung from
the headline), under `locl` for `dev2` and `deva`; inside a cluster the
Marathi form still makes its letter's half form and conjuncts (ल्या, श्र),
as Marathi type draws them, and the i-matra before it reaches its own neck.

```sh
loveletter font new ~/Fonts/Hindi --family Hindi --template devanagari-basic   # every letter, sign, half form and the common conjuncts, on one headline
loveletter --font ~/Fonts/Hindi glyph derive --all
loveletter --font ~/Fonts/Hindi shape "हिंदी"              # the i-matra first, in the reach that lands on ha's stem
loveletter --font ~/Fonts/Hindi shape "कर्म"               # ka, ma, then the reph on ma's top
loveletter --font ~/Fonts/Hindi layout "क्षत्रिय प्रेम"        # two conjuncts, the rakar under pa: the same glyphs and places
loveletter --font ~/Fonts/Hindi render text "नमस्ते हिंदी" --size 32 --out namaste.png
loveletter --font ~/Fonts/Hindi glyph show headline        # the part every letter hangs from; edit it once for all
loveletter --font ~/Fonts/Hindi shape "शाळा" --language mr  # sha.loclMAR, aa_matra, lla, aa_matra: the Marathi श
```

### Bengali and the other Indic scripts

The other Indic scripts ride the same joining and mark machinery as
Devanagari, each a drawing pass of its own: `bengali-basic`,
`gurmukhi-basic`, `gujarati-basic`, `tamil-basic`, `telugu-basic`,
`kannada-basic` and `malayalam-basic`. Each seeds the script's whole
consonant set, its independent vowels, its vowel signs, its virama and its
digits, and the common conjunct forms: Gujarati takes the stem off the first
consonant of a cluster (`ka.half`). Bengali and Malayalam write that
consonant whole with the sign that joins it (্, ്), and so does Gujarati for a
letter without a stem, so a cluster without a drawing of its own is still
spelled in full. Bengali hangs the ya-phala after a consonant, and Malayalam
draws its commonest doubles (ന്ന, ത്ത, മ്മ, ട്ട) as one shape. Bengali and
Gujarati raise the reph and hang the rakar, Gurmukhi writes the three subscripts ਹ
ਰ ਵ, Telugu and Kannada write the second consonant of a cluster below it
as a vattu, and Tamil writes the visible pulli instead of forming
conjuncts at all. Each script's vowel signs sit where its own hand puts
them: ি ে ৈ, િ and ਿ before their consonant, Tamil and Malayalam ெ േ ൈ
before theirs with ி ീ and ി ീ after, and Telugu and Kannada signs drawn
back over the consonant. The build writes the same `nukt`, `akhn`, `rphf`,
`blwf` and `half` lookups off the glyphs, each under its script's own tag
and the new Indic specification beside it (`bng2`, `gur2`, `gjr2`, `tml2`,
`tel2`, `knd2`, `mlm2`), and `layout` reorders a cluster as HarfBuzz does,
with the same glyphs in the same places. A two-part vowel sign (Bengali ো
ৌ, Tamil ொ ோ ௌ, Malayalam ൊ ോ, Kannada ೊ) is set as its parts when the
font draws them, as a text engine sets it: the engine takes the sign apart
before it shapes the cluster, so the first part stands before the consonant
where its script puts it, and the font's own drawing of the whole sign is
never reached. All seven are drawn: each letter
follows its shape in the shipping faces of its script, in the Sea of Love
manner, and `font likeness` against Kohinoor Bangla, Tamil Sangam MN,
Kohinoor Gujarati, Kohinoor Telugu, Kannada Sangam MN, Malayalam Sangam MN
and Gurmukhi Sangam MN puts the median letter above 0.6.

```sh
loveletter font new ~/Fonts/Bengali --family Bengali --template bengali-basic   # the consonants, the vowel signs and ক্ষ
loveletter --font ~/Fonts/Bengali glyph derive --all
loveletter --font ~/Fonts/Bengali layout "ক্ষমা প্রেম"      # the conjunct and the rakar, the e-matra before its consonant
loveletter font new ~/Fonts/Gurmukhi --family Gurmukhi --template gurmukhi-basic
loveletter --font ~/Fonts/Gurmukhi shape "ਪ੍ਰੇਮ"           # pa, the subscript ra, the e-matra, ma
loveletter font new ~/Fonts/Tamil --family Tamil --template tamil-basic
loveletter --font ~/Fonts/Tamil layout "தமிழ்"              # the i-matra before its consonant, the pulli over ழ
loveletter font new ~/Fonts/Telugu --family Telugu --template telugu-basic
loveletter --font ~/Fonts/Telugu layout "క్ష తెలుగు"          # the vattu under ష, the vowel signs drawn back
loveletter font new ~/Fonts/Malayalam --family Malayalam --template malayalam-basic
loveletter --font ~/Fonts/Malayalam layout "കേരളം"          # the ee-matra first, the anusvara last
```

### Thai

`thai-basic` seeds a Thai font in the Sea of Love face's style: the 44
consonants with ฤ ฦ, the vowels written before their consonant (เ แ โ ใ
ไ) and after it (ะ า ำ ๅ), the vowels and signs above and below, the four
tone marks, the Thai digits ๐–๙, ฯ ๆ ๏ ๚ ๛ and ฿. The letters are looped,
as a Thai text face draws them: a loop is drawn a little lighter than the
pen, so that its counter stays open at a reading size.

A mark attaches by its anchor. Every consonant has a `top` and a `bottom`
anchor on its right stem, so the marks line up with it, as Thai type sets
them:

- A vowel above sits on the consonant, and a tone mark stacks on the vowel's
  own `top`. A tone mark with no vowel under it sits where the vowel would.
- Over ป ฝ ฟ ฬ, the `top` anchor stands left of the ascender, so the marks
  keep clear of it.
- Under ฎ ฏ, the `bottom` anchor stands below the tail.
- ญ and ฐ end in a tail under the line. Before a vowel below them (ุ ู ฺ),
  text takes their short forms, `yo_ying.short` and `tho_than.short`, drawn
  without the tail. A glyph named for a letter with `.short` added is that
  letter's short form, and the build writes the rule as `ccmp`.
- ำ is set as ํ over the consonant and า after it, as a text engine sets it.

```sh
loveletter font new ~/Fonts/Thai --family Thai --template thai-basic   # a Thai font: every letter, mark and digit
loveletter --font ~/Fonts/Thai/Thai.designspace shape "ญุ"              # yo_ying.short and sara_u
```

### Regional forms

One code point, several drawings: the Japanese 直, 骨 or 海 is not the
Simplified Chinese one, and Traditional Chinese and Korean differ again. The
glyph the code point maps to is the default (a Simplified design draws the
bases); another glyph is made a locale's form of it with `glyph
set-locale-form`, and text tagged with that locale takes it: `locl` in the
built font, registered under the characters' script (`hani`, where HarfBuzz
looks) and under the language's own where a text engine files the language
itself (Core Text looks Japanese up under `kana` and Korean under `hang`),
and the same in `layout`, `shape` and `render text --language`, as in the
apps' preview. A locale is a BCP 47 tag (`ja`, `zh-Hant`, `zh-HK`, `ko`,
`zh-Hans`, `bg`, `tr`…) or its OpenType tag (`JAN`, `ZHT`…); `font locales`
lists every one and counts the forms that the font has, and `glyph show` says what
a glyph is the form of and which forms a base has. `cjk-basic` brings the
Japanese forms of the 12 characters of its set that Japan draws apart from
the Simplified Chinese bases, each named after its base with `.ja`: 冫 with a
short, flat tick (and 次 built on it), 角 and 解 with the middle stroke
stopping on the lower bar, 今 and 念 with a bar for the dot, 令 with the bar
and 卩, 器 with 大 where China has 犬, 房 with 戸's bar on top, 直 with a
stroke of its own down the left of 目 and under it (China runs 目's own side
down to the bottom bar), 骨 with the inner corner of its top box turned from
the middle to the right (China's starts at the left wall), and 曜 with 羽
drawn as two ヨ (China keeps the dot and the rising tick). In the apps, Make
Alternate… with Language forms and the locale makes the same change, a form's
grid cell is badged with its locale and a base's with the locales it has forms
for, and the preview's Language popup sets the text in one.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph show uni76F4.ja   # the Japanese 直 cjk-basic draws: `alternate` says it is uni76F4's form for JAN
loveletter --font ~/Fonts/Han/Han.designspace shape 直 --language ja   # uni76F4.ja; without --language, uni76F4
loveletter --font ~/Fonts/Han/Han.designspace glyph set-locale-form uni76F4.ja --remove   # a glyph of its own again: Japanese text takes uni76F4 too
loveletter --font ~/Fonts/Han/Han.designspace glyph set-locale-form uni76F4.ja --of uni76F4 --locale ja   # and the Japanese form once more
loveletter --font ~/Fonts/Han/Han.designspace font locales   # ja: the template's 12 forms, and every locale a form can be for
loveletter --font ~/Fonts/Han/Han.designspace shape 角今骨曜 --language ja   # uni89D2.ja uni4ECA.ja uni9AA8.ja uni66DC.ja, the forms cjk-basic brings
loveletter font new ~/Fonts/Srpski --family Srpski --template cyrillic-basic
loveletter --font ~/Fonts/Srpski/Srpski.designspace shape б --language sr   # be-cy.loclSRB, the Serbian б the template draws; mk takes the Macedonian one
loveletter font new ~/Fonts/Pisanka --family Pisanka --template cyrillic-cursive
loveletter --font ~/Fonts/Pisanka/Pisanka.designspace shape тата --language sr   # т as m̄ (te-cy.loclSRB), still joined to its а
```

### Coding fonts and terminals

```sh
loveletter font new ~/Fonts/Code --family Code --monospace 600
export LOVELETTER_FONT=~/Fonts/Code/Code.designspace
loveletter glyph derive --all
loveletter font add-code-ligatures                     # -> != >= === <!-- and arrows of any length, one cell per character
loveletter glyph new return.kw --ligature-of r,e,t,u,r,n --whole-word   # a keyword ligature: the word `return` as one drawing
loveletter glyph set-pen-scale return.kw --scale 1.25  # drawn heavier than the text around it
loveletter font add-template terminal                  # box drawing, blocks, braille, Powerline, generated from the cell
loveletter font hint check --glyphs H,o                # the stems and zones the hints are written from
loveletter font build --out Code.ttf --check
```

In a monospace font `glyph set-sidebearings` moves a glyph within its cell.
One side is enough (`--left 40`): the other side follows from the cell. Two
sides that keep the advance the cell's are taken, and any other two are
refused with the right side that goes with the left one asked for. `glyph new
--code-ligature-of` adds one coding ligature across its cells; `font
set-monospace` (**Font › Monospace…**) puts a font onto one advance later,
or `--off` lets the advances vary again.

`font set-monospace` fits only the glyphs that do not stand on the cell yet.
A glyph stands on the cell when its advance is the cell and its ink is no
wider than the cell. The command leaves such a glyph exactly as it is, so a
width that you gave a letter with `glyph transform --scale-x` stays. Run at
the width that the font already has, the command narrows only the glyphs
whose ink is wider than the cell, and its reply names them. A second run
names none.

- A glyph with another advance takes the cell, and its drawing stays
  centred as it was.
- Ink that is wider than the cell narrows to the cell less one pen width.
- A coding ligature, a piece of a run, a ligature of a word and a terminal
  symbol span their cells by design. The command never narrows one into a
  single cell. When the width of the cell changes, each of them follows it:
  loveletter draws again the ones that it drew, and widens a drawing of
  your own with its cells.

`font add-template` in a monospace font puts each glyph that it adds on the
cell in the same way, in the same undo step. Ж, which the Cyrillic template
draws 906 units wide, enters a font of 600 with its ink inside the cell. A
letter that is built on another (Җ on Ж, Ө on О) is fitted with it, and its
own stroke goes along. The glyphs that the font already had are not read.

A keyword ligature is a ligature of a word (`--whole-word`) in a monospace
font. It forms only where the word stands as a word: in `return x`,
`(return)` and `return;`, at the start and at the end of a line. It does not
form inside a name: `returned`, `xreturn`, `return2` and `return_value` keep
their letters, because a letter, a digit and the underscore are characters
of a name in code.

A keyword ligature keeps the grid, as a coding ligature does. Its glyph
advances one cell and holds the drawing of the whole word, and an empty
`ligature_spacer` takes the cell of each further letter. So the cursor, a
selection and the columns of a table still see one cell per character.
`layout` and `shape` list the same glyphs for a line.

Nobody chooses how the ligature ships: the font decides.

- In a proportional font the same ligature is one glyph as wide as its
  letters, and the underscore does not count as a character of a word.
- `font set-monospace --advance <width>` puts every ligature of a word on
  the grid and adds the spacer when the font has none.
- `font set-monospace --off` makes each one a wide glyph again.

A font from an older build holds each such ligature at the advance of all
its letters. `check` reports an `advance_mismatch` for it and names the fix,
`font set-monospace --advance <width>` with the font's own width. That one
command moves only the advances: the drawings and their pen scales stay.

## Handwriting: joined script

```sh
loveletter font new ~/Fonts/Hand --family Hand --template latin-cursive   # letters drawn to join; joining is on
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font add-template cyrillic-cursive          # Russian school hand, joined the same way
loveletter font set-style --pen '{"shape":"pointed","width":80,"hairline":0.3,"shade":0.5}'
loveletter font join check --top 5 --no-legibility     # the worst-joined pairs first, each with its fix
loveletter font join connect n o                       # lengthen n's exit into o's bowl, re-scored to confirm
loveletter font join mark o k bad                      # teach the measure your eye
loveletter font join mark n i good
loveletter font join learn                             # bad pairs now score worse than good ones
loveletter font join on --no-legibility                # draw the forms again (an older Loveletter's are stale until you do); forms you edited by hand are kept
loveletter glyph context n --with o_e --out ne.png     # n between o and e, joins and all
loveletter glyph join T on                             # a capital joins the next letter; auto lets its shape decide
loveletter font variants on                            # repeated letters take different forms
loveletter font variants on --repeat-only              # or vary only a doubled letter (ll, mm, бб); the rest keep one form
loveletter font legibility                             # test words read back by the text recogniser  # (example)
loveletter font build --out Hand.ttf --check
```

Every letter starts and ends at the same join points (`font join style`) at
one of three heights — the low plug near the baseline, a middle one, and the
high one under the x-height — so neighbours simply overlap: the joins are
part of the letters, not drawn between them. A letter joins at the height
its own drawing starts and ends at: a font keeps a middle height only where
its letters are drawn to one, or where it is set with `font join style
--mid`; a font whose letters all leave low or high (as most do) keeps none,
and joins on the low and the high height alone. A letter entered at the
middle is met where its lead-in climbs through that height, or on its stem
where the lead-in crosses the stem first. Spacing a letter stretches
its entry and exit to the new edges,
and a pair that still joins badly gets a generated alternate. `font join on`
is safe to run again, and idempotent: on a font already joined the way it
would join it, it changes nothing and adds no undo step. Every form
remembers what it was drawn from (`joins_drawn_from` in `glyph show`: its
letter's drawing then, the joins as a whole — engine, join style, pen,
lines, the letters that join — and the tuning the letter got, its ways and
its alternates), so on
a font already joined `font join on` reads and tunes every letter again, as
a whole run does, and draws only the forms that would come out
differently: those of the letters drawn again since their forms were, of
the letters whose ways moved against them, and of the capitals, judged
against the letters after them again. After one letter's edit the run
costs that letter and its neighbours, not the font, and leaves the font as
a whole run would, form for form. The reply says which letters' forms
changed (`redrawn`) and how many stand (`unchanged`), and names the joined
forms it added or replaced (`forms`) apart from the variants drawn from
them (`variants`, where natural variation is on), each counted in `counts`;
with nothing to draw it applies nothing, writes nothing and records
nothing, and says so. A capital left apart carries the same record (its
own drawing, and the joins it was judged against), so a run judges a
capital again only once it is drawn again, a letter's forms are, or the
font gains one. A change to the joins as a whole (the join style, the pen,
the lines, a letter set apart with `glyph join <name> off` or deleted,
`font join learn`, an older engine's forms, or `--redraw`) draws every form
again, tuned together, because each letter is tuned against the others.

A change to the pen, the lines or the join style (`font set-style`, `font
set-script-style`, `font set-metrics`, `font join style`) decides again
which letters join, in the same undo step. loveletter makes the run that
`font join on --no-legibility` makes, on the font as the change leaves it:

- a capital that no longer meets the next letter in ink loses its leaving
  form;
- a capital that meets it now gets one;
- every form is drawn again, tuned together, and a form that you edited by
  hand is kept.

So the joined forms do not depend on the pens that the font had before, and
a `font join on --no-legibility` after the change has nothing to draw.
One `undo` gives back every form as it was. The change does not read the
capitals in words, because a reading takes much longer than the change. A
capital that a reading set apart stays apart through the change, and the
next `font join on` reads the capitals under the new pen.

`glyph derive --all`
(and `glyph derive` with several letters) draws the forms of the letters that
it accepts once, together. loveletter tunes each of these letters against
the other letters' forms as they stand at that moment, so the forms of a
letter do not depend on its place in the font. It then draws the variants
of those letters and forms once. The next `font join on` tunes the letters
with the whole. `font join on --glyph <name>`
draws one letter's forms again alone, whatever its state, tuned against
the other letters' forms as they stand — narrower than a run over the
font, which tunes the others against it too: the next `font join on`
tunes the letter with the whole, and leaves its forms as they are when
that tuning is the same; a name that is not a letter that joins is refused
with the letters that do (`font join readiness`, `glyph list`). The build
attaches a letter's exit only to an entry at the same level — low, middle
or high, a third of the x-height each (`curs` holds one lookup per level) —
and sets every anchor on its level's height, so an exit a few units off its
plug (exit ink drawn a little high, an anchor moved by hand) still joins
and lifts nothing, and a reader who switches
contextual alternates off (`calt`, in an app's typography panel or with CSS
`font-feature-settings`) gets the plain letters side by side on the
baseline, never lifted to meet a high exit. An entry whose ink would stop
short of its plug (a pointed pen's hairline, cut flat, loses its tip) is
rounded where the form is drawn, as a flat-cut exit is, so the letter
before meets ink. A word's first letter starts
without the lead-in it is drawn with: `font join on` gives each letter
drawn with one a form without it, and `calt` picks that form wherever no
letter comes into it (after a space, punctuation or a capital that stands
apart). A word's last letter ends where the pen lifts, without its way out,
and a word of one letter takes a form with neither (`o.join_alone`). Where
the drawing alone cannot tell a join from the letter (s's tail along the
baseline), `glyph set-role <letter> --stroke <id> --role join` says the
stroke only joins: it goes where a word starts or ends. The pointed pen
swells on downstrokes and thins to a hairline going up; `"speed"` on any pen
thins fast straight strokes the way a quick hand does. `glyph plugs` says
where a letter plugs into its neighbours, and `glyph plug` puts an end on
one, as the editor snaps it. Where a pair meets only tangentially — the exit
converges to a hairline exactly at the contact, so the ink barely touches —
`font join connect <left> <right>` lengthens the left letter's exit reach by
half a pen so its ink overlaps the next letter's bowl mid-thickness, rounds
a flat-cut exit terminal whose upstroke ink was being dropped, and re-scores
the pair with `font join check` to confirm. A pair that reads broken
because the leaving letter's exit is cut (`butt` or flat) and its ink
stops short of the exit — on an upstroke the pen thins there and a cut end
loses the thin tip — is named so by `font join check`, with the stroke and
the round exit terminal that keeps the ink. The reach is a join parameter
kept apart from the letter's shape, so connecting a pair never means
redrawing a glyph, and the touch-up survives `font join on`: a run puts
the reach on the exit once, however often the font is joined again, and
a reach set anew replaces the old one rather than adding to it. Beside the
pairs, `font join check` lists `drawing_faults`: a letter whose lead-in ends
inside its own counter, where the join into it shows, and a letter whose
last stroke runs past the right edge further than the join reaches — in a
word the join replaces that tail, as the forms are drawn, but the letter
alone shows it — each with the fix `glyph review` gives. A letter built on
another joins as that letter does and keeps whatever is placed on it: the
accent of `é`, the bar across the stem of `ħ` and `ŧ`, the middle dot of
`ŀ`.

The joined forms are drawn from the letters, and they know their age.
`font join on` records the join engine's version with them (`joins.engine`
in `font info`; `version` reports this build's as `join_engine`), and a
font whose forms an older Loveletter drew — or that has no record — has
stale joins: the forms in the font and the `calt` code this build writes
for them may no longer agree. `font info` says so (`joins.state` is
`stale`, with why and `next_step`), `font join check` and `font join
readiness` carry the same `joins`, and the apps say it beside the glyph
counts and in the Join Check summary. Nothing is drawn again on open: a
whole-font run takes a while on a large font and would change your font
without asking, so the step is yours — `font join on`, or **Font › Join
Letters**, which on a stale font asks whether to draw the forms again or
set the letters apart instead of silently doing the latter. A font joined
as this build would join it is still left alone, with no undo step. With
`LOVELETTER_TIMING` set, `font join on` (and every other command) prints
how long each of its blocks took to stderr, so a slow run can be measured
rather than guessed at; so do the apps, for the steps of a Join Letters
press, Pen Advice and Rebuild opening, and each redraw of the window.
With `LOVELETTER_TIMING_LOG=<file>` set, every command adds one line to
that file: the seconds that it took, a tab, and its arguments. A command
that takes its font from `LOVELETTER_FONT` adds a tab and that font. A test
or a script that runs many commands can then be read for the slow ones.

A form you edited by hand after it was drawn (its strokes, a segment's
curve, its shapes, its outline or its pen; `glyph show` marks it
`join_form_by_hand`, with the drawing of its letter at the time) is yours
from then on. Drawing the letter, the lines or the pen again leaves it as
it is; `font join on` keeps it while its letter is drawn as it was when you
edited it (`kept_by_hand`, with the next step), draws it again once the
letter was drawn again since (`redrawn_stale`: the fix was against a letter
the font no longer has), and draws it again whatever its letter with
`--redraw`; `--dry-run` lists both. `font join off` takes every form out,
yours too, as it says. The apps' Join Letters says how many forms were kept
as drawn by hand, and on a joined font with such forms it asks before
setting the letters apart: **Draw Again** is `font join on --redraw`, every
form drawn again, yours too; **Set Apart** is `font join off`; a font with
no form of yours is not asked. Where the joins are stale as well, the one
stale question offers **Draw Yours Too** beside Draw Again, which keeps
them. A tail that only joins is better said than drawn: `glyph
set-role <letter> --stroke <id> --role join` tells the engine, so the form
needs no fixing by hand.

The join measure learns from what you do, not only from the thumbs. A
correction is a judgement: kerning a joined pair by hand (`kern set`, the
Kern sheet), setting a letter apart (`glyph join T off`, a capital the
engine joined too) or redrawing a joined form by hand (`T.join_out` in the
editor, `glyph set-skeleton T.join_out`) marks each pair it corrected bad as
it stood, with what the measure read off it then, so the mark teaches even
once the pair is gone; undoing the correction withdraws its mark and leaves
the font as it was. Undoing what the engine drew is a judgement too:
undoing a letter's joining judges the joins it had, and undoing a letter's
forms drawn again (`font join on --glyph T`) judges the pairs as it drew
them. A redraw of a
letter, a letter's spacing, a letter joined anew or a joining run judge
nothing. Every mark carries
who made it: `cli`, `gui-macos`, `gui-gtk` and `gui-windows` are your own
hands, and an
agent that named itself (`--actor claude`) is kept apart, its marks counted
and shown (`font join marks`, `font join check`, the Join Check sheet) but
never learned from, and never replacing yours. `font join learn` says how
many marks it read by hand and from corrections, and from whom.

In the app, **Font › Join Check…** lists every pair worst first, with how
legibly the platform's text recogniser reads it, and after the pairs the
letters whose own drawing the joins show up (`drawing_faults`); thumbs up or
down teach the measure your eye. The link button on a pair's row connects it
as `font join connect` does, and the status line gives its score before and
after. The editor shows a letter between its neighbours (**View ›
Show Neighbours**), joins live, and snaps stroke ends to the join points.
On Windows the sheet opens at once and scores the pairs in the background.
A progress ring shows until the scores arrive, and closing the sheet stops
the scoring. The list is one stop of Tab, and the arrow keys move between
its rows. Enter opens the letter at fault. A row's context menu (Shift+F10,
the Menu key or a right-click) holds Connect, Looks good and Looks bad.

### Joining a print hand: readiness first, then convert

Joins written onto a print hand afterwards read as added on: its letters end
on stems that run down into the baseline, on rings with no end, on hooks that
turn away, and every join grows a tail to reach them. A hand drawn to join
ends where the join begins. So decide "joined" at the start: score the font
before joining, and convert it if it is not ready.

```sh
loveletter font new ~/Fonts/Print --family Print --template latin-basic
export LOVELETTER_FONT=~/Fonts/Print/Print.designspace
loveletter glyph derive --all
loveletter font join readiness                         # 5% of the letter ends plug in: n ends moving down, o is a closed ring…
loveletter font join convert                           # redraw the letters from the cursive skeletons, with this font's lines, widths and pen
loveletter font join readiness                         # now they plug in
loveletter font join on                                # join; capitals are read in words where a text recogniser is here
loveletter font join on --no-legibility                # by ink contact and join score alone
```

`font join readiness` reads every lowercase letter at both ends: an end plugs
in when it sits near a join height at its edge, running the way the join
runs. It replies with the share of ends that plug in, how far the joins would
have to reach, a prediction (clean, tails, or retrofit) and, for every end
that does not plug in, why. `font join convert` redraws the letters from the
`latin-cursive` and `cyrillic-cursive` skeletons carried onto the font's own
lines, as wide as its letters run, with its pen and slant, as one undo step;
a letter you drew by hand stays unless `--redraw`. In the apps, **Font › Join
Letters** shows the same score first, with **Convert to Cursive** beside
**Join**.

`font join on` refuses a font whose letters are not drawn to join. Upright
print letters end on stems and serifs, and a join added there runs through
the letter: in one such font, "mid" read as "miel". The command measures the
font as `font join readiness` does. When fewer than half of the letter ends
plug in, it draws nothing and saves nothing, with or without `--dry-run`. The
error says how many ends plug in (`only 6 of the 64 ends of the 32 lowercase
letters plug into a join`), and keeps the numbers in `details`. Its hint is
the next step: `font join convert`, or a font started from a cursive template
(`latin-cursive`, `cyrillic-cursive`). A font of a script that has no cursive
template (Greek) gets another hint, because `font join convert` would keep
its letters as they are: draw the strokes that lead in and out yourself.

`font join on --force` joins the letters as they are. A font that already
joins is never refused, so `--force` is needed only the first time. In the
apps, **Join** in the readiness dialog joins as `--force` does: the dialog has
shown the same score, and offers **Convert to Cursive** first.

Capitals are judged by legibility as well as by ink. A joined О once made
"Олег" read as "Ouer", and a joined Г made "Глеб" read as "Плеб". Where a
text recogniser is here, `font join on` sets each capital that would join in
a name and a frequent word, has them read (one reader at a time), and a
capital whose join makes a word misread while it reads right apart stands
apart, with the misreading as its reason in `skipped` (`joined, Глеб read as
Плеб`) and on the apps' last-change line. The readings are kept by the
glyphs they show, so joining again reads nothing it has read. Without a
reader the capitals join as before, and the reply says so; `glyph join Г on`
joins one anyway.

### Which pen: advice read off the loops and joins

The pen decides how a joined hand reads: a broad nib whose thick axis lies
along the joins draws them as hairlines, and a pen too heavy for the loops
fills them in. `font pen advice` reads both off the font's own letters and
tries better pens on a copy:

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter glyph derive --all                          # accept the template's letters: they follow the font's pen
loveletter font set-style --pen '{"shape":"ellipse","width":110,"contrast":0.85,"angle_deg":50}'
loveletter font pen advice                             # what this pen does to the loops and joins, and better pens
```

The reply counts the loops that close up (drawn with round pens from a
hairline up to find the loops the skeletons make, then with the pen: less
than 15% of their white left, or nowhere wider than 0.032 of the em), the
joins drawn edge-on (the ink across each entry and exit, square to the way
it travels, under 0.3 of the pen) and the letters whose hairlines fall under
15% of their stems, each in words with the glyphs. Then come the pens worth
trying (a pointed nib, the nib turned so no join runs along it, half the
contrast, narrower, round), each drawn on a copy and measured side by side,
best first: fewest problems, then the smallest change, each with the `font
set-style --pen …` line that sets it. On the latin-cursive hand that nib
draws 56 of its 169 joins as hairlines (down to under a unit across); a
pointed nib of the same width leaves 5, at the price of 4 tight loops.
Nothing changes until you run one; undo takes it back. **Font › Pen
Advice…**, and the button beside the editor's pen, show the same and apply
the chosen pen as one undo step. The reading and the write run in the
background, on cores of their own, so the window keeps answering and its
own edits meanwhile do not wait behind them; **Close** while it reads calls
the reading off. `font pen advice` keeps what it read beside the font's
history (`.loveletter/pen-readings.json`), each glyph under each pen by a
stamp of what it was drawn from. The next advice reads again only the
glyphs that changed since, and advises what a reading of every glyph
advises: after one edit to the hand above, it answers in about a second
instead of sixteen.

## Drawing

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace   # a proportional font: a double o or a ligature is wider than one cell
loveletter font mark set drop --shape '{"kind":"drop","r":40,"apex":2.2}'   # an exact shape, defined once
loveletter glyph place-mark i drop --at 99,640         # placed by reference, on the stem: change the mark, every use follows
loveletter font link-lookalikes                        # Cyrillic о, Greek Α… follow their Latin letter; drawn their own way stay
loveletter glyph new o.double --advance 1200
loveletter glyph add-part o.double o --at 600,0        # a glyph as a part of another; glyph detach makes it its own strokes
loveletter glyph new o.triple --advance 1800
loveletter glyph add-part o.triple o.double --at 0,0
loveletter glyph delete o.double --with-dependents     # alone it is refused, naming o.triple; --detach keeps o.triple drawn as it stands
loveletter glyph aperture c e --by 0.05                # open (or close, negative) a mouth, in x-heights
loveletter glyph transform a --scale-x 0.9             # a tenth narrower, both sidebearings kept, in every style
loveletter glyph flourish B                            # a canopy: a stroke that curls at the left of B and sweeps over the letters after it; --remove takes it off
loveletter glyph set-apex A --kind pointed             # A's apex drawn out to a point whatever the style's apex rule; --kind style follows the rule again
loveletter font add-ligatures --compose f              # fi fl ff ffi ffl … built from the font's own letters, each whole (the i keeps its dot); --compose b makes b_b, the doubled letter
loveletter glyph compose-from-letter o.barred --from o --add-bar   # o with a crossbar added, built from the font's own o (--mirror b→d, --open-bowl o→c, --close-bowl c→o, --lengthen-tail)
loveletter glyph set-unicodes o.barred --unicode U+0275            # ɵ — the barred o it stands for, so the font still passes check
loveletter glyph new o_k --advance 900
loveletter glyph set-ligature o_k --of o,k --whole-word    # only where "ok" stands as a word
loveletter glyph new s_s --ligature-of s,s             # the letters side by side, each whole; it follows them until you edit it
loveletter glyph redraw-ligature --all                 # ligatures that fell behind their letters (glyph review: ligature_stale) drawn from them again
loveletter kern set o v -40                            # kept by the next kern auto
loveletter font distance --against /System/Library/Fonts/Helvetica.ttc   # how far from a reference, with a lever per axis  # (macOS)
loveletter render text "Hamburgefonstiv" --out compare.png --against /System/Library/Fonts/Helvetica.ttc   # the reference line is set by its own tables, marks and forms as its engine sets them  # (macOS)
loveletter render text "The quick brown fox jumps over the lazy dog" --size 16 --width 120 --out para.png   # 16 px text wrapped at 120 px
```

A code point is written as the character itself, as `U+0275` (or `0x275`),
or as its four to six hex digits alone, `0275`, as a chart prints it.

`render text --before 2` sets the same line as the font stood two changes
ago under the line as it is now, each captioned, and replies both lines'
widths: a change is judged beside what it replaced, with nothing written
to the font. `--against` sets a built font on that second line instead.
`render rows` sets the text in as many rows as you name: styles, earlier
states and other fonts (see [The same text in several
fonts](#the-same-text-in-several-fonts)).
A `flat` end given without an `angle_deg` cuts level, and the roles a
stroke can take are listed under `glyph set-skeleton` in `loveletter
schema`. A flat cut that would run within 30 degrees of its stroke would
leave a spike, so loveletter cuts such an end square across the stroke.
Where the stroke itself carries the `flat` end, loveletter then cuts the
end by that line too: a bowl that hangs under a headline stays under the
line from which it hangs.

A skeleton is set whole (`glyph set-skeleton`: each stroke an `id`, a
`role` and an SVG `skeleton`, with a `start` and an `end` where the stroke
ends its own way) or a piece at a time, as the
editor does it: `glyph add-stroke`, `glyph delete-stroke`, `glyph
add-point`, `glyph delete-point`, `glyph curve`. `glyph move-handle`
moves one point by a distance, as a drag in the editor does (`--alone`
leaves the control points beside it in place). `glyph set-role` says what
a stroke is, `glyph set-end` how one end is drawn, `glyph set-apex` how the
glyph's apexes are drawn (`round`, `flat`, `pointed`, `pen` for as the pen
draws them, or `style` to follow the style's `apex` rule again; kept in
this style, the skeleton untouched), and `glyph set-pen`, `glyph
set-pen-scale` and `glyph clear-pen` give a glyph a pen of its own or a
share of the font's.

A font with a serif rule (`serifs` in `font set-style --rules`) gives each
stroke end the terminal that the rule names for its kind: `foot`, `head`,
`arm` or `curved`. `glyph show` lists the ends under `terminals`, each with
its kind and with what decided it.

- An end that lies on ink is `joined`, and takes no serif and no ball. The
  ink is another stroke, or the end's own stroke further along: the bowl of
  б, 6 and 9 closes on its own stem.
- A stroke that crosses a closed bowl and stops in its counter (the tail of
  Q) takes none at its inner end.
- A stroke that ends on a stem, beside the stem's tip, leaves the tip to
  the rule. The stem of an a or a d that stands on the baseline keeps its
  foot serif, though the bowl closes on the stem just above it.
- `glyph set-end <glyph> --stroke <id> --at end --kind bare` keeps one end
  without a serif, whatever the rule gives its kind: the diagonal leg of k,
  x and R, or of К, Х, Ж and Я. Loveletter draws a bare end as a butt, and
  cuts it level where it stands on a line. A `butt` or a level cut does not
  do this: the rule still decides such an end. The editor's **End:** menu
  lists it as **Bare (no serif)**. A font that holds a bare end is written
  in format 31, which an older build refuses to open.

`glyph transform` scales a glyph's drawing across (`--scale-x`) and up
(`--scale-y`). The scale applies to the skeleton of its strokes, its parts
and its anchors. The shapes and marks that it places move with the drawing
and keep their size, as the pen keeps its width. A baked glyph's outline is
scaled itself. `--about left`, the default, scales about the left edge of
the ink on the baseline. `--about centre` scales about the middle of the
ink, so a sign stays centred on its line. Both sidebearings stay: the
advance changes by as much as the width of the ink. (In a monospace font the
advance is the cell, so the ink keeps its centre instead.)

In a family, each style whose strokes follow the family scales its own
drawing, drawn with its own pen. So each style keeps its own sidebearings,
and its advance changes by its own amount. A style that draws the glyph its
own way keeps it, and the reply's `next_step` names the command that scales
it there. The reply's `transformed` gives the advance and the width of the
ink before and after, and the sidebearings that stayed. The change is one
undo step in every style. In an italic, the scale applies to the glyph as it
stands upright, so a narrower letter still leans at the font's angle. A
character composed from its structure is refused: its layout places its
parts, so scale a part instead.

In the app, **Glyph › Transform…** scales the glyph in the editor's field.
Its sheet takes **Scale across** and **Scale up** as factors (an empty one
keeps that direction) and **Scale about** (the left edge of the ink, or its
middle). After **Apply**, the line under the window gives the advance and
the width of the ink before and after, as `transformed` does.

`glyph flourish` gives glyphs a decorative stroke from a short description.
You name the glyphs and, if you wish, the kind. loveletter takes every size
from the glyph's own skeleton and from the font's lines, so the same command
draws the same flourish in any font. There are three kinds:

- `--kind canopy`: a new stroke that curls at the left of a capital, runs
  over it and sweeps over the letters after it. The stroke ends rising. A
  pointed pen draws an upstroke as a hairline, so the end stays light over
  the next letter.
- `--kind undersweep`: the turn of a descender (g, j, y, у) widened into a
  loop under the letter before. The stem and the exit stay where they are.
- `--kind bar`: a crossbar with free ends (t) made longer, with a slight
  wave, so that it reaches a little past the letters beside it.

Without `--kind`, each glyph takes the kind that fits it: a capital takes a
canopy, a letter with a turn under the baseline an under-sweep, and a letter
with a free crossbar a longer bar. `--reach` scales how far the flourish
runs, from 0.25 to 2 (1 when left out). `--all-capitals` adds every capital
that is drawn with strokes of its own to the glyphs named. `--remove` takes
the flourish off again: every kind, or the one that `--kind` names.

```sh
loveletter glyph flourish --all-capitals               # a canopy over every capital, one undo step
loveletter glyph flourish g j y t --reach 0.8          # an under-sweep for g, j and y and a longer bar for t, a little shorter than usual
loveletter glyph flourish g --remove                   # g as it was before
loveletter glyph flourish --all-capitals j y t --remove   # every flourish off again
```

The whole run is one undo step, and a second run with the same arguments
changes nothing. The reply lists the glyphs that changed (`flourished` or
`removed`, each with its kind and the stroke that carries the flourish),
the glyphs that already were as asked (`unchanged`), and the glyphs that
were left alone (`skipped`), each with a reason and a next step. A letter
with no turn under the baseline takes no under-sweep. A letter that turns
to the right there (q) is skipped too: swept to the left, it would read as
g. A glyph that is built on a letter (é on e, у on y) follows that letter,
so the flourish goes to the letter.

A canopy is a stroke with the role `flourish`, and `glyph set-role` gives
that role to a stroke drawn by hand. In a joined font, the pen never enters
or leaves a letter by a stroke with this role. The letter therefore joins
by the strokes that write it, wherever the flourish stands among them. A
flourished letter may rise above the ascender, as an accented capital does:
`check` does not report it, and the build widens the clip box to the ink.
The ascender stays where it is, because the template draws b, d and l to it.
`font space` spaces a letter as it is without such a stroke, so a canopy
hangs over the letters beside its letter and takes no room of its own.

In the app, **Glyph › Add Flourish** gives the glyph in the editor's field
the kind that fits it, at the usual reach, and **Glyph › Remove Flourish**
takes it off. Each item is offered only for a glyph that it can act on, and
the line under the window says what was done.

New strokes replace only the strokes. A glyph built from parts keeps
them, drawn under the new strokes, and the reply names them as
`kept_parts`. Drop the parts with `glyph set-components <glyph>
--components none`. When the glyph's own strokes cover most of a part's
ink, the glyph draws that part twice and comes out heavier. Then the reply
of `glyph set-skeleton` or `glyph set-components` names the part under
`drawn_twice`, with a `warning` that says how to keep one drawing, and
`glyph review` reports it as `drawn_twice`. In a family, the other styles drop their parts in the
same change, so each of them draws the new strokes alone. This holds
whether you drop the parts before the new strokes or after them. It holds
for a Han character too, although each style lays its parts out for its
own pen. A style that placed the parts its own way keeps its drawing, and
the reply names it under `kept`. Its `next_step` names `glyph match-family
<glyph> --in-style <style>`, which gives that style the family's drawing.

A ligature made from letters follows them. `glyph new … --ligature-of`
sets the letters side by side, each whole (stroke ids `p1-stem`, `p2-stem`);
`font add-ligatures --compose` runs the f's hook into the next letter.
Inside a ligature the letters are spaced as a word is. In a proportional
font they keep their advances, with the font's kerning between them. In a
monospace font the cells do not hold them: each letter takes the sides that
the spacing rule gives its shape and the kern that the pair measures, two
letters never share a column of ink, and the word stands in the middle of
its cells. A pen or a pen scale that you give a ligature stays its own when
it is drawn again. Either
is drawn again whenever one of its letters changes, until a hand edit, or a
width of your own, makes it its own. One left behind (`glyph review` says
`ligature_stale`, with how many of the letter's strokes it still matches) is
drawn from its letters again by `glyph redraw-ligature <name>` (or `--all`,
one undo step), the way it was drawn, and follows them from then on; a
`glyph delete` is the other answer. A ligature you edited by hand remembers
its letters as they stood (`ligature_by_hand` in `glyph show`, set by the
edit, and for a ligature drawn by hand before this was kept, the first time
a letter of it is drawn again), so one reshaped on purpose is not called
stale: `ligature_stale` names only a letter drawn again after the last
edit, and says which; the redraw takes the mark away with the edit.

`glyph delete` refuses a glyph others are built on (a part, a ligature, an
alternate, a position or joining form, a composed character) and names
each; `--detach` keeps them, each drawn as it stands (a part's strokes
copied in, a mark kept as outline), and `--with-dependents` deletes them
too, either way in one undo step that puts every file back. Its kerning,
joined forms and natural variants go with it. A font saved while it still
names a glyph it lacks takes changes all the same, and `check` names each
such reference (`missing_reference`) with the same command as the fix. The
apps' Delete Glyph asks the same question with the same three answers, and
a raw `delete_glyph` in `batch --ops` meets the same refusal unless the
batch deletes what is built on it too.
`--recompose` (CLI only for now) lays each composed character built on
the glyph out again from its structure, in every style, and keeps the
others as `--detach` keeps them. Deleting a position form so gives its
place back to the part it stood for (`recomposed` in the reply).

`render text` sets text at a size in pixels with `--size` (the em, as a
text engine sets it), or fits it to a picture `--height` as before. A
newline in the text starts a line; `--width` wraps the lines (Han and kana
between any two characters, scripts written with spaces at the spaces) and
`--line-height 1.5` spaces them; the reply gives each line's baseline in
pixels for crops and measurements. At a size the picture is what a reader
sees: each line's baseline sits on a pixel row and its start on a pixel
column, lines are a whole number of pixels apart, every pixel holds the
shape's true area coverage (to a 256th, no sampling), and the ink is
darkened as this platform's text engine darkens text at that size, which
the reply names under `smoothing`: on macOS `core_text`, Core Text's font
smoothing (a pixel covered by `c` takes `1 - (1 - c)^g`, `g` from 1.3 at
9 px through 1.4 at 12 px and 1.5 at 16 px to 6.1 at 96 px, measured
against Core Text on Latin and Han faces; `render text` lays down Core
Text's ink within 5 % at 12 to 16 px), elsewhere `linear`, the plain
coverage FreeType and Cairo give. Paper stays paper, so a stroke on the
baseline is one dark row rather than two grey ones. A picture fitted to a
`--height` is the plain coverage on every platform. The apps' canvases
place the baseline the same way, and `font hint preview` (the Hint Check
sheet's blown-up pixels) fills its pixels the same way. `render glyph`
draws one glyph alone; `render glyph --ascii` prints it as text instead — an
ink grid with the metric lines marked, its counters (holes) and stem widths —
so a glyph's shape can be read and judged without eyes (or when only the CLI
is at hand). `render text --ascii` gives a whole line the same way. The
grid's cell is square in font units and its first line says how many
(`cell 17 units square`); a terminal draws a cell about twice as tall as
wide, so a shape reads stretched upright there — to judge a lean or a
bowl, render a PNG at a large size, with `--against` a reference face
under it.

Also: `arc(cx,cy,rx,ry,a0,a1)` in any skeleton; exact shapes with `glyph
add-shape` and `glyph set-shapes` (circle, ellipse, arc, drop, flame);
per-zone overshoot, ink traps and narrowing where strokes crowd in the style
rules (**Font › Overshoot and Ink Traps…**). The overshoot rules carry a round dot on the baseline (a period, the dots
of `:`, `…`, `!` and `?`, a circle or a drop drawn as a shape) under the
line as far as a bowl, moved whole so it stays round (in an alternate of
the period such as `period.ss01` too, set where the period would be), and
keep the middle dot `·` on the middle of the x-height and over its stem in
an italic (as wide as the period, so spacing the period spaces it), a bowl that another stroke runs on into (a joined z's entry)
overshooting without stepping off it; apexes in the style rules (`"apex": "round"`, `"flat"` or
`"pointed"` in `font set-style --rules`: every point where a stroke turns
back sharply, as in A, V and M, or where two strokes' ends meet, as in a д
drawn as two legs, rounded over, cut level, or drawn out to a point, with
the legs at full weight up to it, so a flat top is a setting and not a
redrawn skeleton); serif kinds (bracketed, wedge, beak, flare) and a serif rule
in `font set-style --rules`, with `glyph set-end` for one stroke end; a
script with its own pen (`font set-script-style`, `font
clear-script-style`), where a period, a comma or a figure on a line of
letters takes the pen that the font's letter scripts share; where a letter's
stroke meets another (the leg of R, the arms of Y and k), it is drawn
thinner only on a side that closes a wedge with the other stroke, so its
outer edge keeps its weight; `glyph copy --from <font>` to borrow a whole glyph
from another font (strokes, shapes, anchors, parts and marks, fitted to
this font's lines; a part this font lacks, such as the E and the acute of
É, comes along, one it has is placed from this font); `glyph link` to
draw a look-alike as another glyph placed whole; `glyph
compose-from-letter` to build a new letter from another letter's own
strokes with mechanical tweaks (mirror, open/close a bowl, add a bar,
lengthen a tail); colour layers (`glyph
set-layers`, `glyph import-svg`); a baked outline as the truth (`glyph
bake`, `glyph set-outline`, `glyph unbake`) and strokes recovered from one
(`glyph extract-strokes`). A baked glyph's marks are read off its shapes:
`glyph show` lists each piece standing apart over or under the base (the
dots of `ё`, the dot of `!`, the upper dot of `:`) under `baked_marks`, with
the anchor it sits at (`top`, `bottom`), and `glyph set-anchors` (or
**Glyph › Anchors…**, which shows them) with that anchor somewhere else
moves the mark there, its frozen strokes and shapes along, so `glyph
unbake` draws it where it was moved to. Those anchors are never stored.

From pictures and other fonts: `font import-glyphs` reads the letters a
picture holds and imports them (**File › Import Letters from a Picture…**),
the paper and its stains lifted off first (`boxes ink`), letters keeping
their size on the sheet's writing line; the reader's boxes can be corrected
before tracing (`boxes list`, `boxes set`, `boxes add`, `boxes remove`,
`boxes merge`), and `font scan` finds a sheet's letters by their shapes
alone. `glyph hint` crops a letter off a sheet as a glyph's tracing
background (`glyph set-background` sets any picture), and `glyph autotrace`
traces one. `font foreground` and `glyph set-foreground` put another font's
outlines under the drawing to trace; `font import` bakes them in, `font
import-kerning` takes its kerning, and `font import-ttf` reads a whole
shipping font in as a new one (**File › Import Font…**).

### Outline overrides

An outline override is a move of one point of the drawn outline, or of one
of its handles, that loveletter keeps on top of the drawing. The skeleton
stays the source of the shape. loveletter draws the glyph from its strokes
and pen, merges the strokes into one outline, and then moves the points
that the overrides name. So the glyph still follows its pen, its weight, its
family and the drawing engine.

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter glyph override add n --at stem@1:left --by 8,0   # the right corner of the foot of n's stem, 8 units further right
loveletter glyph override list n                            # each override: its anchor, its move in units, the point it moves now, and whether it is stale
loveletter glyph override list n --points                   # also every point of the outline: where it stands, its handles, its anchor and the overrides that move it
loveletter glyph override clear n                           # n drawn as its strokes draw it again
```

`--at` takes a point of the outline as `glyph show` lists it (`120,340`),
or a place on a stroke. `stem@0.5:left` is halfway along the stem, on its
left edge, and `stem@end` is the tip of its end. `--handle in` moves only
the handle of the curve that arrives at the point, and `--handle out` the
handle of the curve that leaves it. A point that an override already moves
takes the new move on top of the old one. `--id` changes one override by
its number. Each command is one undo step.

loveletter anchors an override to the stroke that draws its point, not to
the point's number in the outline. The anchor records how far along the
stroke the point lies and how far across it, in widths of the pen. The move
is stored in pen widths too. After a new pen, a new weight or a new layout,
loveletter finds that place on the stroke as it is drawn then, and moves the
outline point nearest to it. The family's other styles take the override in
their own pen, so Bold moves the point further, in step with its heavier
pen.

An override stays through every change that leaves the skeleton of its
stroke as it is:

- a new pen, weight or style (`font set-style`, `font set-script-style`);
- the carry to the family's other styles;
- a new drawing engine (`font redraw`) or a new Han layout rule (`glyph
  compose --stale`);
- an edit to another stroke of the glyph;
- spacing the glyph, or moving a whole stroke, which keeps its shape;
- a Han character laid out again, while the part that holds the stroke
  keeps its skeleton, even where the composer moves or squeezes the part.

An override goes when a change reshapes, scales or deletes its stroke:
`glyph set-skeleton`, a drag of a skeleton point in the editor, `glyph
transform`, `glyph delete-stroke`, or an edit to the skeleton of the part
that the stroke comes from. The same change takes the override away. Its
reply lists each one under `dropped_overrides` with the reason ("its stroke
`stem` was redrawn, so the override was dropped"). Undo brings the stroke and
its override back together. For this, each override keeps a stamp of its
stroke: a hash of the stroke's id and of the shape of its skeleton.

`glyph override list --points` lists every on-curve point of the drawn
outline, contour by contour, in the order in which the outline runs. Each
point comes with where it stands (`at`, which `--at` takes as `x,y`), the
handles of the curves at it, the anchor that an override of it takes
(`stem@0.25:left`), and the overrides that move it or its handles, in units.

In the macOS app, the editor shows these points on the same canvas as the
skeleton's handles. The app calls an override an *outline correction*.

- The outline's points are small squares, and their handles are small
  rings on lines to their points. The skeleton's handles stay larger round
  dots, so the two read apart. A point or handle that a correction moves
  is filled, and a stale correction shows as a triangle where its anchor
  lies.
- Drag a point or a handle to move it. The release stores the move as one
  change, the one that `glyph override add` makes, so ⌘Z takes back the
  whole drag. Or select a point (a click, or Tab) and move it with the arrow
  keys: 1 unit, 10 with Shift, 100 with ⌘. Each key press is one change.
- Delete clears the corrections at the selected point, or the selected
  stale correction, as `glyph override clear --id` does. **Glyph › Clear
  Outline Corrections** clears every correction of the glyph named in the
  main window's field.
- **View › Show Outline Points** (⇧⌘O) hides the points, or shows them
  again.
- Tab goes through the skeleton's handles stroke by stroke, then through
  the outline's points in the order that `--points` lists them: each point,
  then the handle of the curve that leaves it, then the handle of the curve
  that arrives at the next point. The stale corrections come last.
  Shift-Tab goes back, and Control-Tab leaves the drawing.
- A screen reader names each point in words: "Outline point 3 of path 1, on
  the left side of stem, 100% along, moved 21 units right". Its value is
  where it stands.
- A drag of a skeleton point reshapes its stroke, which drops the
  corrections on that stroke. The editor's status line says how many it
  dropped, and ⌘Z brings them back with the stroke.

The Linux app gets the same editor next; until then, the CLI moves the
outline's points there.

`glyph review` names an override that moves nothing (`override_stale`),
with the command that anchors it again or clears it. It also names an
override that makes the outline cross itself (`override_crosses`), and one
that turns a smooth point into a corner (`override_kink`). `glyph show`
lists the overrides under `overrides`, and where each one lands under
`override_states`.

An override is not a bake. `glyph bake` makes the whole outline the source,
so the glyph stops following its strokes, its pen and its family. An
override moves one point and leaves the rest of the drawing to the strokes.
A variable build (`font build --variable`) draws each stroke apart and
leaves the overrides out for now.

The `.glif` file keeps the overrides in the glyph's lib (`outline_overrides`,
in a format of their own), and its contours hold the corrected outline. So
another UFO tool shows the corrected drawing. A font with overrides is saved
in format 24.

### Back to the skeleton

Overrides and a baked outline both give a glyph a shape that its strokes
do not draw. Two commands turn such a shape back into a skeleton, so that
the glyph follows its pen, its weight and its family again.

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter glyph override add f --at stem@1:left --by 10,0    # the round end of f's hook, 10 units further right: one side
loveletter glyph override add f --at stem@end --by 10,0       # its tip
loveletter glyph override add f --at stem@1:right --by 10,0   # and its other side
loveletter glyph override absorb f                            # the hook's skeleton reaches 10 units further, and the three overrides go
loveletter glyph bake f
loveletter glyph fit-skeleton f                               # f drawn from its strokes again
```

`glyph override absorb` moves the skeleton near each override of the
glyph. It moves the points of the stroke that the override is anchored to:
the two ends of the piece of skeleton that holds the override's point, and
the handles of that piece. After each move, loveletter draws the glyph and
measures how far the drawing lies from the drawing with the overrides. It
keeps a move that shrinks the overrides and stops when no move helps. When
the points that the skeleton has leave an override, loveletter cuts the
curve that holds it in two near the override and tries again, so that a
new point moves the stroke only there. An override whose move the skeleton
now draws goes. An override that the
skeleton cannot draw stays, anchored again on the moved stroke, with the
move that is left. The drawing stays within `--tolerance` units (1 by
default) of the drawing before. The reply's `absorbed` gives:

- `distance`: the largest distance between the drawing after the change
  and the drawing before it, in units;
- `distance_without_overrides`: the same for the strokes alone, that is,
  how far `glyph override clear` would then move the glyph;
- `absorbed`: the overrides that went;
- `left`: the overrides that stay, each with its move before and after;
- `strokes_moved`: the strokes whose skeleton moved, and the largest move
  of one of their points.

The command refuses when the skeleton can take in nothing, and its hint
says how far the strokes alone lie from the shape. An override on a stroke
of a part stays as it is, because other glyphs share the part.

The skeleton belongs to the family, and the overrides belong to each
style. A style that has the same skeleton and the same overrides takes the
new skeleton and anchors its own overrides again on it. An override is
stored in pen widths, so Bold moves its point further than Regular does. A
skeleton fitted in Regular takes in Regular's whole move, and Bold keeps
the rest of its own move as a smaller override. So every style keeps its
look, within the default tolerance. The new skeleton can move other points
of a heavier style further than that, as the pen there is wider. Such a
style keeps its drawing, and so does a style that overrides the outline its
own way. The reply names each one, with the commands that fit it on its
own (the same change with `--in-style`) or give it the family's drawing
(`glyph match-family`).

`glyph fit-skeleton` does the same for a baked or imported outline. It
starts from the skeleton that the glyph kept when it was baked. A glyph
without strokes starts from the outline's medial axis, as `glyph
extract-strokes` finds it. loveletter fits every stroke with the style's
pen. Then it adds an override at each outline point that lies further than
half the tolerance from the outline. While the drawing still lies further
than the tolerance from the outline, it moves the outline point nearest to
the place where the two lie furthest apart onto the outline, up to 16
times. The glyph comes back drawn from its strokes, with those overrides. The reply's `fitted` gives the distance
before the fit, after it without overrides and with them, and the number
of overrides. When no skeleton comes within the tolerance, the glyph stays
baked, and the error names the distance and the place. A style that keeps
the same glyph baked takes the fitted skeleton too, when its own overrides
bring the drawing within the default tolerance of its outline.

In the app, **Font › More Commands…** runs both commands, its glyph field
set to the glyph in view, with **Preview** to see the reply before
anything changes.

## Spacing and kerning

`font space` sets every sidebearing from the shapes by one rule, and `font
space --from-words` lets the frequent pairs of real words decide. `kern
auto` kerns from the shapes in the font's voice. Both are one undo step,
and **Font › Space All Glyphs** and **Font › Auto Kern** do the same
(**Font › Spacing & Kerning…** sets one glyph's sides and one pair's
kern).
Spacing the whole font remembers its rule (`spacing` in `font info`, with
its `--tightness`): the review compares each glyph's white with it, and a
rebuild spaces the redrawn letters again by it. Spacing a few named glyphs
leaves the rule as it was, and spaces them by it when no `--tightness` is
given. A letter is spaced by its body between the lines,
a hook or tail hanging past them as in every shipping font (`f`, `j`); a
bracket reaches past both lines and is spaced over its whole height, with
at least half a pen of white on its open side, so `[]` stays two brackets.

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter kern get o v                                # -40 by hand, and what text shows through the classes
loveletter kern explain T o                            # why the pair is kerned as it is
loveletter kern try T o --values -40,-20,0             # the pair at each value in one picture, each read by the measure
loveletter render text "To" --out to.png --kern "T o=-30"   # a trial kern drawn over what the font holds; nothing written
loveletter kern voice show                             # the share each kind of pair is kerned by
loveletter kern marks                                  # every pair kerned by hand, who kerned it, and whether the voice learns from it
```

- `kern auto` keeps every pair set by hand (`kern set`, the Kern sheet) and
  lists them as `kept`.
- `kern auto` kerns by class the way a designer does: a letter and its
  accented forms (A Á Ä Å…, a á ä…) share a class when the white beside
  them reads the same, and a member gets a pair of its own only where its
  accent, descender or cedilla changes its kern (`T·ì`, `l·T`). Letters of
  two alphabets (Latin beside Cyrillic or Greek) are never paired, and
  combining marks are left to the shaper. The run uses every core. In the
  app, **Font › Auto Kern** and **Auto Kern from Words** run off the main
  thread in a sheet with Cancel, so the window keeps answering on a font of
  hundreds of ideographs.
- `kern auto` kerns the style that it runs in. Its reply lists the
  family's other styles under `other_styles`: whether each one's kerning
  follows its shapes, and for one that does not, the command that kerns it
  (`loveletter kern auto --in-style Bold`).
- After a whole-font `kern auto` the kerning follows the shapes: an edit,
  `font space`, a pair set by hand or a new voice kerns what it affects
  again in the same undo step (`rekerned` in the reply says how many, and
  `rekerned_pairs` names each pair with its kern before and after), so the
  table never goes stale. A hand `kern set` names the pairs its voice would
  move before it happens: `--dry-run` shows them without saving, and
  `--no-rekern` keeps only the hand pair while `would_rekern` still names
  what would have moved. `kern list` says whether it follows; `kern auto
  --off` (**Font › Stop Auto Kern**) stops it.
- An upgrade never re-kerns a finished font: a table made by an earlier
  version of the measure stays as it is, `kern list` says it `waits`, and
  the next `kern auto` kerns the font by the current measure.
- `kern delete` on a pair the measure kerned keeps it at 0 by hand, and an
  `undo` right after a `kern auto` is a vote against its values:
  `kern voice fit` reads both, so the kerning learns from what was taken back.
  The undo records who made it, and only yours is a vote: an agent that
  undoes a `kern auto` (`--actor claude undo …`) teaches nothing.
- Every pair kerned by hand is a mark with no thumb to press: it records who
  kerned it (`cli`, `gui-macos`, `gui-gtk` and `gui-windows` are your own
  hands, an agent
  is the name it gave with `--actor`) and what text showed for it before,
  in the same undo step, so undoing the kern withdraws it. `kern marks`
  lists them, and `kern get` says `kerned_by` and whether it `teaches`.
  Only your own pairs teach the voice: an agent's is kept in the font and by
  `kern auto` but kept apart from learning until you mark it good (`kern
  mark T o good`, or `kern marks --teach` for all of them; **Teach the
  Voice** in the Kerning Voice sheet), after which it teaches exactly as
  your own correction would. An agent cannot mark its own pairs good.
  `kern mark T o good` on a pair nobody kerned keeps its kern by hand, as
  yours; `kern mark T o clear` takes a good mark on an agent's pair back.
- `kern check` is the Kerning Check (**Font › Kerning Check…**): the pairs
  most worth a look first, by how often text sets them (the word lists of
  the font's scripts) and how hard the measure pulls at them, each with
  words that hold it. An answer is `kern set` on the sides it names: the
  pair is then by hand, every pair whose sides read alike follows it, and
  the voice learns from the first answer on, each answer weighing the share
  of text it decides (so one rare pair moves little, and an answer carried
  onto several classes when they split counts once), so twenty looks set a
  font's text, not twenty pairs.
- `kern explain T o` says why a pair is kerned as it is: its slack, what
  the white asks, the pull, the share, what decided the kern, what the font
  holds and the next step where the two differ. It reads the function the
  kerning itself reads, so it cannot disagree with the table.
- A kern a little under the smallest one kept is not dropped: from seven
  tenths of the smallest up to it, two letters keep a kern shrunk
  toward 0, so a pair that wants a hair less than its neighbour (A·G and
  A·O beside a tight A·V in a heavy or loosely spaced face) does not stand
  unkerned beside it. Beside a mark of punctuation or a figure a kern under
  the smallest is still left out. `kern explain A G` says when a kern was
  kept shrunk (`shrunk_under_deadband`).
- `kern auto --pairs "To 1a"` kerns only the pairs of a typed text, by the
  policy the whole-font run pairs glyphs by: a pair it never kerns (a
  figure beside a letter, a symbol, two marks of punctuation) gets no kern
  and is named in `left_alone` with the rule, in the words `kern explain`
  uses.
- Figures are kerned by what they are. Figures on widths of their own are
  kerned as capitals, beside figures and marks. Figures that share one
  width for tables (tabular, as in Helvetica and the templates) keep it,
  except where two narrow ones meet: two 1s close up a share of the white
  the width pads them with, as the shipping fonts that kern their tabular
  figures do. `kern explain one one` says what a column of figures pays for
  it, and the review reports once that the tabular figures are kerned, with
  `kern delete` for a font whose tables matter more. A separate tabular set
  (`one.tf`) is never kerned.
- A ligature of letters (`f_i`, a whole word drawn as one glyph) is kerned
  by its outer letters: its left side as its first letter, its right side
  as its last, so "Tf" and "Tfi" stand alike. An alternate without a code
  point (`a.alt`, `a.sc`) is kerned as its base is, by its own shape.
  `kern explain T f_i` names the glyph it stands as in `stands_as`.
- `kern voice set --capitals 1.2` changes the number it names and keeps
  the others as `kern voice show` prints them, fitted or set; `kern voice
  fit --like <ttf>` takes a shipping font's voice, and `kern voice reset`
  goes back to the measure's own (**Font › Kerning Voice…**).
- `kern reference` is the default voice from the fonts installed on the
  machine, per kind of pair. `kern reference` alone, or `kern reference
  show`, reads them, fits each one's voice to its own kerning on the font's
  shapes, keeps only the text faces that proved they spaced the script by
  hand (they kern its telltale pairs `AV To Ta` / `ГА ТА РА` / `ΓΑ ΤΑ`) and
  weighs each by likeness (serif with serif), then reports the per-kind
  median as the default voice. `kern reference show --set` keeps that voice
  on the font, one undo step. `kern reference mark <font> good|bad` says
  which references may vote, and `kern reference marks` lists them. Nothing
  is shipped or copied: only the fitted voice, a few numbers per reference,
  is kept, cached by the font file's content. The first reading on a
  machine takes some seconds and reports how far it got; later ones read
  the cache. **Font › Reference Fonts…** lists every reference with
  whether it votes or why it is left out. Its Mark Good, Mark Bad and Clear
  Mark act on the chosen reference, and Use Their Voice keeps the median
  voice. Closing the sheet stops a reading that still runs. The fonts that
  it read so far stay in the cache, so the next opening reads only the
  rest.
- `kern delete --colliding` hands every pair set by hand that is tighter
  than this style's ink allows back to the measure; `group set` and `group
  list` name kerning groups by hand (**Font › Kerning Groups…**).
- A kern can be tried before it is set. `kern try T o --values -40,-20,0`
  draws the pair at each value side by side in one picture
  (`.loveletter/kern-try/T-o.png`, or `--out`), each captioned with its
  value in the font's own figures, and says what the measure reads at each:
  the near point against its floor, the open part against the stems'
  white, the white as a depth-limited area, whether ink crowds or touches,
  and the `layout_sha` the pair is drawn by. Without `--values` it tries
  five steps of 10 around what text shows. `render text --kern "T o=-30,A
  V=-60"` draws any text with trial kerns over whatever the font holds
  (`trial_kerns` names them); sides are glyph names or characters. Neither
  writes to the font. In the app, **Kern › Set Pair…** draws the pair at
  the value as it is typed, before Apply, by the same layout `kern try`
  reports for that value.
- When a hand pair re-kerns the font (the voice learns from it, and the
  kerning follows the shapes), the Set Pair sheet stays open and says which
  pairs moved — the first few named with their kern before and after, the
  rest counted, as `kern set` names them under `rekerned_pairs` — and
  offers **Keep Only This Pair**, which takes the re-kern back and keeps the
  hand pair, as `kern set --no-rekern` does.
- `kern explain` also reports the pair's white as an area with a depth
  limit (`white_area`, each side read `depth` units deep, past the cap the
  open part is read to), so a hole the capped reading cuts off — under Р's
  bowl before П — is shown whole beside the near point and the open part.
  The area is reported, not yet kerned by: `kern_fidelity` (the lab's
  shipping-font judge) decides when it enters the measure.
- A capital whose ink passes its own advance by more than a serif's width
  (Г's arm, Т's bar, Ґ's flag, read stood upright) is flagged by the review
  as `capital_overhang` with the sidebearing that puts it back (`glyph
  set-sidebearings Ge-cy --right 16`): unkerned it collides with the next
  capital, and no kern can fill the hole its arm makes beside a letter it
  is pushed apart from, because a kern moves the hole with the letter.
  `kern explain Ge-cy Er-cy` says so of the pair (`overhang`), and `font
  space --from-words` never gives a capital such a sidebearing: a side of
  a capital moves in no further than the allowance, so the overhang serves
  capital·lowercase through kerning, pair by pair, not through the advance.
- `kern compare --pairs "ГР РП РА" --with <font files or folders>` (or
  `--system`, the installed fonts) reads each pair the way the owner reads
  one against other fonts: the white between the two letters at its 10th,
  25th, 50th and 75th percentile over the height, over the white between
  two of the font's own stems (Н·Н for capitals, n·n for lowercase), in
  this font and at the references' weighted median, each reference read at
  its own kern over its own stems and filtered and weighed as `kern
  reference` does. `meets_median` is the kern that brings this font's pair
  to that median, held where the near point would close past its floor
  (`held_by_floor`; held above 0, the pair crowds even unkerned, as Г·Р
  does with an arm past its advance). The percentiles are the plain gap,
  ink to ink row by row, each side read at most the depth limit, so two
  stems read 1.0 at every percentile in every font. At most `--max`
  references vote (24 by default), the most alike first (a serif for a
  serif); a font that cannot draw the pairs' scripts, a colour or CJK
  face, or one its name puts out (a monospace, script or symbol face) is
  left unread, and once enough alike ones vote the rest are not read, so
  `--system` takes seconds. The reply says how many files it `looked_at`
  and how many it `read`. Changes nothing.

## Families

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter font add-style Bold                         # a style of its own, at Weight=700, drawn at that weight
loveletter --in-style Bold font set-style --pen '{"shape":"ellipse","width":140,"contrast":0.2}'
loveletter --in-style Bold --only glyph set-skeleton o --strokes '[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,210,250,0,360)"}]'
loveletter glyph match-family o --in-style Bold        # Bold draws o the family's way again
loveletter font styles
loveletter font add-style Mono --location Monospace=1 --weight keep   # a style on an axis of its own
loveletter font remove-style Mono                      # out again, with its axis: one undo step in the family's history
loveletter font build --out ttf                        # one static TTF per style, linked as one family
```

The reply of an edit that belongs to the family lists every other style
under `styles`: whether the edit reached it, and the glyphs that it kept as
it draws them, each with why. When a style kept a glyph, `next_step` names
the style and the glyph, so a style that draws a glyph its own way (Bold's
own 收) is not missed among the rows. It also names the command that fits
the reason:

- parts that the style places its own way, or an edit that it could not
  place: `glyph match-family <glyph> --in-style <style>`, which gives it
  the family's drawing;
- a drawing of its own, or a mark with its own shape: the same edit with
  `--in-style <style>`, or `glyph match-family`;
- a baked outline of its own: `glyph match-family`, which unbakes it;
- a pen of its own: `glyph clear-pen <glyph> --in-style <style>`;
- no such glyph: `glyph new <glyph> --in-style <style>`;
- anchors of its own, the style's pen for a glyph that the edited style
  gives a pen, or a letter that it could not join or draw: the same edit
  with `--in-style <style>`.

The family's first style is the drawing that `glyph match-family` copies,
so when the first style kept a glyph, the next step names the same edit
there (after `glyph unbake` for a baked outline).

Adding a style and removing one (`font add-style`, `font remove-style`, or
**Font › Add Style…** and **Remove Style…**) are each one change in the
family's own history, the first style's. A new style sits at its place on
every axis (the others at their defaults); a name that says no place, such
as Mono, gets an axis named after it (`Mono=1`) rather than Regular's spot.
A style placed on the Italic axis (Italic, Bold Italic) copied from an
upright one leans at a text italic's −10° (`italic_angle` in the reply;
`font set-metrics --italic-angle` in that style sets another). An italic
leans only the scripts that have italics: Han characters and their parts,
kana, Hangul, bopomofo, CJK punctuation and the full-width forms stand
upright in it, as CJK faces set them beside an italic Latin. A style
drawn at another weight from one whose Han colour was levelled (`font
even`) has it levelled again for its own pen, until a run of `font even`
in the new style would move nothing (`han_evened` counts the ideographs
that took a new share): shares set for a Regular's pen fill in a Bold's
dense characters. A style drawn at another weight spaces its
alphabet again, but an ideograph, a kana or a mark of Han text keeps the em
for its advance at every weight. A placeholder keeps the pen that the
template gave it, so a change of the style's pen does not reach it. A style
drawn at another weight widens that pen by the same step as its own pen.
So the placeholders of a new Bold are drawn as heavy as the Bold, and a pen
set later on one of them in the Regular reaches the Bold.

A heavier style also narrows its strokes where they crowd. Its skeletons
were drawn for the lighter pen, so at the heavier weight a stroke can run
too close beside another and fill the white between them. In that stretch
alone, loveletter draws the stroke thinner, so more white stays open, as
between the slash of % and its rings. The stroke thins only as far as the
white needs, and never below 0.75 of the width that the pen draws there.
Everywhere else it keeps the full weight, so no character looks lighter
than the ones beside it. Two kinds of place keep the full width:

- A join. Where two strokes meet across an angle, as the ear of 阝 runs
  into its stem, the strokes join by design. So do two strokes side by
  side that stand so close that both drawn at 0.75 of their width would
  leave less than a tenth of the pen between them: opened only part way,
  the white would read as a crack.
- A meeting end. A stroke keeps its full width where another stroke's end
  lands on it, and at its own end where it lands on another stroke. So a
  butt end stays flush with the stroke that it meets.

Strokes side by side whose ink touches only because the heavier pen draws
them wider do narrow, as the bars of 隹 do when 灌 squeezes it small: the
white between them opens again. loveletter measures the white from the ink
that each stroke draws, its ends and knobs included, not from the
skeletons alone. Where the heavier pen closes a white too small to read (a
speck under a quarter of the pen across, or a sliver), the heavier style
fills it, so a dense part shows no specks.

Adding a heavier style turns this on (`narrow_where_crowded` in its
rules); the **Narrow strokes where they crowd** box in **Font › Overshoot
and Ink Traps…** turns it on or off for any style.

`font review` reports a stroke that is drawn below 0.75 of the width that
its pen draws, along a stretch of it (`stroke_thinned`). The finding names
the glyph, the stroke, the place and both widths: such a stroke looks
lighter than the rest of its glyph. The review reads the stored outline, so
it also finds a stroke that an older drawing engine thinned (the fix is
`font redraw`) and one that a point moved by hand thinned. `glyph measure`
gives each stroke's narrowest width under `strokes`: the place, the width
drawn there, the width that the pen draws there in full, and their
fraction.

```sh
loveletter --font ~/Fonts/Han/Han.designspace glyph measure uni90E8   # 部's `strokes`: where each stroke is narrowest, and how wide it is drawn there
```

`--across <Y>` also reports the ink that a level line at that height
crosses, from left to right: where each run of ink starts and how wide it
is (`across`). Give it once for each height. The runs show whether the
legs of a bold `n` keep the width of a stem below its arch.

```sh
loveletter glyph measure n --across 100 --across 440   # n's two legs at 100, and the arch across at 440
```

Removing takes the source and instance out of the designspace with every
axis no other style sits off the default on, and moves the style's folder
(UFO and history) to `.loveletter/removed-styles/` beside that history. The
reply names the change (`"undo": "loveletter undo --id 7"`), and **Edit ›
Undo** in the app, once it shows the first style, names it too; undo puts
back the source, the instance, the axes and the files (or takes a new style
out again), and redo makes the change again. The files wait there as long
as the change can be undone; delete the folder to let the space go for
good. A dot (the pen set down and lifted: `i`, `!`, `;`, a full stop) is
drawn a third wider than the pen, as type sets its dots, in every style. A
heavier pen keeps its ink inside the font's lines: where it would carry a
tail past the descender (`g` and `j` in a Bold) or a top past the ascender
by more than the style's overshoot, the part beyond the baseline (or the
cap height, or an ideograph's middle) is drawn that much shorter. A
heavier style keeps the white its marks need: the dots of `¨`, the
strokes of `˝` and `"` spread apart as they grow, a ring opens rather than
fills in, and a mark drawn apart from its letter (a dieresis over it, a dot
under it) stands at least half the pen clear of it, while a cedilla, drawn
to hang from its letter, stays joined. A designspace an older build wrote with a style of no place
(`<location/>`) is refused with the edit that mends it. `font rename-style`
renames a style with its folder and files; `font set-info` (**Font ›
Names and Licence…**) renames the family and the style, and records the
copyright, licence, licence URL and version the build writes into the name
table (marking the font installable, fsType 0). `--version` is stored as a person
reads a number — `1.1` and `1.10` are `1.100`, three digits are exact
(`1.001`), and name ID 5 reads `Version 1.100`.

A font also says who made it and where to find them, and anybody sets
their own:

- `--designer` is the person who drew the font (name ID 9).
- `--designer-url` is the designer's page on the web (name ID 12).
- `--manufacturer` is who makes or publishes the font: a foundry, a studio
  or a person (name ID 8).
- `--manufacturer-url` is the manufacturer's page (name ID 11).
- `--license` and `--license-url` name the licence and the page with its
  text (name IDs 13 and 14).

Each of the three links is a web address that starts with `https://` or
`http://`. Anything else is refused, and the hint shows how an address is
written. An empty value (`--designer-url ""`) clears a statement or a link,
and the built font then leaves that name out. `font info` shows every
field, with `null` for one that is not set. The sheet in the apps has a
field for each of them, and it changes only the fields that the person
edited. A font that names its designer's page, its manufacturer or the
manufacturer's page needs format 26 to open. `font release-check` asks for
a copyright and a licence, and it does not ask for these links: a font
without them is complete.

The family name, version, copyright, licence, licence URL, designer,
designer URL, manufacturer and manufacturer URL are the family's: each one
given reaches every style that says another, and only those given (a
`--copyright` alone leaves every style's version as it is), unless
`--only` keeps the change to one style; `--style` is the style's own and
stays. The reply says what was stored, which styles now say what was given
(`in_styles`), and in `next_step` which styles took it, which already said
it, and which could not be reached.

A new style is drawn at the weight its place says (Bold is 700), in one undo
step of its own: the pen widens, a letter whose counters are narrower than
the n's (m, w, ш) gains only its share so it does not clog, outlines no pen
draws are offset, and every sidebearing follows the n's counter.
`--weight 650` picks another weight; `--weight keep` copies the drawing.

Edits to a letter's skeleton and anchors reach every style whose skeleton
still follows, even after a style is respaced or draws a mark or shape of
its own; edits to shapes, placed marks, pen, spacing and kerning stay in the
style they were made in. A pen change reaches every glyph that has no pen of
its own, and a glyph's own pen set in Regular reaches Bold scaled.
A Han character composed in one style (`glyph compose`, `font compose
--han`) is composed in every style that composes it from the same
structure, or that still draws what the first style drew. Each style lays
it out for its own pen, with its own copies of the parts and forms. A
style that drew the character by hand keeps its drawing.
Joining is the family's too: `font join on|off` or `glyph join` in one style
(or **Font › Join Letters** there) reaches every style, and each style draws
its joined forms from its own letters, never another style's; `--only` (or
**This style only**) keeps it in one style. Each style records its share of
any change the family carries (a `font join on|off`, a skeleton or anchor
edit) as carried from the change made in the style it was made in, so
`undo` (or **Edit › Undo**) of that change takes it back out of every style
it reached, each from its own record, and `redo` makes it again there; the
reply's `styles` names each style stepped, and in the app the last-change
line does (“Undone in Bold too”). A style edited since keeps its
share, and the reply says how to take it back there; `--only` undoes in the
one style.

A variable font is drawn from masters instead of styles: `font set-axes`
names the axes, `font set-master` adds a master drawn from the same
skeletons with its own pen, `font masters` lists them and `font
remove-master` takes one out (**Font › Masters…**); `font build --variable`
builds them into one file, every counter kept open across the masters.
`render text --location '{"Weight":550}'` draws a text at a point between
the masters, as the preview's axis sliders draw it in the apps.

### One drawing for every weight

A stroke's width is a fraction of the pen, and the right fraction depends
on the style. The bowl of `a` must be as thick as a stem in a Regular, where
it reads thin otherwise, and thinner in a Bold, where the letter clots. So a
stroke's width may be a pipeline: its keys say what the stroke is in a
regular weight, and its steps turn that into what each style draws. Each
step is a pure function of the width so far and of the style: how heavy it
is (`weight`, the pen over the x-height: about 0.17 for a regular face, 0.26
for a bold one), how far it leans (`slant`, in degrees) and the contrast of
its pen (`contrast`). The steps are read from first to last, and nothing is
set style by style.

```sh
loveletter glyph set-width o --stroke bowl --width '{"kind":"pipeline","steps":[{"rule":"round"},{"at_most":1.1}]}'   # the bowl of o as text faces draw a round side, and never over 1.1 of the pen
```

`glyph set-width` sets the width of one stroke and leaves the rest of the
letter as it is; `glyph set-skeleton` takes the same `width` on each stroke.
In the apps it is under **Font › More Commands…**.

The steps:

| Step | What it does |
|---|---|
| `{"times": 0.93}` | multiplies by a constant |
| `{"rule": "bowl"}` | multiplies by what text faces do with that kind of stroke |
| `{"of": {"variable": "slant", "points": [[0, 1], [12, 0.97]]}}` | multiplies by a function that the font states itself, as a line through points |
| `{"at_least": 0.6}` | never thinner than this fraction of the pen |
| `{"at_most": 1}` | never thicker than this fraction of the pen |
| `{"within": {"from": 0, "to": 0.5, "steps": [{"rule": "arch"}]}}` | its own steps for a stretch of the stroke only, from `from` to `to` along it (0 at its start, 1 at its end) |

The rules were measured in 26 upright faces of five families (Arial,
Verdana, Tahoma, Helvetica Neue, Avenir Next). Four follow the weight, and
are 1 in a regular weight:

- `bowl`: a bowl that faces a stem (`a`, `e`, `s`), 0.83 in a bold face and
  0.77 in a black one;
- `bar`: a level stroke of a lowercase letter (`e`, `f`, `t`), 0.80 and 0.73;
- `arch`: where an arch leaves its stem (`n`, `m`, `h`), 0.85 from a medium
  weight on;
- `capital_bar`: the bar of a capital (`H`, `A`), 0.97 and 0.92.

Four are the same at every weight: `round` (the side of `o`, 1.05 of the
stem), `capital` (a capital's stem, 1.06), `diagonal` (`v`, `w`, `x`, 0.93)
and `figure` (the stem of a figure, 1.03).

`within` serves a stroke that draws two kinds of stroke at once. The arch
of `n` runs on down its right leg as one stroke. With `within`, the top of
the arch follows `arch` while the leg keeps the width of a stem, so a bold
`n` thins its arch and keeps two stems of one width.

The Latin and Cyrillic templates use these rules:

- `bowl` on every bowl that faces a stem (`a b d p q e g s`, `а в б ь я ю`
  and their kin);
- `bar` on the lowercase bars (`e f t`, `н э є`);
- `arch` on the arches of `n m h r ŋ ђ ћ`, within the arch only.

A font that holds a pipeline is written in format 28, which an older build
refuses to open.

## Check that it reads

Four questions, each with its command:

- **Will it break?** `check` lists problems that will bite later (a fresh
  template font has none), each with its fix: ink past the ascender or
  descender names the metrics that hold the whole font's ink, and a
  drawing that runs half an em past a line is named as broken, to draw
  again, and left out of those metrics. `font review` and `glyph review` say what a
  designer would say, worst first, each remark with its fix (**Font ›
  Check…**).
- **Can a reader tell the letters apart?** `font legibility`, below; and
  for characters a text recogniser does not know (a rare ideograph),
  `font likeness --against <built font>`, also below. For a reader who
  reads by eye, `font reading sheets`, `font reading read` and `font
  reading score` (**Font › Blind Reading…**), below.
- **Did my change move anything?** `font proof`, below.
- **Is it done?** `font score` runs the lints, the review, shaping proofs,
  coverage and the distance to a reference, and names the first blocker
  with its command; `font set-target` says what done means for it.
  `font coverage` says how much of each script's text the font draws (see
  [Han coverage](#han-coverage)).

`glyph review` takes several names (`glyph review uni65DA uni65BF`) and
measures the font they are compared with once for all of them; one name
keeps its reply. A part that other glyphs place is drawn from its skeleton
with each glyph's pen, at that glyph's pen scale and at the size the glyph
gives it. So the review of a part also draws it as two of its users draw
it: the one with the lightest pen and the one with the heaviest, measured
on the part's own drawing. The two are chosen among the users that are
among the 2500 most frequent characters, where the part has such users,
so the finding names a character that readers meet. The frequency comes
from the font's own list (`font coverage --save-frequency`), else from
the built-in Chinese order. What shows there and not on the part alone is
a finding with that glyph and its pen. Its code is the check's own with
`_where_used` after it: `self_crowding_where_used` is a crack that shows
where the part is used, and its fix names the part's drawing and the glyph
to review again. The finding also counts the glyphs that place the part
and show the same kind of fault on it in their own review, and names the
most read of them. A fault counts for the part when the points that it
was found at lie nearest the part's ink, of all the glyph's parts.

`font review --fix` (and `glyph review <name> --fix`) runs the fixes that
the findings carry as complete commands on one glyph, such as `glyph
set-sidebearings o --left 28 --right 28`, worst first, each as its own undo
step, and reports them under `fixes.applied`. The other fixes are listed
under `fixes.skipped`, each with the reason that it waits, for a person or
an agent to decide:

- a fix that leaves its numbers to the designer (`glyph set-skeleton e
  with the terminals drawn further apart`);
- a command that changes nothing and names the glyphs to look at (`glyph
  review`);
- `glyph compose <name>`, which lays the character out again: it moves
  the parts that a person may have placed by hand, or with `--redraw` it
  replaces the drawing;
- `font balance <name>` and `font space <name>`, which change only the
  glyph that they name but work out the change themselves: the finding
  gives no numbers;
- `glyph clear-pen <name>`, which takes away a pen that a person chose;
- a command that changes the whole font (`font space`, `kern auto`, `font
  redraw`), or that adds or removes a glyph.

With `--dry-run`, the commands are named and nothing changes.

`font review` also speaks of the font as a whole under `font`, each
finding with the one command that settles it: kerning made by an older
measure than this tool's waits for `kern auto` (`kerning_waits`), and
outlines last drawn as a whole by another drawing engine than this tool's
(`draw_engine` in `font info` against `version`) are stale: a glyph drawn
again now could come out unlike the one beside it (`outlines_stale`, fixed
by `font redraw`, **Font › Redraw All Glyphs**: every glyph drawn from its
strokes, parts or shapes drawn again by this build, as one undo step,
without replaying the history as `font rebuild` does; it redraws the open
style alone, so each style of a family is redrawn by a run of its own; on
a font that this build drew it changes nothing).
`check` reports the same as a problem (`outlines_stale`): the font file is
built from the outlines as they are stored, so a stale one ships. `font
build --check` refuses such a font, and a plain build names it in its reply
(`outlines_stale`). `check`
also names a ligature whose ink lies outside the cells that it spans
(`outline_outside_cells`).
Composed Han characters that an older layout rule laid out are counted in
one finding (`layout_stale`), fixed by `glyph compose --stale` (**Font ›
Lay Out Stale Han Characters**).

`font redraw` shows what it changes, and `--dry-run` shows it before
anything is written. The reply has a row for each glyph that the engine
draws differently (`changed`), the one that moved furthest first:

- `glyph` and `characters`: its name, and the characters that it stands for;
- `moved`: how far its outline moved, in font units. This is the greatest
  distance from a point of one outline to the other outline;
- `box_moved`: how far an edge of its ink box moved. It is 0 when the
  outline changed inside the box;
- `moved_in`: the pieces in which the outline moved. `own` is what the
  glyph's own strokes and shapes draw; any other word names a part that the
  glyph places. `whole` means that the number of contours changed, so
  loveletter cannot tell the pieces apart;
- `reaches` and `reaches_changed`: how many glyphs are built on it, and how
  many of those come out different too.

A letter whose picture follows a changed part or mark has a row of its
own, and `moved_in` names the part: when the dieresis changes, ä is in
`changed` with `moved_in` `dieresiscomb`, though its own strokes are the
same. The row of the mark counts such letters (`reaches` 12,
`reaches_changed` 12). A mark can also move alone, while the letters that
place it stay as they are (`reaches` 44, `reaches_changed` 0). The rows
describe the font as the whole change leaves it. Two more lists cover the
rest of what the change touched:

- `reached`: the glyphs that the engine draws as it did and that still came
  out different, because loveletter worked them out again from a changed
  glyph (a conjunct after its letter, a composed character after its part).
  Each has `moved`, `box_moved` and the changed glyphs that it is built on
  (`through`);
- `same_again`: the glyphs that the change drew or worked out again and
  that ended as they were.

`--sheet <png>` draws the proof. Each glyph that moved by a unit or more
stands in three pictures: as the font stores it, as the engine draws it
now, and both in one place, where the stored outline is filled grey and the
new one is a black line. The caption above them gives the name and the
numbers. Two glyphs stand in a row. After them comes a row for each changed
glyph that others are built on, with up to six of those others drawn the
third way, the ones that moved first. A page holds eight rows. The first
page is the file that you name, and the next pages are files named after it
(`redraw-2.png`, `redraw-3.png`). `sheet` in the reply names every page
with the glyphs on it, counts the glyphs that moved by less than a unit
and so have no picture (`too_small`), and says in words what the sheet
shows (`shows`). A real run writes the same sheet from the outlines that it
replaces.

In the apps, **Font › Redraw All Glyphs** runs the redraw, and the status
line says how many glyphs it drew again. **Font › More Commands…** lists
the command as well: its form has the sheet's file, **Preview** is the dry
run, and the reply shows the rows of `changed` and the first page of the
sheet.

```sh
loveletter font redraw                                 # draw every glyph again with this build's drawing engine
loveletter font redraw --dry-run --sheet redraw.png    # what a redraw would change: a row for each glyph, and each glyph before and after in the picture
```

In a family of several weights, `font review` also compares the open
style with each style of another weight, under `family`. A heavier style
(Bold is heavier than Regular, by its place on the Weight axis or else by
its name) should draw every glyph with a pen at least as wide as the
lighter style does. Where it draws some glyphs thinner, the review asks
whether that is on purpose (`weight_inverted`, low). Thin pens can read
better in complex characters at small sizes, so the review only asks.
There is one finding for each pair of styles:

- the message names the first glyphs with both pen widths;
- `glyphs` lists every such glyph with both widths;
- the fix draws the first glyph heavier again: `glyph set-pen-scale <glyph>
  --scale <its fraction in the lighter style> --in-style Bold`, or `glyph
  clear-pen` for a glyph with a pen of its own.

The review also counts the whites that each glyph keeps open in both
styles: the holes in its outline that a reader can see. Where the heavier
style keeps fewer, its pen closed whites that the lighter style keeps open
(`whites_closed`, low). Its pen cannot open them, so the parts need more
room. There is one finding for each pair of styles:

- the message names the first glyphs with both counts;
- `glyphs` lists every such glyph, most whites closed first;
- the fix sets those characters in both styles: `render rows <characters>
  --row style:Regular --row style:Bold --size 96 --out closed-whites.png`.

```sh
loveletter --font ~/Fonts/Han/Han.designspace --in-style Bold font review   # `family` names the characters whose whites the Bold closes (`whites_closed`)  # (example)
```

An italic and its upright of the same weight are not compared. The review
compares only the stored pens and outlines, so it draws nothing. It keeps
each style's pens and whites in `style-cache.json` in that style's
`.loveletter` folder, until a file of that style changes. When a style's pens are not kept, loveletter reads
that style while the review of the open style runs. **Font › Check…** lists these findings too, with the
findings about the font as a whole (`layout_stale` among them): such a row
names no glyph, and pressing it opens nothing.

`font review` and `font score` keep each glyph's findings in
`review-cache.json` in the font's `.loveletter` folder. Beside the
findings, the file keeps a stamp of what the glyph's review read: the
glyph, the glyphs that it is drawn from and named after, and the measures
that it is compared with. The next review takes the findings of each glyph
whose stamp has not moved, and reviews the rest:

- after an edit to one ideograph, it reviews that ideograph and the glyphs
  built on it;
- after an edit to a part, it reviews the part and the glyphs that place it;
- after an edit to one letter, it reviews every glyph that is not set on
  the em, because each letter is compared with the others;
- after an edit that moves a median of the Han set, it reviews every
  ideograph.

The reply is the same as the reply of a review of every glyph. The file
also names the build that made it, so the first review by a new build
reviews every glyph again by itself. With
`LOVELETTER_NO_REVIEW_CACHE=1`, the review reads every glyph and keeps
nothing. With `LOVELETTER_TIMING=1`, it says how many glyphs it reviewed
again (`review: glyphs reviewed again`).

A change draws again only the glyphs whose drawing it reaches. Each style
keeps, in `.loveletter/outline-stamps`, what each glyph's outline was drawn
from: a stamp of the drawing (the glyph, the parts drawn into it, the style
and this build) and of the outline. A glyph whose stamps still hold keeps
its outline. So a part's own pen scale costs nothing to the characters that
draw the part with their own pen. The file is only a shortcut: a new build
draws every glyph once and stamps it, and a missing or stale stamp costs a
drawing, never a wrong outline. With `LOVELETTER_DRAW_EVERY_OUTLINE=1`,
every glyph is drawn again; `LOVELETTER_TIMING=1` says how many outlines
were kept and why the others were drawn.

An open reads the glyphs whose files did not change from a packed copy,
`.loveletter/glyph-pack`, and reads only the other files. A style of Sea of
Love opens its glyphs in about 0.1 s instead of 0.9 s. Each packed glyph
keeps the time, size and identity of its file, so a file that another
program changed is read again. The pack is a shortcut like the stamps: a
new build writes it anew, and a font opened only to compare with is never
written to. `LOVELETTER_NO_GLYPH_PACK=1` reads every file.

A letter set apart (Latin, Greek, Cyrillic, in a font that does not join)
whose ink reaches the edge of its advance where the spacing rule wants
white there touches its neighbour in any text: its `sidebearings_off_family`
is medium, not low, and says so. A headline script's letters, a joining
script's forms and a cursive hand run into their neighbours by design and
are left as they are.

Among what `font review` says: a letter that sets darker or lighter than
the rest of its set (`colour_off`: its grey, the share of ink in the band
its set stands in across its advance, is outside the band that text faces
keep their lowercase, capitals or figures within, with the pen scale or the
sides that bring it back; `glyph measure` gives the grey and the letter's
darkest spot under `letter`); a lowercase letter that is thin on one side
(`side_thin`: the stroke that faces its neighbour is thinner than text
faces of the same weight keep it, though its stem is whole, as an `a` with
a light bowl; `glyph measure` gives the thinner side as `side` and
`side_at`, and a bold face may thin a side further than a regular one); a
maths sign
centred off the figures'
middle (`math_off_axis`, with the move that centres it), and a round dot
drawn by hand (an outline, a baked glyph) resting exactly on the baseline
while the round letters dip under it, so beside an `o` it looks perched
(`round_dot_on_baseline`, with how far down it goes; a dot drawn as a
stroke or a shape overshoots by the style's rule on its own).

Three faults a joined hand shows by eye are named the same way, by `glyph
review` and by `font join check` (its `drawing_faults`), each with the
skeleton that answers it: a lead-in or lead-out that ends inside the
letter's own counter instead of on the stroke that closes it, so its end
and the join into it show in the counter (`stroke_end_in_counter`; the fix
ends it on that stroke); a last stroke that runs past the right edge further
than the join's own overlap and reach, which the join replaces in a word and
the letter alone still shows (`tail_past_edge`; the fix cuts the tail at the
edge, or `glyph set-sidebearings` takes it into the advance); and a ligature
drawn from a letter drawn again since the ligature was last edited, so a
word shows two shapes of one letter (`ligature_stale`, naming the letter;
`glyph redraw-ligature` draws it from its letters again).

What shows only at display sizes (200–300 px a em), where the 16 px
legibility check cannot see it, is named where strokes meet: a knob on an
apex or a round end lumping out of the stroke it lands on
(`junction_bump`), legs pinched under an apex or a dent (`junction_notch`),
two strokes' edges a few units off where they should run on as one
(`junction_step`), each with its size in units and pixels and the setting
that answers it: `glyph set-apex` for the one glyph or the style's `apex`
(the fix spells the whole `font set-style --rules`), `glyph set-end` for a
round end, or the skeleton moved. An end that is cut (`butt` or `bare`)
where it lands on another stroke lies inside that stroke's ink, so the
review does not hold it to the font's rule for ends (`terminal_off_rule`):
the fix of a `junction_bump` leaves nothing more to say. In a font that
ends its strokes round, a leg that stops on a line where another stroke
goes on from it past the line (the leg of қ, with its descender) keeps its
round end, and the two strokes turn as one. Where a stroke doubles back over itself
and another leaves from the turn (the flag of a joined r), a round top
standing proud of the stroke that leaves it, with a neck on that side
only, is a `junction_bump` on the shoulder; the fix moves the leaving
stroke's end out to the top's edge.

Two strokes whose ends were drawn to meet and miss each other show a lump
on the corner: one stroke runs a few units past the end of the other, and
its round end stands out beside it (`stroke_ends_miss`, with how far it
runs past and where). The review reports it when the two ends lie within
0.6 of a pen width, the other stroke ends on this stroke's centreline, and
this one runs past it by a pixel at 300 px a em and by no more than a third
of a pen width. The fix is the whole `glyph set-skeleton` with that end
moved onto the other one, so `--fix` runs it. A bar that overhangs by half
a pen width or more (the top of ∏) shows its whole round end and is not
reported.

The numbers behind them: `glyph measure` (one glyph's stems, counters,
sidebearings, overshoot and contrast, and the narrowest width of each of
its strokes; several names or `--all` give a
table of the whole font under `glyphs`, to sort or filter in one call),
`font measure` (their spread across
the font — mean, stddev, median and p10/p90 with the count, plus the
outliers and the measured terminal shapes: the serif share and the mean
flare — or beside a shipping font's vertical metrics, advance spread,
stems, sidebearings, set width, measured overshoot, kerning, the ink's
mass-centre and the measured terminal shapes, each with its percentiles,
with `--against`), `font qualities`
(ten numbers for the font's signature, each measured quality as mean,
stddev, median and p10/p90, plus the ink's mass-centre and the measured
terminal shapes beside the declared terminals; `--detailed` adds
the full p5/10/25/50/75/90/95 fan), `font
distance` (how far from a reference, each axis with the command that moves
it; **Font › Compare With…**) and `font rhythm` (a word's colour, spacing and
counters, with no picture written). `layout` and `shape` say where every
glyph of a line lands; `kern check` and `font join check` find the pairs
worth a look.

### Legibility

`font legibility` measures any script the way a reader meets it: the test
words (built-in Latin, Cyrillic and Han ones, plus `--words`) and every
letter the font draws, alone, in lines of no particular order, are drawn at
`--size` pixels per em (24 by default; below 24 each line is read at three
pixel phases) and read back by the platform's text recogniser, each script in
its own language (zh-Hans for Han, ja-JP for kana; a font that draws kana is
Japanese, so its ideographs are read as kanji; el-GR for Greek; vi-VN for
Latin written with the letters only Vietnamese has; ko-KR, ar-SA, hi-IN)
unless `--languages` (ko-KP reads Hangul as North Korean, the same jamo).
Running text reads
near the ceiling for any font, because the reader's language model fills the
gaps, so `characters` is the honest number: the share of characters read
right alone, and each misread one with what it was taken for and the glyph
to open (`巳 read as 已 2 of 3 times`). `confusables` sets 己已巳, 土士, 未末,
人入八, 千干于, シツ, ンソ, ぬめ, わねれ, るろ and the like side by side. `--against` reads a built font the
same way, beside yours. `--features ss01,salt` sets every picture, in both
fonts, with those features' alternates on, as `layout --features` does, so
a stylistic set is read in place of the default forms; the reply's
`features` says which were on, and a misread letter's `drawn` names the
alternate. A word the reader found no text in at all is not a misreading:
it is listed under `unread`, left out of both scores, and `next_step` says
to read again on a quiet machine (a reader under load gives up on a
picture) before redrawing anything. Alone, a sample of 1,200 characters is
read (the confusable sets always among them; `characters.left_out` counts
the rest), so a reading takes seconds; `--all-characters` reads every one
the font draws (Sea of Love's 21,433 took 43 minutes on a Mac). `--skip-scripts
cyrillic,greek` leaves those scripts' words and characters out.
`--characters 茶菜著` reads only the characters named, every one of them,
and `--set` only those of a template (`cjk-basic`) or a script (`han`).
So a change to one part is read on the characters that hold it, in
seconds. A reader takes a character partly by its neighbours on the line,
so one reading can flip when another character changes. `--rounds 3`
reads every character three times, on lines in a new order each time, and
counts it misread only when most of its readings are wrong. A look-alike
read as its twin in another script (Greek `Α` as Cyrillic `А`) counts as
read: the two are one drawing, and no reader can tell them apart.

Alone, some letters look like a character of another kind: б like 6, З
like 3, l like 1. A person tells them apart by the script around them. So a
character misread alone is read once more inside a word that makes no
sense, between two letters of its script that read right alone (`кбр` for
б). The word tells the reader the script and gives no hint of the letter.
A character read right there counts as read and is listed under
`characters.read_in_context` with how it was read alone;
`characters.alone_score` keeps the score from before. Ideographs are read
alone in solid lines already, as Han is set, so they get no word. In a font
whose letters join, a word would draw another form, so a joining letter
gets none either.

Some characters the reader misreads in every font: Apple Vision reads a
hard sign `Ъ` in a word that makes no sense as `Ь`, in Arial too. So a
character still misread is read once more, the same way, in the system's
own font for its script (Helvetica or DejaVu Sans, Hiragino or Noto Sans
CJK). If the reader misreads it there as well, the fault is the reader's.
The reply lists it under `characters.reader_cannot_tell`, and the score
leaves it out. The `--against` font is not used for this check, because it
may be an earlier version of the same font with the same flaw.

```sh
loveletter --font ~/Fonts/Han/Han.designspace font legibility --all-characters --skip-scripts latin   # every ideograph alone, no Latin  # (example)
loveletter --font ~/Fonts/Han/Han.designspace font legibility --characters 茶菜著薄   # only these, read alone  # (example)
loveletter --font ~/Fonts/Han/Han.designspace font legibility --words 明天 中国 时间 --size 16   # (example)
loveletter --font ~/Fonts/Han/Han.designspace font legibility --size 12 --against "/System/Library/Fonts/Hiragino Sans GB.ttc"   # beside a system face  # (example)
loveletter font legibility --features ss01 --size 16  # the stylistic set read in place of the default forms  # (example)
```

A text recogniser reads the characters it knows; for the thousands of rare
ideographs a font composes it reads nothing. `font likeness --against <built
font>` compares every character with the same character in a shipping face
instead: each drawn small, cropped to its ink, blurred until the weight of
its strokes no longer counts, and the two correlated (1 for the same
drawing). Two shipping faces of different design fall under the floor of
0.45 for one character in a thousand, so a character under it is built from
the wrong parts, squeezed to a speck, or drawn wrong. The reply counts the
characters `compared` and those the reference lacks, gives the `median` and
how many are `below_floor`, lists the `--top` least alike first, and names
the command that shows them beside the reference. `--script han` keeps to
one script. It changes nothing.

```sh
loveletter --font ~/Fonts/Han/Han.designspace font likeness --against "/System/Library/Fonts/Hiragino Sans GB.ttc" --script han --top 20   # (example)
```

`font compare` sets every character beside the same character in other
fonts, so that a person or an agent sees how far the font's drawing is
from published faces. No one font draws every script, so `--against`
names several fonts in the order to try them: a font file, a loveletter
font, or an installed font by its name (`Hiragino Sans GB`, `Geeza Pro`).
Each character takes the first of them that draws it. With no
`--against`, the platform's own text faces for the template scripts are
tried.

loveletter asks the system's font service for the file of a named font:
Core Text on macOS, fontconfig on Linux, DirectWrite on Windows. So it
finds every face that apps can use, wherever its file lies. On macOS,
PingFang SC lies outside the Fonts folders. On Windows, only DirectWrite
knows a family by its name in another language (`微软雅黑`). A name is a
family (whose regular face comes first), a family and a style (`Hiragino
Sans GB W6`), or a full or PostScript name (`HiraginoSansGB-W3`). loveletter looks for a name that the service does
not know in the font folders. It refuses a named font whose outlines it
cannot read, and says which table holds them. Recent macOS keeps the
outlines of PingFang SC in Apple's `hvgl` table, so loveletter refuses it
there. Without `--against`, loveletter skips a default face of that kind.

A loveletter font is a `.designspace`, a `.ufo`, or a folder that holds
one, such as a copy of this font before a change. loveletter reads it
without taking its lock and writes nothing into it. It reads the style
of the same name as the font's, else the copy's first style.

Four measures say how different two drawings are, each from 0 (the same)
to 1:
- `shape`: one less the likeness above;
- `weight`: how much darker or lighter it is;
- `proportion`: how much wider against its height;
- `size`: how much taller or shorter on the em.

`difference` weighs the four together, the shape most, and orders the
`rows`, most different first (`--least-first` turns the order round).
`--set` keeps to a template's characters (`cjk-basic`, `arabic-basic`) or
a script's (`han`). `--sheet` writes the listed pairs as a picture: each
character beside its reference, and under each pair a bar as long as
their difference. The reply names the `fonts` used and how many
characters each gave, the names `not_found` (a default face that is not
installed or cannot be read), and the characters that no font draws
(`no_reference`). It changes nothing. **Font › Compare
Characters…** shows the same list and sheet.

```sh
loveletter --font ~/Fonts/Han/Han.designspace --dry-run font compare --set han --top 40   # the platform's faces, most different first  # (example)
loveletter --font ~/Fonts/Han/Han.designspace font compare --against "Hiragino Sans GB" --against "Heiti SC" --set cjk-basic --sheet ~/compare.png   # (example)
```

A text recogniser was trained on the usual fonts. It reads a familiar
shape well even where the drawing is off. A reader who reads by eye, such
as a person or a language model, sees only what the picture shows. `font
reading sheets` writes sheets for such a reader. Each character asked
for (a string, `--characters-file`, or `--set`) is set once at `--size`
pixels per em (64 by default). The characters stand in a shuffled order,
ten to a row and eight rows to a sheet, and each row has a number in grey.
The sheets go into `<dir>/a`. With `--against`, the same characters are set
in a reference font into `<dir>/b`, in another order, so that a reader
cannot carry a reading from one set to the other. Each character takes the
first named font that draws it. A character that no reference draws is
left out of both sets. The folder names do not say which font a set shows.
`<dir>/key.json` records which character stands where, and which font drew
each set: its path, and for a loveletter font its style. Keep the key from
the reader. `--seed` gives another order. The reply carries a `reader_brief`
to pass on with the sheets. The brief asks the reader to write each
character in the form that the sheet shows: simplified, traditional or a
variant. The score counts 門 written for 门 as a misreading.

The reader answers each set in a text file, one line per row: the row's
number, then its characters in order (`3<tab>巳己` or `Row 3: 巳 己`).
`font reading score <dir>` scores the answers that `--font-answers` and
`--reference-answers` name. Each flag takes one or more files, so the
answers of several readers go after one flag. Spaces and the punctuation between characters
are dropped, unless the set holds them. Each character is scored by its
place in its row:
- a row whose answer has a different number of characters is listed under
  `uneven_rows`. The score lines that answer up with the row by the fewest
  changes, so a skipped character costs only itself. Its entry names the
  characters that the reader skipped (`skipped`, each read wrong) and the
  extra characters of the answer (`extra`, which count neither way);
- a row with no answer counts neither way (`unanswered_rows`);
- with both sets, `comparison.faults` lists the characters read right in
  the reference and wrong in the font, with what the font's was read as;
- `comparison.reverse` lists those read right in the font and wrong in the
  reference.

To judge a change, read the same characters before and after it. The
reference is then another version of the font, drawn by the same code as
the font:
- `--against` names a loveletter font, such as a copy of the font kept
  before the change. `--against-style` names the style to read; without
  it, loveletter reads the style of the same name as the font's, else the
  copy's first style. loveletter reads the copy without its lock and
  writes nothing into it;
- `--before <n>` sets the reference in the font as it stood `n` changes
  ago, from its history.

The reference's set shows the font before the change, and the font's set
shows it after. The score then adds `comparison.before_after`. It names
the two versions (`before`, `after`) and counts the characters that the
change made harder to read (`worse`: read right before and wrong after,
the `faults`) and easier (`better`: the `reverse`).

`--change <id>` reads a change by its number in `history`. loveletter
then picks the characters to read:
- the characters of the glyphs that the change wrote. An outline that a
  glyph's strokes or parts draw again does not count. So a redrawn part
  counts as written, and the characters built on it do not;
- up to `--sample` (60) of the characters built on those glyphs, the most
  common first. The order is the font's own frequency list, else the
  8,105 characters of the 通用规范汉字表.

The reference shows the font before the change, and the font's set shows
the font right after it. `--since <id>` reads that change and every later
one, and the font's set shows the font as it stands. With `--against`,
the reference is the fonts named instead. Characters named as well
replace the ones that loveletter picks, for a second read of a change's
faults. The reply's `change` names the changes, the glyphs written, the
characters written and the users read, and the key records the change.

`font reading read <dir> --reader <command>` reads the sheets and scores
them in one command. loveletter ships no reader of its own. The reader is
any command that reads a picture and prints text, such as the
command-line tool of a language model. loveletter runs it through `sh -c`
(on Windows `cmd /C`, where it names the sheet as `%LOVELETTER_SHEET%`),
once per sheet:
- the command gets the brief and the sheet's path on its standard input;
- its environment holds the same: `LOVELETTER_SHEET` (the picture),
  `LOVELETTER_BRIEF`, and `LOVELETTER_ROWS` (the rows on the sheet,
  `9-16`);
- it prints one line per row, as the brief asks.

loveletter reads `--parallel` sheets at a time (4). It stops a reader
that takes longer than `--timeout` (600 seconds). A sheet whose reader
fails, stops, or prints no answer for the sheet's rows is tried once
more, and a sheet read on its second try says why the first failed
(`first_try_failed`). A sheet that fails twice goes under `failed`, with
the reason.
loveletter saves each sheet's answers as soon as they come, in
`<dir>/answers/a/sheet-01.txt` and on. So a run that stops loses
nothing, and the next run reads only the sheets that have no answers;
`--again` reads them all. Each sheet read prints a line on stderr. The
reply gives the sheets read, those that failed, and the score. `settings
set reader <command>` saves a reader for the runs that leave `--reader`
out.

A read stops early in these cases:
- Ctrl-C, SIGTERM or SIGHUP (a closed terminal); on Windows Ctrl-C,
  Ctrl-Break, or a closed console;
- with `--stop-when-input-closes`, its standard input closes. The apps
  pass the flag and hold the input open while they read. Without the flag,
  the input stops nothing, because many tools close a command's input at
  once.

loveletter then stops every reader, and every process that a reader
started: each reader runs in a process group of its own (on Windows, a job
object). The reply is the
error `stopped` (exit 9). Its hint says how many sheets still have no
answers. The answers saved so far stay.

`font reading score <dir>` without answer files scores the answers saved
in the folder. To score a read by hand the same way, save its answers in
`<dir>/answers/a` and `<dir>/answers/b`. Each folder then holds one read.
A reader's verdicts on hard characters often flip on a second read. So
`font reading score` takes the folders of several reads of the same
characters and scores them together under `reads`:
- `confirmed` lists the characters that every read of the font misread,
  two reads or more, and that every read of the reference read right.
  Each lists what every read took it for. The surest come first: those
  that every read took for the same other character (`same_each_time`);
- `read_once` lists the faults that only one read has, still to read
  again;
- `noise` lists the characters read right in one read of the font and
  wrong in another: the reader's noise, not a fault of the font;
- `font_agreement` counts the characters read more than once, how many of
  them flipped (`flip_rate`), and the share of misreadings that did not
  repeat (`misreadings_that_flipped`).

After a read with faults, the next step gives the commands of a second
read: the faults on new sheets, with the next seed and the same
reference. After several reads, it opens the surest fault and names the
characters that still need a read.

A first read can leave the reference out. Its score then lists the
misread characters, and the reply's `next_step` gives the commands of a
control read:
1. `font reading sheets` with `--against` sets only the misread characters,
   in the font into `<dir>-control/a` and in the reference into
   `<dir>-control/b`, at the first read's size.
2. A reader reads both sets, each in its own session.
3. `font reading score <dir>-control` scores that read on its own.

Both sets of a control read hold the same few characters on sheets of the
same size, so the reader reads each with the same care. A reader who reads
one short sheet gives it more care than the fortieth long sheet of a first
read. So a reference set read alone, beside a long read of the font, reads
better for that reason alone, and the score counts the reader's slips (申
read as 由, 五 as 互) as faults of the font.

`--reference-only` still sets the misread characters in the reference
alone. `font reading score` with both folders then scores each set against
the folder that holds it, and `comparison` covers the characters that both
reads answered. When the font's set is longer than the reference's, or was
drawn at another size, the reply adds `conditions`. That note says how the
two reads differ and gives the command for the fair read, and `next_step`
points to it.

Neither command changes the font, and scoring does not read it.

In the app, **Font › Blind Reading…** runs the three commands. Its sheet
takes what to read (**These characters**, **The characters in a file** or
**A set of characters**), the reference (**Another font**, with its
**Style**, or **Changes ago**), **Only the reference's set**, the size, the
seed and the folder. **Write Sheets** writes the sheets and says where they
are; **Show Folder** opens that folder, and the reader's brief stands below,
ready to copy. **Score** takes the folder (filled in after a write), the
folders of other reads, and the answer files of each set, separated by
semicolons. It shows how many characters of each set were read right, the
faults, and for a read before and after a change, how many characters the
change made harder or easier to read.

The sheet also reads a change and runs the reader:
- **Read** takes **The characters of a change** or **The characters of
  changes since**, with the change's number from the history, and
  **Sample** (`--sample`). A change sets its own reference, the font
  before it, so **Changes ago** is off. After **Write Sheets**, the sheet
  says how many glyphs the change wrote and which characters built on
  them it set;
- **Reader** holds the reader command, which the settings keep (`settings
  set reader`). **Read Sheets** runs `font reading read` on the folder,
  and the status line counts the sheets that have answers. **Close** stops
  a read and every reader that it started; the answers saved so far stay.
  The app runs the command with `--stop-when-input-closes` and holds its
  input open, so a read also stops when the app quits or crashes;
- **Score** with no answer files scores the answers saved in the folders.
  **Other reads** takes the folders of other reads of the same
  characters, separated by semicolons, and the sheet then shows each read,
  the faults that every read confirms, and the reader's noise.

On Linux, Enter in a field presses the button of its part of the dialog.
While **Read Sheets** runs, a bar fills as the sheets get their answers. A
short notice at the foot of the main window says when **Close** stopped a
read.

```sh
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets --characters-file han.txt --against "Hiragino Sans GB" --out ~/reading --seed 3   # (example)
loveletter font reading score ~/reading --font-answers a.txt --reference-answers b.txt   # (example)
loveletter font reading score ~/reading --font-answers reader1.txt reader2.txt reader3.txt   # several readers' answers to the font alone  # (example)
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets "己巳门" --against "Hiragino Sans GB" --out ~/reading-control   # a control read of the misread characters, both sets  # (example)
loveletter font reading score ~/reading-control --font-answers control-a.txt --reference-answers control-b.txt   # (example)
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets "己巳门" --against "Hiragino Sans GB" --reference-only --out ~/reading-reference   # the reference alone; the score notes the unlike conditions  # (example)
loveletter font reading score ~/reading ~/reading-reference --font-answers reader1.txt --reference-answers control.txt   # (example)
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets --characters-file han.txt --before 3 --out ~/reading-change   # the font before and after its last three changes  # (example)
loveletter --font ~/Fonts/Han/Han.designspace --in-style Bold font reading sheets --characters-file han.txt --against ~/Han-before --out ~/reading-change   # Bold, against the copy's Bold  # (example)
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets --change 412 --out ~/reading-412   # what change 412 wrote and 60 characters built on it, before and after  # (example)
loveletter font reading read ~/reading-412 --reader 'my-reader "$LOVELETTER_SHEET"'   # (example)
loveletter --font ~/Fonts/Han/Han.designspace font reading sheets "己巳" --change 412 --seed 2 --out ~/reading-412-2   # a second read of its faults  # (example)
loveletter font reading read ~/reading-412-2 --reader 'my-reader "$LOVELETTER_SHEET"'   # (example)
loveletter font reading score ~/reading-412 ~/reading-412-2   # both reads together: confirmed faults and the reader's noise  # (example)
loveletter settings set reader 'my-reader "$LOVELETTER_SHEET"'   # (example)
```

Apple Vision does not read while the Mac's screen is locked: a reading
then says so at once (`font legibility` fails with the reason, `font join
check` reports legibility `unavailable`), and a reader that stops answering
mid-run ends in a plain error within seconds of the watchdog, not a hang.
On Linux, Tesseract needs `tesseract-ocr-chi-sim` for Chinese, `tesseract-ocr-jpn`
for Japanese, `tesseract-ocr-kor` for Korean, `tesseract-ocr-hin` for
Hindi, `tesseract-ocr-ell` for Greek and `tesseract-ocr-vie` for
Vietnamese. On Windows, each language needs its recogniser from Settings
([Windows](#windows)). Apple Vision has no model for Greek. It would read
Greek as Cyrillic or Latin and not say so. So loveletter first asks the reader which
languages it reads (`loveletter-ocr --can-read el-GR`). It leaves out the
words and characters of a script that the reader cannot read, and lists
that script under `not_readable`. To read Greek, read the font on Linux.
A Mac keeps the answer until macOS is updated, since Vision's languages
come with macOS. Linux and Windows ask on every reading, which takes a few
milliseconds there: a language added in Windows Settings brings its
recogniser at once.

The first reading on a Mac can take minutes: Apple Vision prepares its text
model once for the reader's code-signing identifier, and a reading ended
before then makes the next one start the preparation over. Every build of
the reader carries the same identifier, `loveletter-ocr`: a build that
carries cargo's name signs its own file with `codesign` and starts over from
it the first time it runs, so a new build (a branch with other dependencies,
an instrumented test build) brings no second preparation. The reader sees the
preparation in Vision's model cache, which names the reader that it prepares
for. While the preparation for it is under way, a reading gets five times
the usual allowance, each step of the preparation starts its clock again,
and a reading that still runs out of time says that the model is not ready.
So the reader takes care of it itself: one
reading at a time on the machine, whoever starts it (the CLI, either app,
the tests, another person's run); a reading that finds another under way
says "waiting for another reading to finish" and waits instead of starting
a second preparation, and the wait is not counted against it.
`loveletter-ocr --warm` prepares the recogniser without a picture (with five
times the usual allowance) and says `{"ready":true,"seconds":…}`; `font
legibility` warms it before it reads, and the macOS VM run warms this Mac's
reader before the suite starts.

`loveletter-ocr` writes its words for people on stderr. Beside them, on
lines of their own, it states each step for the program that runs it, as
one JSON object:

- `{"state":"waiting"}`: another reading has the machine's turn;
- `{"state":"reading"}`: its turn came, or the preparation of its model
  ended;
- `{"state":"preparing"}`: Vision took a step in preparing its model for
  this reader;
- `{"state":"stopped","reason":"…"}`: it gave up, and it exits with status
  3.

The reason is `locked` (the screen is locked), `preparing` (Vision is
preparing its model for this reader), `compiler_runs` (Apple's model
compiler runs, for whom the reader cannot tell), `busy` (nothing else holds
the reading up) or `unknown` (a check gave no answer). `font legibility`,
`font join` and the apps conclude from the reason and never from the words,
and their error names it in `details.recogniser`, as does that of `font
import-glyphs`. They time a reader from its last sign of progress: a
picture read, its turn, or a step of the preparation, after which it gets
five times the allowance.

While it reads, `font legibility` (and `font join`) says on stderr what the
recogniser does: each state, and the pictures read, at most once a second
(`text recogniser: 12 of 400 — reading`). A reading that waits minutes on a
busy Mac then shows that it moves.

Every picture read is remembered. The reader's reply is kept on this
machine under the picture's pixels, its language and the reader that read
it (`~/Library/Caches/Loveletter/readings` on a Mac,
`~/.cache/loveletter/readings` on Linux, `%LOCALAPPDATA%\Loveletter\readings`
on Windows), so a reading of an unchanged font
reads no picture again, and a change is read only in the pictures it
changed. On a Mac such a reading does not even start the reader. On Linux
and Windows it starts the reader only to ask which languages it reads.
`LOVELETTER_READINGS_DIR` keeps the readings elsewhere, and empty turns
the memory off; delete the directory to read everything afresh. A reading not used for sixty days is dropped.

`glyph review` carries the same reading for one glyph, beside what it
measures: its `legibility` says in words how the recogniser read it in the
test words that set it (a joined form in the words that draw it) and alone
(`s reads as s in 2 of 2 test words; alone, s reads as s 1 of 1 times`).
The pictures are the ones `font legibility` draws, so a glyph either one
has read is remembered and an unchanged glyph asks the reader for nothing.
A misreading is a finding: `misread_in_words` (medium: `s read as 3 in
hillside`) and `misread_alone` (low: read as something else in most of its
readings alone, with no word to guess from), each fixed by redrawing the
glyph and reviewing it again. Where nothing can be read, the review still
answers, and `legibility.skipped` says why: no reader on this machine, the
Mac's screen locked, or a glyph no test word sets (a full stop). `font
review` reads nothing: reading a whole font is `font legibility`.

```sh
loveletter glyph review s                              # what it measures, and how it reads  # (example)
```

### Proof after every change

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font proof                                  # every join, capital before lowercase and punctuation, every style, at 16 and 48 px
loveletter glyph set-sidebearings o --left 40          # any change
loveletter font proof                                  # names the pairs that moved, with pictures of them
loveletter font proof --last                           # what the last change moved, drawing nothing
loveletter font build --out Hand-1.0.ttf               # the release as it shipped
loveletter font proof --against Hand-1.0.ttf --top 20  # the 20 pairs that differ most from it, with pictures
```

`font proof` sets the whole font the way a person checks it by eye: every
lowercase pair (in a joined font, every join), every capital before every
lowercase letter, the script's other letters and its punctuation between
words, per script the font covers (a Han font: its most frequent characters
and the pairs that most often stand together), for every style, as PNG pages
at a reading size (16 px) and a large one (48 px). The pages live in the
font's `.loveletter/proof/` folder, never in the UFO. The next proof says
which items and glyphs changed since the last, each with its cell on every
page, and draws a picture per changed page in `.loveletter/proof/diff/`:
unchanged cells faded, changed ones framed in red, ink that went red and
ink that came blue. Only the cells whose text, glyphs or places moved are
drawn again, so a proof after a change takes a fraction of a second, and one
after no change draws nothing. In the app, **Font › Proof…** (⌥⌘P, Ctrl+Alt+P)
shows the latest pages with the changed pairs listed and framed, and proofs
again by itself after every change while it is open; there is no setting.

`font proof --against <ttf|otf|ttc>` is the same proof against a built font
instead of the last proof: the family's last release, say, to see what an
engine change did to it. The same items are set in both — the built font by
a text engine, with its own kerning, ligatures and joins — beside the style
the built font's name table names (`--in-style` picks one), and every item is
ranked in `changed` by `share`, the share of its ink that differs at 48 px,
top first (`--top <n>` keeps that many; `against.changed_count` is the
whole). An item counts as changed when more than 3% of its ink differs,
twice what rounding to the built font's units comes to (`against.floor`,
and `against.largest_unchanged` says how close the rest came), so an
unchanged release reports nothing. The pages and a picture per page that differs live in
`.loveletter/proof/against/`, each captioned: red is ink only the built font
has, blue ink only this font has. Items the built font cannot set and
characters only it maps are listed (`against.missing`,
`against.reference_only`), never refused, so two builds with different glyph
sets still compare. In the app, the Proof sheet's **Built font** field
(Choose…) proofs against that file instead, after every change too, until
the field is cleared.

### The same text in several fonts

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter render rows "Hamburgefonstiv" --out styles.png              # every style of the family, one row each
loveletter --in-style Bold render rows "Hamburgefonstiv" --row style --row before:1 --out change.png   # Bold now, and Bold before its latest change
loveletter render rows "Hamburgefonstiv 永" --row style:Regular --row style:Bold --row "font:Helvetica Neue" --row "font:Hiragino Sans GB" --size 32 --out against.png   # (macOS)
loveletter render rows "Hamburgefonstiv" --row style --row "font:Demo-before.designspace#Bold" --out copy.png   # a copy of the font, in its Bold  # (example)
loveletter render rows "Hamburgefonstiv" --row "font:../wlay_before=before" --row "style=after" --out pair.png   # a copy captioned "before" over the font now, captioned "after"  # (example)
loveletter render rows "Hamburgefonstiv" --row "before:1=before" --row "style=after" --out change-captioned.png   # the open style before its latest change and now, each with the caption given
```

`render rows` sets one text in rows, one row per source, top to bottom in
one picture. Every row has the same size in pixels (`--size`, 48 by
default) and sits under a small caption that names its source. A source is
one of these:

- `style:<name>`: a style of the font as it is now. `style` alone is the
  open style, the one that `--in-style` picks.
- `before:<n>`: the open style as it stood n changes ago. loveletter reads
  it from the history and writes nothing.
- `font:<path or name>`: another font. It is a loveletter font (a
  designspace, a UFO or a folder; `#Bold` picks its style), a built font
  file (`.ttf`, `.otf`, `.ttc`), or an installed font by its name, as Font
  Book, `fc-list` or the Fonts page of the Windows settings shows it. A
  built font sets the text by its own tables, as a text engine does.

The caption names the style, how many changes ago, or the other font. A
font on disk is also named by the last part of its place: a loveletter font
by its folder (`Demo Regular (wlay_before)`), a built font by its file.
When two rows would read alike, as two copies in folders of the same name
do, the captions name more of their places. To give a row a caption of
your own, put `=` and the caption after its source:
`font:../wlay_before=before`.

With no `--row`, every style of the family is a row. A newline starts a
line in every row, and `--width` wraps each row at that many pixels. The
reply lists each row with its `source`, its caption (`label`), its `kind`
(`style`, `before`, `loveletter` or `built`) and the file that it was read
from. It also gives each row's `layout_sha`, the digest that `render text`
gives for the same line in the same font: two rows drew the same thing
exactly when their digests are equal. `missing` names the characters that
a source does not draw, and `lines` gives each line's baseline in pixels.

In the app, **Font › Compare Text…** (⌥⌘C, Ctrl+Alt+C) opens a window that
runs this command. It starts with a row for every style. A person types
the text and the size, adds a row (a style, **Changes ago** with a number,
or **Another font** with a file from **Choose…** or an installed font's
name), with a caption of their own in **Caption** if they like, and removes
a row with its **Remove** button. The window sets the rows
again after each of these, and after every change to the font, whoever made
it. The window stays open beside the font while a person edits it.

## Ship it

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font build --out Hand.ttf --budget 300KB    # warns, naming the feature that takes the most, with numbers
loveletter font build --out Hand.woff2                 # the web font a page loads: WOFF2 made from the TrueType (.woff for older browsers)
```

`font build` (**File › Export…**) writes TrueType: one style to a file
(`--in-style` names the style of a family), every style of a family into a
folder, or, when `--out` names a `.ttf` file, every style of the family to
that stem with each style's name added before the extension (`--out
out.ttf` builds `out-Regular.ttf`, `out-Bold.ttf`, in the family's order);
`--variable` builds every master into one file. `--check` builds and checks
the result. It says how big the file
is (`size.bytes`, and `woff_bytes` compressed as a web server sends it),
where the bytes went (letters, join forms, variants, alternates, Han
characters, hinting, layout rules), and warns when the file outgrows the
budget: 500 KB unless `--budget` names another (a Latin text face is
usually 50 to 150 KB; 500 KB is about a second of a slow mobile connection
for one style). The warning names the feature that takes the most, with its
glyphs and bytes, and what to do about it. Nothing is stored; the app's
**Export…** shows the same size and warning. A style that did not change is
compiled once: the compiled font is kept in the font's `.loveletter/built/`
with a stamp of the style's files and of this build of loveletter, and
every command that compiles the style reads it (`font build`, `font
release`, `font release-web`, `font specimen`, `font proof --against`,
`shape`). The reply says so in `reused_build`. Any change to the style
compiles it again, and `LOVELETTER_NO_BUILD_CACHE=1` compiles afresh for
one run. An `--out` ending in `.woff2`
or `.woff` writes that web font, made from the TrueType the build writes
into the font's `.loveletter/web/` (nothing lands beside it): WOFF2 holds
every table in one Brotli stream (quality 11), the outlines under the
WOFF2 glyph transform, which takes about a seventh off (a browser rebuilds
every glyph exactly, and every other table byte for byte; under half the
TrueType), WOFF each table zlib-compressed. The reply gives `format`, the file's
`bytes` and `truetype_bytes`; the budget is the TrueType's. The app's
**Export…** has the same choice as a **Format** menu (TrueType, WOFF2,
WOFF), which sets the file name's extension: the extension is what is
written. `font build` refuses an `.otf` or `.ttc` name rather than write
TrueType under it.
A build also looks for an older copy of the same family and style
installed on the system — on macOS in the Fonts folders of your Library and
of the computer, where Font Book puts them; on Linux among every font
fontconfig serves; on Windows in the Fonts folders of Windows and of your
account — since apps and browsers that find a font by its name show that
copy instead of the new build, or of a web font of the same name.
The reply names each one under `installed_older` (its file, its version,
the day it was built) and says in `next_step` how to take it away; the
app's **Export…** keeps its sheet up with the same warning on its result
line. `LOVELETTER_INSTALLED_FONTS` names the folders to look in instead
(separated by `:`, on Windows by `;`), for an agent that installs fonts
elsewhere. With it set, `font compare`, `font reading sheets` and `render
rows` also look for installed fonts in those folders only, and ask no font
service, and `kern reference` reads its references there.
The layout rules (`features.fea`) are generated from the font's data when
it is saved; a build compiles the rules this loveletter writes, so a font
last saved by an older one gets the newer joins and ligatures without being
edited, and it refreshes the stored rules to that same code — the one
derived file a build writes, so the UFO on disk never misleads.

Builds ship fitted curves with on-curve extrema, TrueType hints written from
the skeleton (stems and zones the drawing already knows) and a `gasp` table;
variable builds keep every counter open across masters. `font hint check`
names the stems and zones each glyph was hinted by, and `font hint preview`
draws a glyph's pixels unhinted and hinted at 11 to 16 px (**Font ›
Hinting Check…**); `--no-hint` builds without hints.

The hints put the tops and bottoms of letters on whole pixels. Where the screen
smooths edges up and down, as Linux does, strokes keep the width that was
drawn, so no letter of a word looks bolder than the others. Where it does not,
strokes become a whole number of pixels wide.

### Release

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font set-info --designer "A. Designer" --designer-url https://designer.example --manufacturer "Example Type" --manufacturer-url https://type.example   # who made the font and where to find them (name IDs 9, 12, 8 and 11)
loveletter font release-check                        # what a foundry's gate would refuse: names, version, style bits, line heights, glyph names, marks, kerning, licence, each with its fix
loveletter font release --out ~/Fonts/Hand/release --license ofl   # every style's TTF, WOFF2 and WOFF, each TTF zipped with OFL.txt, hand.zip with them all, and release.json describing the folder
```

A glyph may be named as it reads well in the source (`a-cy`, `zero-ar`),
and PostScript takes only letters, digits, periods and underscores. The
build names such a glyph by its code point (`uni0430`, with its suffix
kept: `uni0430.sc`), or with the offending characters made underscores
where no code point names it; the UFO's `public.postscriptNames` carries
the map, and every reply and hint still speaks of the source's names.

`font release-check` reads the family as a foundry's gate reads it before
the fonts go out, and writes nothing. It builds every style and reads the
built files for what the font stores refuse: a family name or version that
differs between the styles; style bits (bold, italic, regular) that say
something other than the style's name; a weight class off the style's place
on the Weight axis; line heights that differ between the typographic and
the hhea tables, or between the styles, so text jumps when the style
changes; a line that Windows would set taller than the Mac does; `.notdef`
not first; a glyph name that PostScript refuses; a mark
that `GDEF` does not class as a mark; a kern wider than a quarter of the em;
a copyright, licence or licence address not stated; a version under 1.000;
and, in a variable font, axes that no `STAT` table names. Each finding
names its style, its code, what is wrong in plain words and the command that
answers it, and `counts` sums them by code. A fresh font from a template
passes once `font release --license ofl` has stated its licence and
version.

`font release` builds the family for handing out: every style's TrueType
into the folder (made if missing), each TTF zipped with the licence's
`OFL.txt` (the licence under the font's own copyright line, so the file
names its holder), and the whole family zipped once, named after it with its words
lowercased and hyphenated (`hand.zip`, `lords-connected.zip`): every style's
TTF with `OFL.txt`, the file a site serves. Each style's row counts its
`characters` (the cmap) and `glyphs`, for a page about the font to quote.
The folder describes itself: `release.json` beside the files lists the
family, its version (when every style says the same one), each style with
its TTF, WOFF2, WOFF and zip and their sizes in bytes, its characters, glyphs and
the licence it says, and the family's zip with its size — what a site or a
publishing script reads, so the numbers a page quotes come from the folder
it serves rather than from a reply copied by hand.
`--license ofl` sets the licence a style does not yet say — the SIL Open
Font License 1.1, its URL, version `1.000`, and a copyright read off the
font's designer (or its family) — as one undo step per style; run again with
nothing left to set, it records nothing. Every build already marks a font
installable (fsType 0). Beside each TTF are its WOFF2 and WOFF, the web
fonts `font build --out <name>.woff2` writes.

### Release for the web

A site needs only the characters that its pages hold. `font release-web`
builds every style as `font release` does. Then it cuts each style down to
the characters that the chosen languages and the site's own pages use.

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
printf '<p title="Ёлка">Hello — «мир», 你好</p>\n' > ~/Fonts/Hand/index.html
loveletter font release-web --out ~/Fonts/Hand/site --languages en,ru --characters-from ~/Fonts/Hand/index.html   # Hand-Regular.woff2 and hand.css, cut to these characters
loveletter --dry-run font release-web --out ~/Fonts/Hand/site --languages en,ru,zh-Hans --characters "→ ⋯" --slices   # what each style lacks, and the files that it would write
loveletter font release-web --out ~/Fonts/Hand/site --languages en,ru,zh-Hans --the-rest rest   # also Hand-Regular-rest.woff2: every other character, in the face "Hand Regular Rest"
```

`--the-rest <tag>` writes what the cut leaves out as a second file for each
style, in a face of its own (`Hand-Regular-rest.woff2`, the face "Hand
Regular Rest"). A page that shows the whole font links that face; the
site's own pages never download it.

The characters come from these sources:

- `en`: the printable ASCII characters, the Latin-1 letters and signs that
  English borrows (café, résumé, £, ©), Œ œ, the typographic quotes and
  dashes, and common signs (€ ™ † • … ‰ ′ ″ −). The set follows the
  Unicode CLDR's exemplar characters for English.
- `ru`: the printable ASCII characters, А to я with Ё ё, the stress mark,
  « » „ “ — – … № and ₽, after CLDR's exemplar characters for Russian.
- `zh-Hans`: the 3,500 characters of level 1 of the 通用规范汉字表 (2013),
  the state standard's characters in common use. loveletter ships them
  from Unihan's `kTGH`. The CJK punctuation, the full-width forms and the
  vertical forms come with them. Level 1 holds nearly every character of
  modern running text, and a site's pages name the rarer ones that it uses.
- `--characters <text>`: characters typed on the command line.
- `--characters-from <path>`: a site's files or folder. loveletter reads the
  text of HTML pages and the attributes that a reader sees (`alt`, `title`,
  `placeholder`, `aria-label`), Markdown and text files, and the text that
  CSS writes with `content:`. It skips scripts, styles and comments, hidden
  folders and `node_modules`. Repeat the flag to name several.

The cut keeps every glyph that a kept character reaches. These are the
forms that substitutions put in its place (local, vertical and alternate
forms, small capitals, figures, ligatures whose parts are all kept), and
the parts that a composite glyph is built from. Kerning, mark positions and
contextual spacing stay for every pair of kept glyphs. The cut also keeps the
parts that a text engine splits a character into (Bengali ো is ে and া), so
that no browser draws an empty box for a part. The names, the
licence, the line metrics and the hinting stay as they are. The glyph
names are left out, because no browser reads them. A character that a
style does not draw is listed in the reply (`missing`), never drawn.
`missing_from_files` names those of them that the site's pages use: a
reader sees them in a fallback font.

The folder holds each style as `<Family>-<Style>.woff2` and a stylesheet
named after the family (`hand.css`, `sea-of-love.css`). The stylesheet has
an `@font-face` rule for each file, with these lines:

- `font-weight` and `font-style`, read off the style's name;
- `font-display: swap`;
- a URL relative to the stylesheet;
- a `unicode-range` that holds the file's characters.

A range runs over the code points between two of the file's characters
when no other file of the same style holds one of them, across at most
256 code points. So a style in one file gets a rule a few ranges long,
and a browser still downloads a slice only for its own characters. The
browser sets only the characters that a file draws: any other character
in a range falls back to the next font.

Link the stylesheet from the site's pages, or copy its rules into the
site's own.

`--slices` splits the Han characters into files of 200, with every other
character in one base file. Each file gets a rule of its own, so a browser
downloads only the files that hold a page's characters. The characters
that the site's pages use come first, the characters of the same pages
together. The rest follow by how often Chinese text uses them (Unihan's
`kHanyuPinlu` counts). Slicing is not the default. One file per style drops
into a site as one rule does, and kerning between characters in two files
is lost. A page in English or Russian gains the most: it downloads the base
file alone.

Each style's row gives the whole font (`full`: TrueType bytes, characters,
glyphs) and the files for the web together (`web`: TrueType and WOFF2
bytes). Each file has its own bytes, characters, glyphs and `unicode-range`.
The reply also names the languages with the source of their characters,
and what the site's files added (`from_files`). A style's TrueType is kept
in its `.loveletter/web/` with a stamp of the files it was built from. A
second release from unchanged files reads it instead of building it again
(`reused_build`). `--dry-run` builds nothing: it lists what each style
lacks and the files that it would write. In the apps, **File › Release for
the Web…** (the primary menu on Linux) has the languages as check boxes,
the characters, the pages and the folder with Choose…, a field for the
word of the rest face (`--the-rest`; left empty, none is written), and
Slices. It runs the release with a progress bar and Cancel, and shows each
style's row in a table, with a row under it for the style's rest face.

### Features

```sh
export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace
loveletter font features add frac sups smcp tnum zero   # made from the font's own glyphs
loveletter font features                               # the features the font ships, in the order they apply
loveletter render text "1/2 H2O 2024" --features frac,smcp --out features.png
```

`font features add` (**Font › Add Standard Features…**) makes figures,
fractions, small capitals and the like from the font's own glyphs. `glyph
alternate` makes swashes, stylistic sets and word-start or word-end forms by
hand (**Glyph › Make Alternate…**); `glyph set-ligature` and `font
add-ligatures` make ligatures (**Font › Compose Ligatures…**).

### Web specimen

Our own preview is not what readers see: a browser sets the font with its own
engine, and a site's CSS can space joined letters apart. The specimen shows
the font as a browser sets it.

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font specimen --web ~/Fonts/Hand/web        # index.html, specimen.css, Hand-Regular.woff2, .woff and .ttf
printf 'body { letter-spacing: 0.1em; }\n' > site.css
loveletter font specimen --check site.css              # the rule that would open the joins, with its line and fix
loveletter check                                       # also names a kern on a joined pair (join_kerned)
loveletter --font ~/Fonts/Demo/Demo.designspace font specimen --web ~/Fonts/Demo/web   # a family: every style, and index.html setting them together
loveletter --font ~/Fonts/Demo/Demo.designspace font specimen --web ~/Fonts/Demo/web-bold --style Bold   # one style alone
```

`--web` builds the font as `font build` does and writes it as WOFF2, WOFF
and TrueType with the stylesheet a site can copy: the `@font-face` rule
(WOFF2 first, then WOFF, then the TrueType, so a browser loads the
smallest it reads), the
features the font uses, and for joined letters a rule that keeps
`letter-spacing` and ligatures normal. The page sets the font's test words and
characters per script, its language forms, its stylistic sets off and on and a
vertical column, and checks itself: while a joined sample's `letter-spacing`
is not normal (or its contextual forms are off, or the font did not load) it
shows a warning on the page. The reply also shapes the joined samples with
HarfBuzz from the built file and lists any join that does not meet.

A family of several styles goes into one folder: an `@font-face` rule per
style with the `font-weight` and `font-style` read off its name (Bold 700,
Italic italic), so a site's `<b>` and `<em>` pick the right file; a style that
weight and slant cannot tell apart, such as Mono, gets a family name of its
own (`"Demo Mono"`). Each style has its own page (`Demo-Bold.html`), and
`index.html` sets the family together: every style's row with the CSS that
picks it, and a paragraph where `<b>` and `<i>` choose the faces. Its
self-check warns when any style did not load. `--style <name>` (or
`--in-style`) writes one style alone, as for a lone font. In the apps, File ›
Export Web Specimen… writes the same folder, every style unless the sheet's
Style picks one, and offers to show it in Finder or Files.

### Sample page on paper

A font can look better on a screen than it prints. `print sample` sets the
font on paper, at the sizes that a reader meets it.

```sh
loveletter --font ~/Fonts/Demo/Demo.designspace print sample                           # every style, A4, in .loveletter/sample/
loveletter --font ~/Fonts/Demo/Demo.designspace print sample --sizes 36,12 --paper letter --out ~/Fonts/Demo/sample.png
loveletter --font ~/Fonts/Demo/Demo.designspace print sample --vertical --out ~/Fonts/Demo/columns   # top to bottom, right to left
loveletter --font ~/Fonts/Demo/Demo.designspace print sample --styles Regular --pages 1 --out ~/Fonts/Demo/test-page.png   # one page
loveletter --font ~/Fonts/Demo/Demo.designspace print phrases --set "Hamburgefonstiv" "Love letters, 1987"
loveletter --font ~/Fonts/Demo/Demo.designspace print phrases                          # the font's own phrases, and what the page sets
loveletter --font ~/Fonts/Demo/Demo.designspace print phrases --clear                  # back to the built-in ones
loveletter print printers                                                              # the printers that CUPS knows  # (example)
loveletter --font ~/Fonts/Demo/Demo.designspace print sample --printer                 # to the default printer  # (example)
loveletter --font ~/Fonts/Demo/Demo.designspace print sample --printer Office --dry-run   # writes the pages, sends nothing  # (example)
```

Each page starts with the font's name. Then every phrase follows at each
size, largest first: 72, 48, 36, 24, 18, 14, 12, 10 and 9 points unless
`--sizes` says otherwise. A caption in the margin names each size. The
lines wrap to the paper, and what does not fit goes on to the next page.
Every style of the family gets its own pages. `--styles` names the styles
to set, as in `--styles Regular,Bold`, and `--in-style` sets one alone. `--pages` keeps only some pages of
each style, as in `--pages 1`, `--pages 1-3` or `--pages 1,4`. The pages are
counted within each style, so `--styles Regular --pages 1` is one sheet of
paper.
`--vertical` sets the phrases in columns, top to bottom and right to left,
with the font's vertical forms on. There, each size is a group of columns
with its caption above.

loveletter sets the font's own phrases when it has any. `print phrases
--set` keeps them with the font and its family, as one undo step.
Otherwise loveletter sets a built-in phrase for each script that the font
draws: a pangram or a classic text, such as the opening of the Thousand
Character Classic for Han. In columns, it takes the phrases of Han, kana
and Hangul. When the font draws none of these, the reply's `note` says so,
and the columns hold the other phrases. A character that the font does
not draw yet shows as an empty box, and the phrase's `missing` lists it.

The pages are greyscale PNG files at 300 dots per inch, exactly the size of
A4 or Letter (`--paper letter`). They go to the font's
`.loveletter/sample/` folder, or to the file or folder that `--out` names.
`--printer` sends them through CUPS (`lp -o ppi=300`), which macOS and
Linux both use, so they print at their true size. Without a name, it uses
the default printer. `print printers` lists the printers. Windows has no
CUPS, so there `--out` writes the pages for another program to print.

A printer that is out of paper takes the job and waits. `print printers`
reports each printer's `status` (idle, printing or stopped) and the
`alerts` that keep a job from printing, in plain words: out of paper, a
paper jam, out of toner or ink, a door or cover open, or offline. CUPS
reports other alerts too, and loveletter leaves them out. When the printer
that `print sample --printer` sends to reports one, the reply says that the
job waits, and why.

In the apps, **File › Print Sample Page…** (⌘P, Ctrl+P) opens the
platform's print dialog with the same pages, so the person picks any
printer that the system knows. In the dialog's **Sample Page** part (on
Linux, the tab that the dialog opens on), the person chooses lines or
columns, and all styles or one, and sees how many pages that makes. The
dialog's own page range picks some of those pages. When the person picks
another paper in the dialog, loveletter sets the pages again for that
paper, as `--paper` does, and the summary says so while it works. After
the pages went to a printer that reports trouble, such as no paper, the
status line says what to fix. **File
› Sample Page Phrases…** edits the font's own phrases, one per line, as
`print phrases --set` does.

## History and rebuild

Every change is recorded with who made it: `history` lists them newest
first, and `undo` and `redo` take back and make again the ones they name.
A change is recorded without what loveletter can draw again, such as the
outlines that strokes draw.

Each entry says when the change was made, twice. `at` is a count of
seconds since 1970, which sorts. `when` is the same instant as a date and
time with its offset from UTC, as a commit or a note writes it:
`2026-11-14T18:21:26+03:00`. The text is in the time zone of the machine
that answers, so it reads like the dates in your own notes, and the offset
keeps it exact for a reader in another zone. A note's `created` has its
`when` in the same way (`note list`, `note show`).

`--since <date>` and `--until <date>` list only the changes made in that
stretch of time, and both ends are included. Each takes one of these:

- a date, `2026-11-14`: the whole day, in the machine's time zone;
- a date and time, `2026-11-14T18:48`: the whole minute;
- a date and time with seconds, `2026-11-14T18:48:05`: that second;
- any time with an offset, `2026-11-14T18:48:05+03:00` or `…Z`, which
  names the same instant on every machine. A space may stand in place of
  the `T`, and the offset may be written `+0300`, as a commit shows it.

The dates cut the list first, and `--limit` (50 unless given) then keeps
the newest of what they left. The reply's `in_range` counts the changes
that the dates left (every change of the history, when no date is given),
so a reader sees how many `--limit` left out. `since` and `until` in the
reply show how loveletter read each date. A date that loveletter cannot
read is refused, and the error names the forms above.

`history --id <n>` shows what one change recorded, so nobody has to read
`history.jsonl` or a packed file by hand. The reply's `entry` holds three
records:

- `op`: what the change did;
- `inverse`: what undo applies to take it back;
- `redo`: what redo puts back, which exists only while the change is
  undone.

Each record gives its `kind` (`set_advance`, `batch`), the number of
`ops` inside it, the `glyphs` that it names, whether it reaches the
`whole_font`, and its size as JSON in `bytes`. `ink_places` lists the
glyphs whose places undo writes back. `--full` adds the whole record
under `record`; a change of a long run takes megabytes there.

A long history packs its older changes by itself. When the history file
grows past 64 MB, the next change packs every change except the newest
16 MB of them. Each packed change is compressed into a file beside the
history (`.loveletter/history.<n>.packed`), and loveletter never writes
to that file again. Its line in `history.jsonl` keeps who made the
change, when, and what it did, so `history` lists it as before. Undo and
redo unpack a change when they reach it. On Sea of Love's history,
packing keeps about a third of the bytes. `history --compact` packs every
change at once, and merges the packed files into one. Copy the whole
`.loveletter` folder with the font: without a packed file, undo stops at
the changes that the file holds.

```sh
loveletter --font ~/Fonts/Hand/Hand.designspace history --compact   # pack every change now, and merge the packed files
```

Redo writes back the files that the change wrote. When undo takes a
change back, it records the change's glyphs as their files held them, in
the change's entry. Redo puts those glyphs back instead of making the
change again. So a redo gives the same files when a newer Loveletter
makes it, even where that build lays characters out or draws them
otherwise. `glyph compose --stale` and `font redraw` bring the font up to
a newer build's rules, each as its own undo step. The entry holds the
record only while the change waits to be redone: redo drops it, and so
does a new change, which cuts the undone changes off. A change that an
older build undid has no such record, and redo makes it again from what
it did.

Undo writes the files back as they were: the natural
variants a change drew again or took out (`font join on|off`, `font
variants on`, an edit to a letter) and the accented letters a join run
drew again from the base letters it restored come back as they stood, in
their place in the glyph order, even where this build would draw them
otherwise from the letters put back. A font's recipe is its history, and `font rebuild` replays
it onto a new base, a template as this build ships it (the font itself is
rebuilt on a fresh copy) or another font (the changes land there, and it
keeps its name):

```sh
export LOVELETTER_FONT=~/Fonts/Hand/Hand.designspace
loveletter font rebuild --onto latin-cursive --dry-run # what would replay, run again or be skipped, and why
loveletter font rebuild --onto latin-cursive           # one undo step  # (example)
loveletter font rebuild --onto ~/Fonts/Other/Other.designspace --from 12  # from change 12 on  # (example)
```

Decisions replay as recorded: a skeleton drawn, a pen, a pair kerned by
hand, a letter told to join, a mark, a note, a glyph name mapped by code
point where the base spells it another way. Runs made from the font's own
letters run again on the new base instead of being copied: `font join
on|off`, `kern auto`, `font space` over the whole font (at its
tightness), `font variants on|off`, `font add-template`. What a
change brought along by itself (kerns measured again, joined forms) is left
to those runs, and an earlier rebuild is skipped, since what it replayed is
replayed from its own entries. What no longer applies (a glyph the base
lacks, a rename of another font) is skipped op by op, with why. The reply
lists `applied`, `changed` (with how) and `skipped`, and the glyphs drawn
anew; a font rebuilt onto its own template version changes nothing. A
skeleton you drew stands over the template's: when the template now draws
that glyph otherwise than it did when you edited it (a newer build redrew
б), `over_new_drawing` names the glyph and the edit, and `next` says how to
take the template's drawing instead. While
it runs, each change replayed is a line on stderr (`rebuild: 12 of 162 —
compose 19273 missing characters`), the reply the one document on stdout,
and the sheet's working line counts the same.
A rebuild keeps what it replayed beside the history
(`.loveletter/rebuild-replay.json`). The next rebuild onto the same base,
by the same build, replays only the changes made since, and its reply is
the one that a replay of the whole history gives. On the joined hand above,
a dry run after one more edit takes seconds instead of most of a minute.
**File › Rebuild…** lists the same dry run before applying it. The sheet
opens at once and reads the history in the background (From lists the
changes once it is read: seconds on a font of a thousand changes); Apply
writes the rebuild in the background too, the sheet saying "Writing the
font…" while the window keeps answering, and closes once it is in.

## Every command

`loveletter schema` has every command with its flags, replies and errors.
Here each is named once by what it is for, with the app's menu item where
there is one. Every command takes `--font` (or `LOVELETTER_FONT`),
`--actor` (or `LOVELETTER_ACTOR`), `--in-style` and `--only` for a family,
`--dry-run` to report a change without saving it, `--no-rekern` to leave
the kerning as it is after a change, `--wait` to wait longer for a font
another process holds, and `--pretty` for JSON a person reads. A change
holds the font while it is worked out and saved, so an edit waits for all
of another agent's batch. A command that only reads waits only while files
are written, and a window watching the font never holds it. A command without a menu item
of its own runs from **Font › More Commands…**.

**Start**
- `font new`, `template list`, `template show`: a font from a template
  (**File › New Font…**); `font add-template` adds one (**Font › Add Glyphs
  from Template…**).
- `font import-ttf`: a shipping font read in as a new font (**File › Import
  Font…**).
- `recent list`, `recent add`, `recent clear`: the fonts opened lately,
  shared with the apps (**File › Open Recent**).
- `settings show`, `settings set language`, `settings reset`: the language
  the apps speak (`en`, `ru`, `zh-Hans` or `system`). `settings set reader`
  saves the command that reads the sheets of a blind read (`font reading
  read`).
- `prompt`, `schema`, `version`: the briefing to read first (**Font › Copy
  Agent Briefing**), the whole CLI as JSON Schema, and the versions (About),
  with each built-in template's digest as this build ships it (`templates`;
  `template list` and `font new` report the same), so a build carrying
  another drawing of a template is told apart by its reply. The reply
  also gives a stamp of the code that makes fonts (`sources`: the font
  crate with the locked dependencies, the file format, and the commands
  apart from their arguments and help). Any change to that code moves the
  stamp, with no number raised by hand.

**The font**
- `font info`, `font set-info`: names, metrics, style and counts; the
  family and style names, the version, the copyright, the licence and the
  links of the designer and the manufacturer (**Font › Names and
  Licence…**).
- `font set-metrics`: the vertical metrics, `--remap` moving every glyph
  onto the new lines (**Font › Metrics…**); an ideograph, a kana or a
  Hangul syllable stands on the em, not on the Latin lines, and moves only
  with the ascender, so a longer descender leaves it as drawn.
- `font set-style`, `font set-script-style`, `font clear-script-style`: the
  pen and stroke rules, for the font or one script (the editor's pen fields,
  **Font › Overshoot and Ink Traps…**).
- `font set-classification`, `font set-brief`, `font suggest`: what the font
  is for, and a style proposed from it (**Font › Apply Suggested Style**).
- `font set-monospace`: one advance for every glyph; a glyph that already
  stands on the cell stays as it is (**Font › Monospace…**).
- `font set-target`: what done means for `font score`.

**Glyphs**
- `glyph list`, `glyph show`, `glyph restore`: read glyphs, and put back
  what `glyph show` printed. `glyph list` counts each glyph's `strokes`,
  `parts` and `contours`, so the glyphs drawn from parts and strokes both
  can be found.
- `glyph new`, `glyph delete`, `glyph derive`: **Glyph › New Glyph…**,
  **Delete Glyph**, **Derive Glyph** and **Derive All Glyphs**. `glyph
  derive` takes several names as one undo step; a space (U+0020, the
  ideographic space) has nothing to draw and is accepted as it is.
- `glyph set-skeleton`, `glyph add-stroke`, `glyph delete-stroke`, `glyph
  add-point`, `glyph delete-point`, `glyph curve`, `glyph move-handle`: the
  skeleton (the editor; a drag moves a point as `glyph move-handle` does).
- `glyph set-role`, `glyph set-end`: what a stroke is and how its ends are
  drawn (the editor's **Stroke:** and **End:**).
- `glyph set-width`: the width of one stroke, as a fraction of the pen along
  it or as a pipeline of steps that follow the style's weight, slant and
  contrast (**Font › More Commands…**).
- `glyph set-pen`, `glyph set-pen-scale`, `glyph clear-pen`: a pen of the
  glyph's own, or a share of the font's. `--at-most` makes the share the
  most that the glyph may be drawn at (the editor's pen caption says "at
  most").
- `glyph set-apex`: how one glyph's apexes are drawn, whatever the style's
  `apex` rule says (the editor's **Apex:**, whose **As the style says** is
  `--kind style`).
- `glyph set-advance`, `glyph set-sidebearings`: **Glyph › Advance…** and
  **Sidebearings…**. `glyph set-sidebearings o --left-by 5 --right-by -3`
  moves a side by an amount from where it is, so a script need not read,
  add and set. Both commands name the letter's relatives that the change
  left behind (`relatives_left_behind`): a glyph drawn with some of its
  strokes (`dotlessi` for `i`), a ligature that starts or ends with it, or
  a glyph built on it, whose side did not move with the letter's. Each
  comes with the command that moves it the rest of the way. In a family, run it with `--in-style` for each style that
  `font styles` lists: each style moves from its own spacing.
- `glyph transform`: a glyph's drawing scaled across or up, with its
  sidebearings kept in every style (**Glyph › Transform…**).
- `glyph flourish`: a canopy over a capital, a sweep under a descender or
  a longer crossbar, sized from the glyph itself (**Glyph › Add Flourish**
  and **Remove Flourish**, with the kind that fits the glyph).
- `glyph set-unicodes`, `glyph set-anchors`: **Glyph › Unicode…** and
  **Anchors…**.
- `glyph aperture`: open or close a mouth (**Glyph › Aperture…**).
- `glyph add-shape`, `glyph set-shapes`: exact shapes.
- `font mark set`, `font mark list`, `font mark delete`, `glyph place-mark`,
  `glyph remove-mark`: marks defined once and placed by reference (**Font ›
  Marks…**, **Glyph › Marks in Glyph…**). In Marks, **Delete Mark** is
  offered only for a mark that no glyph places, as `font mark delete`
  deletes only such a mark.
- `glyph add-part`, `glyph remove-part`, `glyph set-components`, `glyph
  detach`, `glyph link`, `font link-lookalikes`: glyphs built of glyphs
  (**Glyph › Parts in Glyph…**, **Font › Link Look-alikes**).
- `glyph compose`, `glyph position-form`, `glyph draw-left-form`, `glyph
  draw-wide-form`, `font compose`: Han and Hangul from their structure
  (**Glyph › Compose from Structure…**, **Glyph › Draw Left Form**, **Glyph ›
  Draw Wide Form**; `font compose --han` and
  `--han --missing`: **Font › Compose Han…**; `glyph compose --stale`:
  **Font › Lay Out Stale Han Characters**).
- `glyph compose-from-letter`: a glyph built from another letter's own
  strokes with mechanical tweaks — mirror, open/close a bowl, add a bar,
  lengthen a tail.
- `glyph copy`: a glyph from another font (**Glyph › Copy From Font…**).
- `glyph bake`, `glyph unbake`, `glyph set-outline`, `glyph
  extract-strokes`: an outline as the truth, and strokes recovered from it.
- `glyph override add`, `glyph override list`, `glyph override clear`:
  outline overrides, single points of the drawn outline moved on top of the
  drawing (in the macOS app: the editor's outline points, and **Glyph ›
  Clear Outline Corrections**).
- `glyph override absorb`, `glyph fit-skeleton`: overrides taken into the
  skeleton, and a baked outline drawn from a fitted skeleton again (**Glyph ›
  Absorb Outline Overrides**, **Glyph › Fit Skeleton to Outline**).
- `glyph set-layers`, `glyph import-svg`: colour layers.
- `glyph match-family`: a style draws the glyph the family's way again.

**Scripts, forms and features**
- `glyph set-shaping`, `glyph set-reordering`: Arabic joining forms and
  Indic reordering (**Glyph › Shaping…**, **Reordering…**).
- `glyph alternate`, `glyph set-locale-form`, `font locales`: alternates and
  regional forms (**Glyph › Make Alternate…**).
- `font features`, `font features add`: the features the font ships, and
  standard ones made from its glyphs (**Font › Add Standard Features…**).
- `glyph set-ligature`, `font add-ligatures`, `font add-code-ligatures`:
  ligatures (**Font › Compose Ligatures…**, **Add Code Ligatures**);
  `glyph redraw-ligature`: **Glyph › Redraw Ligature**, offered for a
  ligature of letters.
- `font vertical on`, `font vertical off`: vertical forms and metrics
  (**Font › Vertical Text**; the preview's **Vertical** shows the column).
- `font proportional on`, `font proportional off`: proportional advances
  of kana and marks (`palt`, `vpal`): **Font › Proportional Advances**.
- `kern auto --vertical`: vertical kerning (`vkrn`): **Font › Auto Kern
  Vertical**; `layout --vertical`: a column laid out, its kerned pairs
  under the preview's **Vertical**. `kern set|get|delete|list --vertical`:
  column pairs by hand — **Kern › Set Pair…** with its Vertical box ticked
  is `kern set --vertical`, one undo step, the preview drawing the column.

**From pictures and other fonts**
- `font import-glyphs`, `font scan`, `boxes list`, `boxes set`, `boxes
  add`, `boxes remove`, `boxes merge`, `boxes ink`: letters off a picture
  (**File › Import Letters from a Picture…**, where **Show Ink** shows the
  picture's ink as the tracer reads it, in place of the picture).
- `glyph hint`, `glyph set-background`, `glyph autotrace`: a picture to
  trace, or traced.
- `font foreground`, `glyph set-foreground`, `font import`, `font
  import-kerning`: another font's outlines to trace, or baked in, and its
  kerning.

**Joined script**
- `font join on`, `font join readiness`, `font join convert`, `font join
  style`: **Font › Join Letters** (on a font whose joins an older
  Loveletter drew, or with forms you edited by hand, it asks whether to
  draw them again, yours too (`--redraw`), or set the letters apart).
- `font join check`, `font join connect`, `font join mark`, `font join marks`, `font join learn`:
  **Font › Join Check…**, whose **Clear Marks** takes every mark away in
  one undo step, as `font join marks --clear` does.
- `glyph join`, `glyph plugs`, `glyph plug`, `glyph context`: one letter's
  joins, and the letter between its neighbours (**View › Show Neighbours**).
- `font variants on`: **Font › Natural Variation**.
- `font pen advice`: **Font › Pen Advice…**.

**Spacing and kerning**
- `font space`: **Font › Space All Glyphs**; one glyph's sides and one
  pair, **Font › Spacing & Kerning…**.
- `kern auto`: **Font › Auto Kern**, **Auto Kern from Words**, **Stop Auto
  Kern**.
- `kern set`, `kern get`, `kern delete`, `kern explain`: one pair (**Kern ›
  Set Pair…**, which draws the pair at the value typed and, after Apply,
  names what else moved with **Keep Only This Pair**).
- `kern list`: every pair, with `total` and `by_hand` counting them.
  `--search AV` narrows `pairs` to the pairs of a glyph's name or
  character, or to one pair named by two of them (`AV` or `A V`), and
  `--by-hand` to the pairs set by hand. A pair set by hand also says who
  set it (`actor`) and whether the voice learns from it (`teaches`), as
  `kern marks` does. **Font › Kerning Pairs…** shows the same list, search
  and switches (**Only Set by Hand**, **Vertical**), and the first 300
  matches. Its **Mark Good** and **Clear Mark** run `kern mark` on the
  chosen pair.
- `kern try`: a pair at several values in one picture, each read by the
  measure (the sheet's preview, for one value).
- `kern compare`: the pairs of a text against reference fonts, by
  percentiles of their white over the stems'.
- `kern check`: **Font › Kerning Check…**.
- `kern voice show`, `kern voice set`, `kern voice fit`, `kern voice reset`:
  **Font › Kerning Voice…**.
- `kern marks`, `kern mark`: who kerned the hand pairs, in **Font › Kerning
  Voice…**, whose **Teach the Voice** is `kern marks --teach`.
- `group set`, `group list`: kerning groups (**Font › Kerning Groups…**,
  where a group with no members is deleted).
- `font even`: **Font › Even the Colour**.
- `font weight-policy`: **Font › One Pen for Ideographs**.
- `font balance`: **Font › Balance the Set**.

**Checking**
- `check`, `font review`, `glyph review`: **Font › Check…**; the editor
  shows `glyph review` for the glyph under its canvas, and the
  **Legibility:** line over it says what `legibility.said` says (or, read
  by nobody, `legibility.skipped`), the misreadings among the remarks.
- `font compare` (**Font › Compare Characters…**).
- `font reading sheets`, `font reading read`, `font reading score`: **Font ›
  Blind Reading…**.
- `font legibility`, `font likeness` (CLI only), `font proof` (**Font › Proof…**; `--against` a built
  font, the sheet's **Built font** field), `font score`, `font coverage`.
- `glyph measure`, `font measure`, `font qualities`, `font distance` (**Font
  › Compare With…**), `font rhythm`.
- `font hint check`, `font hint preview`: **Font › Hinting Check…**.
- `layout`, `shape`, `render text`, `render glyph`: a line laid out, shaped
  with the built font, or drawn (the preview).
- `render rows`: the same text in a row per style, per earlier state of the
  font or per other font (**Font › Compare Text…**).

**Shipping**
- `font build`: **File › Export…**.
- `font specimen`: **File › Export Web Specimen…**.
- `print sample`, `print phrases`, `print printers`: the sample page on
  paper (**File › Print Sample Page…**, **File › Sample Page Phrases…**).
- `font release`: build the family, set the licence a style lacks, zip
  each TTF and the whole family with OFL.txt, and count each style's
  characters and glyphs.
- `font release-check`: read the built family for what a foundry's gate
  refuses, each finding with its fix.
- `font release-web`: **File › Release for the Web…**: every style cut
  down to the characters of the languages and of a site's pages, as WOFF2
  with a stylesheet.

**Families**
- `font add-style`, `font remove-style`, `font rename-style`, `font styles`:
  **Font › Add Style…**, **Remove Style…**, the style switcher.
- `font set-axes`, `font set-master`, `font remove-master`, `font masters`:
  **Font › Masters…**.

**History, notes and agents**
- `history`, `undo`, `redo`: **Edit › Undo** and **Redo**.
- `batch`: several ops, or several commands, as one undo step.
- `watch`: other processes' changes as they land (the apps follow them
  live).
- `font rebuild`: **File › Rebuild…**.
- `note add`, `note list`, `note show`, `note resolve`, `note reopen`, `note
  delete`: **Glyph › Notes…**.

## Tests

```sh
cargo xtask test                                           # CLI, integration, unit (plain: cargo test --workspace --exclude loveletter-ui-blackbox)
cargo xtask ui-macos                                       # the real macOS app, driven through accessibility, in a macOS VM
cargo xtask ui-macos --host                                # the same on this Mac (needs an unlocked session)
cargo xtask ui-macos editor --files crates/loveletter-ui-macos # one scenario, with only the named files taken from the working tree
cargo xtask linux                                          # the Linux gate in a container (needs Docker)
cargo xtask linux shortcuts settings                       # only these UI scenarios in that container, without the lints and the other layers
cargo xtask linux history::history_is_cut_to_the_days_from_since_to_until  # one test of a scenario file alone, with the plain build and its output as it comes; it measures nothing (ui-macos, ui-windows and ui-all take the same form)
cargo xtask ui-all redraw::redraw_all_glyphs_draws_the_font_again_as_font_redraw_does --times 3  # that test three times in a row on each platform; the runs stop at the first that fails
cargo xtask linux --run "cargo test -p loveletter-cli --test cli reading_sheets::"  # one shell command in that container, with the tree, the build volume and the cargo cache in place
cargo xtask ui-windows --setup                             # make the Windows 11 ARM64 test VM in UTM once, from the ISO in ~/Downloads, with nobody at the keyboard
cargo xtask ui-windows --run "cargo test -p loveletter-format" # start the Windows VM, copy the tree in, run a PowerShell command there, leave the VM up for the next run
cargo xtask ui-windows windows_driver                      # blackbox UI scenarios in the Windows VM's desktop session, through UI Automation (no names: every scenario)
cargo xtask ui-all launch_and_quit                         # the named scenarios on the three apps, one platform after another, and a line for each at the end
cargo xtask ui-windows --measured add_style                # in a worktree, the scenario with the instrumented build, as `main` runs it: a race that shows only in the slower build is checked before the merge  # (example)
cargo xtask windows --layer crate                          # the crate tests in the Windows VM, measured for the coverage report (no --layer: crate, CLI and UI; the CLI layer takes an hour and a half, the UI layer over two hours)
cargo xtask picture --out assets/screenshots               # the pictures at the top of this README: each app's main window with a font open (linux.png, macos.png, windows.png) and the CLI in a terminal (cli.svg); name the ones to take only those
cargo xtask coverage                                       # every layer on macOS, Linux and Windows whose slices are older than the files they cover, report in tests/coverage/index.html (committed; in a worktree it goes to target/coverage/ instead)
cargo xtask coverage --platform macos --platform linux     # only the platforms named; the others' slices stay, and the report marks the stale ones (so the Windows VM stays free)
cargo xtask coverage --force                               # every layer, even the ones whose slices still describe this tree
cargo xtask coverage-check                                 # did the total drop below main's?
cargo xtask corpus                                         # a fresh font of every template through derive, check, release, release-check and a picture; pictures that moved stop the run until --accept keeps them; each stands beside the one that it replaces (target/corpus/<template>.was.png), which tests/corpus/ keeps
cargo xtask prune --dry-run                                # what the prune would delete, and what a gate short of room would delete on top; deletes nothing
cargo xtask suite                                          # the whole CLI suite in its turn (one run of it at a time on this machine; a run that waits says so every minute); a run that passed on a tree with every file committed is recorded, and the merge of that tree runs the suite no second time
cargo xtask suite kern_auto:: readme::                     # only the tests named, in the same turn; such a run leaves no record
cargo xtask suite --recorded                               # run nothing: say whether a run that passed is recorded for this checkout's tree, as the merge would say it
cargo xtask worktree <change>                              # start a change: ../loveletter-<change> on a new branch from main, with a copy of the main checkout's build folder (target.noindex behind a target link, which Spotlight leaves alone)
cargo xtask merge <branch> [--remove]                      # check a rebased branch in a gate checkout beside the main one, ../loveletter-gate (fmt, clippy, the Windows ARM64 and x86_64 clippy when llvm-mingw is found, the quick CLI checks, the whole CLI suite when it moves the drawing and no run of `cargo xtask suite` passed on the same tree), then fast-forward main; --remove deletes the worktree and the branch
cargo xtask windows-toolchain                              # fetch llvm-mingw into ~/.cache/loveletter, where the merge gate and cargo's Windows commands find it
cargo xtask windows-parity --done "font proof"             # take commands off the list that waits for the Windows app once their scenarios passed in the VM, and lower its ceiling (no --done: print the list)
```

Below the CLI and the UI, each unit test module and each crate integration
test file says why those surfaces could not own its tests. The reason is a
comment that starts with `// Why not the CLI or the UI:`. `cargo xtask test`
checks the sources for it before the tests start, and `cargo test` checks
them too. The check names each place without a reason and says what to do.

The UI tests drive the apps the way a screen reader does. They find each
control by its identifier, which the platform keeps apart from the words
that a screen reader reads aloud: `AXIdentifier` on macOS, the AT-SPI
`AccessibleId` on Linux, and the UI Automation `AutomationId` on Windows.
GTK fills that field from GTK 4.22 on, so the
Linux gate's container runs Ubuntu 26.04. A scenario also checks which
control has the keyboard focus, as a screen reader follows it: the
application's focused element on macOS, the AT-SPI FOCUSED state on Linux,
and the focused element of UI Automation on Windows.
So a scenario that presses Tab checks the order of the controls. On macOS
give your terminal Accessibility access; test windows stay hidden, but don't type
while they run. The VM run (`cargo xtask ui-macos --setup` makes the VM
once) leaves this Mac alone except for reading text: a macOS 27 VM cannot
run Apple Vision's accurate recogniser, so this Mac reads the pictures the
scenarios send it, over the run's own SSH connection, its reader prepared
(`--warm`) before the first scenario. `LOVELETTER_UI_TIMES=1`
prints how long each scenario took to make its fonts, launch, run each step
and quit, in the VM runs and in the Linux container. On Windows the driver
also says, for each find, how many looks into the app it made and how long
they took. When the app quits, the driver gives the totals of each kind of
look. With the switch, a run of whole files in the Windows VM prints these
lines for the tests that pass too. A scenario that fails
in one of the VMs or in the container also prints what the driver could
see of the app (`LOVELETTER_UI_TREE=1`, which those runs set). With that
switch, the GTK app and its driver also write a line that starts with
`keyboard:` each time a window becomes active, a key arrives at a window,
the editor takes the keyboard, or the driver chooses the window that a key
goes to. Each line starts with the time in milliseconds, so the app's lines
and the driver's lines sort into one order.

A font that a scenario makes with the CLI before launch is made once, kept
in `ui-fixtures/` beside the CLI (`target/debug/ui-fixtures` on this Mac),
and copied for each scenario. The fonts are kept under a stamp of the
CLI's `version` reply. The reply holds the engines' numbers, the format's
number, the templates' digests and a stamp of the code that makes fonts
(`sources`). A CLI built again with the same reply uses the kept fonts,
so a measured build finds the fonts that a plain build made. A CLI built
from a change to its arguments or help, or to another crate, keeps them
too. A change to the font crate, the format crate, the commands' code or
`Cargo.lock` makes them again. A font that nobody has used for two weeks
is removed, and a font made under another reply is removed after a day. With `LOVELETTER_UI_TIMES`, a line
that starts with `time: [test font]` says how long each command of a
font's recipe took, or that the font was kept.

A scenario that fails keeps its run in a folder of its own, on the three
platforms: `target/coverage/failed/<platform>/<scenario>/`. The folder
holds these files:

- `output.txt`: what the run printed, with the driver's steps and the
  tree;
- `app.log`: what the Windows app wrote into its own log during the
  scenario (the macOS app and the GTK app write no log; what they write to
  the error output is in `output.txt`);
- `about.txt`: the scenario, the time, the tree and the step that failed;
- `screen-….png`, from the Windows VM: the last three pictures of its
  screen that differ, each named by the seconds since the scenario started.

The run names the folder in a line, `ui: the run of <scenario> that failed
is kept in …`. A run in a VM brings the folders back to this Mac. On
Windows, the failure's block also ends with the app's log of that scenario
(`=== the app's log in <scenario> ===`). A scenario that passes while its
app's log holds an error that XAML could not handle, such as a layout
cycle, gets one line that names the scenario and the error. A scenario has
one such folder: a new failure replaces it, and `cargo xtask prune` deletes
a folder that is two weeks old.
`cargo xtask ui-macos --run "<command>"` starts the VM, runs one shell
command in it and stops it, as `ui-windows --run` does in the Windows VM:
`--run "df -g /; du -sg ~/target"` shows the room on its disk.

The tests that read through the text recogniser wait on it only for
pictures this machine has never read: every reading is remembered (see
Legibility), so a second run of the same tests reads nothing it read
before. To read everything afresh, delete the memory; while the Mac's
screen is locked, Apple Vision reads nothing, `cargo xtask test` and the VM
run say so once at the start, and the tests that read say `skipped: …
screen is locked` and pass without reading.

```sh
rm -rf ~/Library/Caches/Loveletter/readings                # forget every reading this Mac made (Linux: ~/.cache/loveletter/readings)  # (example)
```

`cargo xtask ui-macos`, `cargo xtask ui-windows` and `cargo xtask linux`
build and test a copy of the tree, not the working tree. Each run takes the copy at its start: HEAD,
and every file of the working tree that differs from it. An edit saved
after that moment does not reach the run, so another worker's half-done
edit cannot stop it. `--files xtask,tools` takes only the named files and
folders from the working tree, and every other file as HEAD has it. The run
says what it took. A file that changes while the copy reads it is read
again until it holds still. When a run fails, it names the files that
changed after the copy, since the copy may have caught one of them in the
middle of an edit.

The copies are kept in `~/Library/Caches/Loveletter/gate-copies` (Linux:
`~/.cache/loveletter/gate-copies`): one for each VM, and one for the
container's build volume. Every checkout shares them, because the VMs and
the volume build nothing else. A run rewrites only the files whose contents
differ from what the copy holds, so the VMs and the container build again
only what changed.

**One test alone.** A run of a whole scenario file is a gate. It builds the
instrumented programs, counts the coverage, runs a failed scenario a second
time and assembles the report. A person or an agent who looks into a fault
needs none of that, and needs the answer soon. So a name of the form
`<file>::<test>` runs that one test and nothing around it:

```text
cargo xtask linux history::history_is_cut_to_the_days_from_since_to_until
cargo xtask ui-macos history::history_is_cut_to_the_days_from_since_to_until
cargo xtask ui-windows history::history_is_cut_to_the_days_from_since_to_until
cargo xtask ui-all history::history_is_cut_to_the_days_from_since_to_until --times 3
```

The first line of such a run says that it measures nothing and proves
nothing for a gate, and names the command of the whole file. The run
differs from a run of the whole file in these ways:

- It builds plainly. The Linux container builds in the `debug` folder of
  its volume. For the two VMs this Mac builds the programs, and the VM only
  runs them. The build folders stay, so a second try compiles only what
  changed.
- It keeps no coverage profile, and it writes no slice and no report. It
  does not prune, and it does not read Docker's disk.
- It prints the test's output as it comes: the lines of the test harness,
  the driver's steps, and what the app writes to its standard error. On
  Windows the app's log follows a failure, as in a whole run.
- A test that fails does not run a second time. Its run is kept in
  `target/coverage/failed/<platform>/<file>/`, where a whole run keeps one.
- A test has the limit of a whole scenario (below). Once a minute it says
  `ui: still running: history, 2 min, in the test …`. At the limit the run
  ends it with everything that it started, says so in a line that names
  the test, and keeps its record.
- `--times <n>` runs the test n times in a row and stops at the first run
  that fails, with the number of that run. This is the cheap way to see
  whether a fault comes and goes.

Several tests may be named, and they run in the order given. Single tests
and whole files do not go on one command line, because one kind is measured
and the other is not. A test that its file does not hold is refused before
a container or a VM starts, and the refusal lists the tests of the file.

What such a run costs, measured on 2026-11-28 with the one test of `redraw`
and nothing to build:

- Linux: 11 s, of which the test took 4 s. The whole file took 75 s.
- macOS: 29 s, of which the test took 5 to 8 s. The VM starts and stops for
  every run, which takes 15 s of that. The whole file took 126 s, with one
  changed line to build in the VM.
- Windows, with the VM up: 25 s, of which the test took 11 s. The whole file
  took 34 s in a worktree, where it runs plainly too.

A change adds its build. One changed line in the GTK app made the Linux run
30 s (the whole file: 105 s), and one in the macOS app made the macOS run
50 s. The first run of a checkout builds everything once: 142 s in the
container, and 159 s on the Mac for the macOS VM.

`cargo xtask linux` prunes its build volume before and after every run and
says how full Docker's disk is both times; a volume that would fill the
disk is removed, and the next run rebuilds it.

Before that, the gate starts a container that does nothing. Docker Desktop
can answer every question and still leave each new container in the state
Created. When that container does not end within a minute, the gate stops
and names the recovery (`docker desktop restart`). With
`LOVELETTER_DOCKER_RECOVER=1` the gate restarts Docker Desktop itself and
goes on.

A container may print nothing for a long time, because one test takes that
long. A container whose Docker engine is gone prints nothing either. So
when the container has printed nothing for a minute, the gate asks the
engine for its version (`docker info`, with ten seconds for the answer),
and asks again every half minute until the container prints a line. An
engine that prints its version lives, and the gate goes on waiting. Two
refusals in a row end the run with a message of this form:

```text
Docker stopped answering at 03:02; the Linux crate layer has no slice from this run; restart Docker, then `cargo xtask coverage --platform linux`
```

A question that gets no answer within ten seconds is not a refusal,
because a busy Mac can be that slow. Four such questions in a row end the
run all the same. The layers that ended before that keep their slices.
Inside `cargo xtask coverage`, the run then goes on to the next platform,
and its last line lists the failure.

The container runs up to six UI scenarios side by side, so it prints the
output of each one as a block when the scenario ends. Until then the run
says where each scenario is:

```text
=== ui scenario command_sheet starts (display :100)
ui: still running: command_sheet, 4 min, in the test a_command_from_the_sheet_is_one_change_that_undo_takes_back
```

The first line comes when the scenario starts. The second comes once a
minute while it runs, and names the test that it is in. A scenario may run
for 15 minutes. The run then ends it, prints what it had printed under its
name, names the test that was running, and goes on with the other
scenarios. To look at a scenario that hangs, set a shorter limit in seconds
with `LOVELETTER_UI_SCENARIO_LIMIT_SECS`.

The macOS VM and the Windows VM run their scenarios one at a time and print
each one's output as it comes. Each scenario has the same limit there, the
same line once a minute and the same variable, which the run passes into
the VM. The slowest scenarios took 342 s in the Windows VM (`han_even`,
measured), 283 s in the macOS VM, and 845 s in the container on a busy
machine, so a scenario past 15 minutes has stopped answering. At the limit
the run does these things:

- It ends the scenario with every process that it started, the app among
  them, so the next scenario starts with no window left over.
- It prints a line that names the scenario, the limit and the test, and
  says how to run that test alone:
  `ui: the scenario join_check ran for 900 s and was ended at the limit of 900 s while it ran the test the_sheet_walks. …`
- It keeps the scenario's record, with the limit as the step that failed.
  On Windows the record also holds the app's log and the last pictures of
  the screen, which the Mac takes every five seconds.
- It goes on with the other scenarios. A plain run in the Windows VM ends
  with one line for each scenario, as a measured one does.

The Mac asks after a Windows VM that printed nothing for ten minutes. A
scenario that still runs prints its line every minute, so the Mac never
takes it for a VM that froze.

A UI layer ends with a line for each scenario that was asked for: `ui:
redraw passed`, `ui: command_sheet failed: …` with the step that failed, or
`ui: settings was not run: …` with the reason. A run of the whole layer
counts the scenarios that passed in one line. A scenario that has no result
fails the layer by its name.

The container writes each scenario's output, as it comes, to
`target/coverage/ui-stage/linux/`, with the names that were asked for and
each result. When the container is stopped before a scenario ended, the
gate reads that folder. It prints the last lines of each such scenario, and
its closing message names the scenario and the test that it was in. The
gate stops a container that printed nothing for ten minutes. Its message
blames Docker only when the engine did not answer the last question.

```sh
LOVELETTER_UI_SCENARIO_LIMIT_SECS=150 cargo xtask linux command_sheet   # end a scenario that hangs after 150 s, with the test it was in  # (example)
```

`cargo xtask picture --out <folder>` takes a picture of each app's main
window with a font of two styles open. The scenario `window_picture` runs
in the Linux container, the macOS VM and the Windows VM. The driver takes
the picture where the app runs, and the run brings the file back as
`linux.png`, `macos.png` or `windows.png`. So no picture depends on what
this Mac's screen shows. `cargo xtask picture --out <folder> windows`
takes only the named pictures.

The fourth picture, `cli.svg`, shows the CLI in a terminal. The run does
not photograph a terminal. It makes a font in a fresh home folder with the
CLI of this build, and writes the commands and what they answered as text
in an SVG picture. `cargo xtask picture --out <folder> cli` takes it alone,
in a few seconds and without a VM. The pictures at the top of this README
are in `assets/screenshots`.

The container takes all of the Mac's cores but one. While a VM run
(`cargo xtask ui-macos` or `ui-windows`) is using the Mac too, it takes
half of them and says so. It also takes half inside `cargo xtask
coverage`, where this Mac's own layers run beside it. In that run, each
program that a test of those layers starts gets two worker threads
instead of one per core (`RAYON_NUM_THREADS`; a value that you set
stays). Over the whole CLI suite that costs 4% of the time and halves
what waits for a core. A scenario step that fails while the machine has
more work than cores says that the machine was busy, so that such a
failure is not read as a fault of the app. A whole `cargo xtask
coverage` run also writes a line to `target/coverage/load.log` every two
minutes: the load average and the five programs that use the most
processor time, each with the number of its processes. That file shows
which programs kept the Mac busy.

`cargo xtask` builds the xtask in `target/xtask` of the checkout that it
runs from, so run it from the checkout's root. A gate then never waits for
a build in `target/debug`. A worktree whose `CARGO_TARGET_DIR` points at
the main checkout's `target` still runs its own xtask, never one that
another worktree built. When that folder lies outside the build folder, a
gate hands it to a prune in the background too.

Two heavy runs side by side starve each other of cores, and waits in the
tests then run out. So each heavy run (a gate, `cargo xtask coverage`, a
run in the container or a VM) starts with a line that gives this Mac's
load, its cores and the other heavy runs. A plain `cargo test` or `cargo
run` on this Mac counts as a heavy run too. Cargo starts each program
through `tools/test-note.sh`, which notes the run. When another heavy run
is already going, the script prints the same line.

The whole CLI suite (`cargo test -p loveletter-cli --test cli`) takes over
ten minutes and starts as many test threads as the machine has cores. A
change to the code that draws outlines must pass it, and two such changes
that end together ran it side by side, in each worktree and again in each
merge. `cargo xtask suite` ends both costs:

- One run at a time. Every run of the whole suite on a machine takes one
  lock first: `cargo xtask suite`, the suite in `cargo xtask merge`, and
  the CLI layer of `cargo xtask test` and of `cargo xtask coverage`. A run
  that waits says what it waits for when it starts to wait and every
  minute after that. The system frees the lock when its holder ends,
  however it ends. A Linux container that starts while such a run goes
  on takes half of the cores.
- One run a change. A whole run that passed leaves a record: the hash of
  the tree that it tested, the toolchain, the system, the machine, and the
  switches in the environment that change a build or a test. The merge
  reads the record of the tree that it is about to test. When that record
  counts, the merge says so in one line and runs no suite.

A run leaves a record only when it ran every test and passed, when every
file in the checkout was committed at its start and at its end, and when
the checkout builds in its own folder. A run that fails deletes the record
of its tree. A record counts for a day, on the machine and with the
toolchain that wrote it. A record of a run on a locked screen counts only
while the screen is locked again, since the tests that read text passed
without reading. The records lie in the repository's git folder
(`loveletter/suite-passed/` there), which every worktree shares and which
git sends nowhere.

The plain command still runs the suite. It takes no turn and leaves no
record, and the script names `cargo xtask suite` when it starts.

Every gate (`cargo xtask test`, `ui-macos`, `ui-windows`, `coverage`, `linux`) has the
build folder pruned before it runs or while it runs, as `cargo xtask prune`
prunes it. The prune deletes the
older copies of each crate and test, but it keeps a copy that a kept build
still depends on. It learns what each build depends on from cargo's
fingerprints (`.fingerprint/*/*.json`), not from the age of the files: a
dependency that every build reuses keeps the files of the day that it was
built.

The prune never deletes a file under a running compile. Before it touches
a profile (`target/debug`, say), it takes cargo's own locks there, in the
order that cargo takes them. It holds them only while it prunes that
profile, so a build that starts meanwhile waits for the prune. When a build
holds a profile, `cargo xtask prune` leaves that profile alone and says so.

A gate with more room on the disk than its floor (below) prunes nothing
itself. It reads the free space off `df` and starts at once. For each
profile, it starts a prune in the background, whether a build holds the
profile or not. That prune waits for a build there to end, as cargo waits,
and then prunes the profile. It writes what it does to a log in the build
folder, such as `target/prune/debug.log`, and the gate says where. A gate
may itself build in a profile: `cargo xtask test` builds in
`target/instrumented/debug`, `ui-macos` builds this Mac's text reader in
`target/xtask` (`--host` builds the suite in `target/debug`), and
`coverage` builds in both. The prune of such a profile waits for the gate to
end. So it never holds a lock that the gate's own build needs, and it never
deletes a file that the gate is about to use. Only one prune waits for a
profile at a time, and it gives up after an hour. The VM and the container
end with a prune that first waits for the prunes in the background, since
the machine stops them when it shuts down. With less room than the floor, the
gate prunes the free profiles itself. Then it waits for the held profiles,
and says so. It stops waiting after five minutes in all, and leaves the
profiles that are still held to the next gate. `cargo test` gives the lock
up once it has compiled, so the wait is usually short. A gate reports the
room on the disk, and `cargo xtask prune` by hand also reports how much the
build folder holds.

The prune also deletes the newest copy of a crate or test when cargo
cannot use it as it is. A copy's fingerprint names the fingerprint of each
crate that the copy was built against. When no kept copy carries that
fingerprint any more, cargo would build the copy again before it uses it.
So the prune deletes the copy, and then the copies built against it. A
copy with no fingerprint folder goes for the same reason. The prune looks
for a crate only where cargo would look: in the copy's own profile
(`target/debug`, say), or in the host's profile for a build for another
platform. `target/instrumented` is a build folder of its own. A copy stays
while cargo builds a crate that the copy was built against, and after that
build failed: cargo empties the crate's fingerprint until a build of it
ends.

A fingerprint folder whose crate has no files left only makes cargo build
the crate again. So in a profile that no build holds, the prune deletes
such folders too. Builds that stopped or failed leave them, and so did
earlier prunes. Two kinds of folders stay: rustdoc writes its pages to
`target/doc`, and cargo names a shared library of the workspace without a
hash. The prune also tells a crate's build script apart from each run of
it. Cargo links the script again in every build that plans it, so the
script's folder can look hours newer than a run that cargo can still use.
The run stays.

When cargo builds a crate or test again, rustc leaves the object files
(`.rcgu.o`) of every earlier build beside the new ones, and the prune
deletes them. A test or another program keeps the latest build's object
files, because on macOS a backtrace reads its file and line numbers from
them. A library keeps none of its object files beside its rlib, not even
the latest build's. rustc packs the same files into the rlib, and a
program that uses the library records the files inside the rlib, so a
backtrace reads them there. A crate that is also a shared library keeps
its object files, as a program does. Coverage needs no object files:
llvm-cov reads its counters from the programs. rustc gives the
object files of one build a mark of their own, the last part of the name
before `.rcgu.o`. The times of the files cannot tell the builds apart:
rustc reuses the object files that did not change under the new mark, and
they keep their old times. So the prune reads the latest build's mark off
the files written since that build began (`invoked.timestamp` in the
fingerprint folder). A build that reused every file wrote none, as when
only a crate that it depends on changed. The system notes the time of
every link on the file itself, and no program can set that time back. So
the prune also deletes the object files that nothing has linked or written
since the build began. It leaves a crate's object files alone while the
crate is being built, and after a build of it failed. A reused object file
has several names, and the prune counts its room only when it deletes the
last name, so its report and `--dry-run` say what the disk gets back. The
report also says where that room came from. It names copies that cargo
cannot use, libraries' object files, earlier builds, and the fingerprint
folders of builds whose files were already gone.

Then the gate refuses to start with less than 15 GB free, and names
what to delete; `LOVELETTER_DISK_FLOOR_GB` sets another floor. When the
prune leaves too little room, the gate also deletes what no build has used
for two weeks, before it refuses. It keeps what the builds of those two
weeks depend on. When a fingerprint cannot be read, the prune goes by name
alone, and a gate short of room keeps every unused build in `deps`,
`examples` and `build`.

Cargo copies each program to the top of its profile
(`target/debug/loveletter`, say), and the prune keeps these copies, because
a person may still run them. A gate short of room deletes such a program
when no build has made it for two weeks and no copy in `deps` or
`examples` carries its name. `cargo xtask prune` keeps these programs and
lists them with their sizes, so that a person can delete the ones that
nobody runs. `cargo xtask prune
--dry-run` deletes nothing: it says what the prune would delete, and what a
gate short of room would delete on top.

All of this holds for the build folders of cargo up to 1.99. Since Rust
1.100, cargo keeps each crate's build in a folder of its own
(`build/<package>/<hash>`) and writes nothing to `deps`. In such a build
folder the prune deletes the incremental caches and the folders that an
older cargo left (`deps`, `.fingerprint`, the build scripts' folders),
which no build reads again. Older copies of a crate go there as in the
older layout: each copy is one folder, the newest of each kind stays with
what was built in the same sitting and what a kept copy was built
against. The prune keeps every program at the top.

The VM run does the same inside the VM, with a floor of 10 GB: the VM's
disk is fixed at 60 GB, and a cold build of the suite takes 6.5 GB there. A
floor set on this Mac reaches the VM too. The VM run also removes the Rust
toolchains that `rust-toolchain.toml` no longer names. `--setup` turns off
the VM's automatic software updates and deletes the updates that the VM has
already downloaded. The VM keeps the macOS that it was set up with, so an
update that it downloads would only take room on its disk. Run `cargo xtask
ui-macos --setup` again to give an existing VM this step.

`cargo xtask ui-windows --setup` makes the Windows test machine once. It is
a Windows 11 ARM64 virtual machine in UTM (`brew install --cask utm`). The
setup needs the Windows 11 ARM64 ISO from Microsoft in `~/Downloads`, or
named with `--iso <path>`. It asks nothing, and nobody needs to watch it:

- The xtask writes the VM itself: 6 cores, 8 GB of memory, a TPM 2.0,
  Secure Boot, and an 80 GB disk that grows on the Mac as Windows fills it.
- A second, small CD holds the answers for Windows Setup
  (`tools/windows-vm/autounattend.xml`). Setup installs Windows 11 Pro
  without activating it. It creates the administrator `loveletter`
  (password `loveletter`), and Windows logs that account on at every start.
- The answers CD also carries the driver for the VM's network card, taken
  from UTM's guest tools, and Microsoft's OpenSSH installer. Only this
  Mac's key logs in over SSH.
- Over SSH, the setup installs rustup with the toolchain that
  `rust-toolchain.toml` names, for `aarch64-pc-windows-gnullvm`, with the
  `x86_64-pc-windows-gnullvm` target. llvm-mingw gives both their linker.
  These are open-source LLVM tools, so no Microsoft build tools are
  needed. A check builds a small program for both machines and runs both;
  the x86_64 one runs through Windows' own x64 emulation.

The setup commands check what they download. Each file that a setup step
fetches and then runs or installs has its SHA-256 written beside its address
in the code:
- llvm-mingw, on the Mac and in the Windows VM;
- the NuGet packages of the Windows App SDK;
- UTM's guest tools and the OpenSSH installer;
- rustup's installer, in the Linux image and in both VMs.

A file with another SHA-256 is deleted, and the step stops and says which
file it was. A new release changes the address and the SHA-256 together.
rustup, cargo and apt check what they fetch themselves. The macOS image is
not pinned: the setup takes the newest one from Apple's own catalog.

The VM has no window, so it never takes the keyboard of the person at the
Mac. The xtask reads the VM's screen through QEMU's monitor and saves it
every five minutes of the install, in
`~/Library/Application Support/Loveletter/windows-vm/screen.png`. That
folder also holds the VM, its SSH key and the downloads. After the
install, the setup takes the CDs out of the VM, so the VM no longer holds
the ISO. The ISO in `~/Downloads` can then be deleted. Running `--setup`
again finishes a setup that stopped after the install. An install that
stopped starts over, since Windows Setup cannot go on from halfway. A VM
that writes nothing to its disk for ten minutes during the install is
turned off and on: Windows' restart once hung the VM's firmware. A new VM
needs 40 GB free on the Mac, and the setup stops the install when the Mac
falls under the gates' floor.

`cargo xtask ui-windows --run "<command>"` runs one PowerShell command in
the VM. It takes the copy of the tree, starts the VM, copies the tree in
over SSH, runs the command there and leaves the VM up for the next run
(see below). The build folder stays
on the VM's disk (`C:\loveletter-vm\target`), so the next run builds only
what changed. A command does not start while the VM's disk has less than
10 GB free. A measured run also needs the room that its instrumented
build, about 30 GB, does not hold yet. Every run prunes the build folder when it ends. `--desktop` runs the command in the desktop session that is
logged on, where UI Automation sees the windows: a program that SSH starts
has no desktop. The same VM runs the x86_64 build through Windows' own
x64 emulation, so one VM checks both machines:

```sh
cargo xtask ui-windows --run "cargo test -p loveletter-format --target x86_64-pc-windows-gnullvm"  # (example)
```

`cargo xtask ui-windows [scenarios…]` runs the blackbox UI scenarios in
the VM, as `ui-macos` runs them in its VM. It needs the VM that `--setup`
made, and nothing else on the Mac. Without names, it runs every scenario
that compiles for Windows: every file whose `cfg` does not leave Windows
out. The Windows app runs every command, so it must pass them all.
The run goes like this:

- It takes the copy of the tree, starts the VM and copies the tree in, as
  `--run` does. A VM that already runs and answers is used as it is.
- A plain run (in a worktree, or with `--x64`) builds the scenarios and
  the programs that they drive on the Mac, with llvm-mingw, and copies
  them in with the tree. The VM only runs them. After a change to
  `loveletter-font`, one scenario answered in 3.5 minutes this way; the
  VM's own build had taken more than a quarter of an hour. Without
  llvm-mingw (`cargo xtask windows-toolchain` fetches it), and in a
  measured run, the VM builds them itself.
- It runs the scenarios one at a time in the desktop session. UI Automation
  sees only the windows of its own session, so the scenarios and the app
  must share the desktop.
- A first line gives the state of the VM: the size of its screen, whether
  trim is off, and the free room on its disk. A screen smaller than 1024
  by 768, or trim left on, comes with what to run to set it right.
- Before each scenario, a line says which one of how many it is, how many
  minutes the run has taken and about how many are left. The run ends
  with the scenarios that failed, each with the step at which it stopped.
- The VM keeps these closing lines of a plain run in a file as well. When
  the output from the VM breaks off before them, the run reads the file
  and prints the lines after one that says so:
  `ui-windows: the output of the scenarios broke off before its end, so what stands above is not all of it. The VM kept the result of the run:`.
- It leaves the VM up for the next run, because a start and a shutdown
  cost two to four minutes. A watcher shuts the VM down when no run has
  come for ten minutes, or at once when the Mac runs short of memory. A
  VM that a person started stays as it is.

The watcher belongs to no checkout. A run puts a copy of its xtask into
`~/Library/Caches/Loveletter/vm-watcher` and starts the watcher from the
newest copy there, so the watcher goes on when its worktree is removed.
One watcher runs at a time. When a run of a newer build comes, the
watcher of the older build ends within twenty seconds, and the new one
takes its place.

`--screens <folder>` saves the VM's screen into the folder every five
seconds while the scenarios run. Each picture is named by its scenario
(`012-notes.png`), and a picture the same as the one before is not kept.
So a person can see how a sheet looks in the VM without a loop of
`--screen` calls. Without the switch, a run still takes a picture every
five seconds while a scenario runs, and keeps the last three of each
scenario until the run ends. They go into the folder of a scenario that
failed (above), and the rest are deleted.

`--from <scenario>` runs every scenario for Windows from that one on, in
the same order: the rest of a run that stopped. When the VM stops
answering in the middle of a run, the error names the scenario that was
running, as the `--from` that goes on from it.

A VM that answers nothing (a boot that stopped at a screen, a guest
that froze) can still be looked at. `cargo xtask ui-windows --screen
<file.png>` saves its screen, and `--keys` presses keys in it, as QEMU
names them (`ret`, `down`, `shift+tab`). Both go through QEMU's monitor,
so they work while a run holds the VM.

A run that starts the VM does part of this itself. When SSH has been
silent for three minutes, the run reads the VM's screen once a minute with
this Mac's text recogniser. At Windows' recovery menu it presses Return
once, which chooses Continue and starts Windows. At Automatic Repair or a
stop screen, it says what the screen shows.

macOS can hold UTM and its QEMU at the lowest priority while it favours
another program. The VM then gets too
little processor time to answer. So half a minute after it starts the VM,
and at every later try to reach it, the run reads the priorities of this
Mac's programs (`ps -axo pri=,pcpu=,comm=`). It stops when two readings
five seconds apart find both of these facts:

- QEMU stands at priority 4 or below (31 or more is usual);
- a program that is not a part of macOS stands at priority 80 or above
  and uses a tenth of a core or more.

The message names that program and the command for later:

```text
`Renderer` runs at priority 97 and the system holds UTM's QEMU at 4: the Windows VM `loveletter-windows` would not answer, and nothing would run in it. Run `cargo xtask coverage --platform windows` when `Renderer` has ended
```

A QEMU at priority 4 without such a program stops nothing: that is App
Nap, or a VM that idles. `cargo xtask coverage` writes its report without
the Windows layers and lists the message in its last line. A start of the
macOS VM and a start of the Linux container read the same priorities.
They only print the two facts and go on, because nobody has measured
their programs beside a favoured one.

A scenario reads each control through the patterns that Narrator uses
(Invoke, Toggle, Value, Selection, ExpandCollapse). It types through the
keyboard of the VM's desktop. Windows sends typed keys only to the window
in front, so the driver brings the app's window to the front first. Nobody
works at the VM's desktop, so that window takes no one's keyboard. The
run is measured: each scenario leaves a coverage slice, which the Mac
fetches for the report. `cargo xtask windows` runs the crate and the CLI
tests there the same way. The CLI tests take an hour and a half in the VM,
against 25 minutes on the Mac (92 and 99 minutes in the two runs of
2026-11-24). A single test can take ten minutes there, so a command is
stopped for two hours of silence and not for its length.

A menu item of the Windows app is in no tree until its menu opens, as in
any Windows app. So the driver that looks for a menu item opens the menus
of the menu bar one after another, as a person who looks for a command
does, and closes them again before it types or clicks. The scenarios stay
the same on every platform.

The file picker that File › Open… shows is a window of Windows' own in
the app's process, so the driver reaches its controls as it reaches the
app's. The scenario `windows_open` types a file's name into the picker's
File name box and presses Return, or Escape to cancel, as a person does.

The scenario `open_font` does the same in the Linux app and in the macOS
app. Each scenario keeps two fonts in one folder and names a file without
its folder, so it also proves that the dialog starts beside the open font.

- The GTK dialog of File › Open… opens files, and a UFO is a folder. So
  choose a `.designspace`, or a file inside a `.ufo` folder to open that
  UFO. The scenario presses Ctrl+L for the dialog's path field, puts the
  name there and presses Return.
- The Open panel of macOS also chooses folders, so choose a `.designspace`
  or the `.ufo` itself. The content of that panel belongs to a service of
  macOS, and no key reaches it while the app is not in front. So the
  scenario selects the file's row by the name that a person reads
  (`Step::Select`) and presses Open. A row takes the selection only in the
  panel's list view, so the scenario first chooses List from the panel's
  view menu. The panel keeps that view for the app.

The scenarios `tab_walk`, `tab_walk_menu_sheets_1` to `_3` and
`tab_walk_other_1` to `_3` go through every window and sheet with the
keyboard alone, on the three platforms. They are seven files so that each
stays well inside the time that a run gives one scenario file. It opens each window or sheet and
presses Tab until the focus is back on the control that it began on; then
it does the same with Shift+Tab (`Step::ExpectTabWalk`). It closes a sheet
with Escape before it opens the next one in the same app.

- The walk fails when a press leaves the focus on no control, or on a
  control that has neither a name nor an identifier.
- It fails when the focus leaves a sheet for the window behind it, when a
  press moves nothing, and when the focus does not come back in 80 presses.
- It fails when Shift+Tab does not visit the stops of Tab in reverse.
- It fails when Tab meets other stops each time that it goes round, so
  that the ring never comes to rest.
- It asserts no order, so a change of a layout does not break it. It
  prints the stops of each sheet (`tab walk: …`), with the identifier, the
  role and the name of each, and a person reads there whether the order
  follows the layout.
- It cannot see whether the app draws the focus. A person checks that.
- The apps read one installed font that the walk builds, not the
  machine's fonts (`LOVELETTER_INSTALLED_FONTS`). So Reference Fonts reads
  in seconds, and the walk begins once the sheet's reading has ended.

A sheet that a menu item opens by itself needs no line in the scenario: the
walk takes it from the table of commands (`COMMAND_CONTROLS`). A window or
sheet that opens another way gets a row in `opened_otherwise` in
`tests/ui-blackbox/tests/tab_walk_surfaces/mod.rs`, which says how to open
it. The check
`every_surface_is_walked_with_tab` (run by `cargo test -p loveletter-ui-ids`)
fails when a window or sheet has neither. On macOS, Tab stops at every
control only when Keyboard navigation is on in System Settings, as it is in
the VM; where it is off, the walk says so and does not run.

The driver's own scenarios (`windows_driver`) drive `loveletter-test-window`,
a small window of Windows' own controls that the driver crate builds, so
that a step that fails on the app is told apart from a driver that cannot
do it. They prove each part of the driver: finding a control by its
identifier, pressing it, setting and reading a value, the focus and the
Tab order, typed keys, a drag with the mouse, where each control stands,
the clipboard, a context menu, long work, a picture of the window, and
Quit. `--setup` also installs the Windows App Runtime in the VM, for ARM64
and for x64, from the framework package in the SDK's NuGet package, so the
app starts there; the scenarios that the Windows app does not have the
controls for yet fail and say which control is missing.

While the VM runs, SSH reaches it by hand:

```sh
ssh -i ~/"Library/Application Support/Loveletter/windows-vm/loveletter-windows_ed25519" -p 52722 loveletter@127.0.0.1  # (example)
```

The README is checked both ways. Every command in it runs in the CLI tests
(`the_readme_commands_run`); lines marked `# (app)` or `# (example)` are
skipped there, and `# (macOS)` runs on macOS only. Every command in the
CLI's command table and every built-in template is named in it
(`every_command_is_in_the_readme`), so a new command without its line here
fails the build.

Every test command keeps the coverage report current. `cargo xtask test`,
`cargo xtask ui-macos` and `cargo xtask linux` build instrumented (in
`target/instrumented`, apart from plain builds). The Windows VM's runs do
not build instrumented yet, so the report has no Windows slices. Each replaces only its own
slice of the report: a UI run of two scenarios refreshes those two. Then it
re-assembles the report in `tests/coverage/`, which is committed with each
change. The report is one page, `tests/coverage/index.html`, with its style
inside it. The page shows the total and each layer's share, every file in
three orders, and every layer's last test run. Each file opens to its
source, with each line marked as run (and by which platform and layer) or
not run. Beside the page, `report.md` lists every file as a table, and
`totals.json` holds the total that `coverage-check` compares with main's.
Each slice shows when and from which commit it was taken, and one
taken before the code it covers changed is marked stale, with the command
that refreshes it; `coverage-check` refuses to compare a report with stale
slices. It also takes no such report as the one to compare with: when the
committed report on main has stale slices, the check compares with the
last committed report that had none, and says which. A report of slices
from two trees counts a file's lines as they stood in both. A UI scenario that fails in a whole run runs once more. When it
passes the second time, the run says `passed only when run again` and names
it, on the three platforms in the same words. The folder of its first run
then moves to `target/coverage/came-and-went/<platform>/<scenario>/`, and
the line names that folder: the second run prints over the first one, and
the folder keeps the fault as it was when it came. Its slice keeps the step that
failed first, and the page, `report.md` and `totals.json` name the scenario
until it passes at once: it is a fault that comes and goes, to look at.
`report.md` names the folder too.
`cargo xtask coverage` runs everything for one fresh report.
CI publishes the report as the `coverage-report` artifact of every run (and
on GitHub Pages while the repository is public) and fails a change whose
total drops below main's.

The same commands keep how long each test took: `target/coverage/timings.md`
lists every layer's tests slowest first, with the layer's time end to end and
the processor time it took (read from the shell's `times`), the processor
time against the layer's budget (1.5 times what it took when the budget was
set, so other work on the machine does not move it), and the ten slowest are
printed at the end of the run, so a test that creeps up is seen on the run
that made it slow.

## Read more

`AGENTS.md` for how the project works (TRIZ, Nielsen's heuristics, the
inverted test pyramid), `loveletter schema` for the full command table, and
the `coverage-report` artifact of the latest CI run (or
`tests/coverage/index.html` after `cargo xtask coverage`) for test coverage
across every layer.

## Licence

loveletter is under the MIT License. The text is in `LICENSE`.

The data that loveletter carries from other projects keeps its own notice,
at the top of the file that holds it: the Unicode data
(`crates/loveletter-font/src/unihan.txt`, `han_variants.txt`) and Henry
Chan's Han structures (`han_ids.txt`).
