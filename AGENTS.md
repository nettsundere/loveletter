# AGENTS.md

Guidance for AI agents and contributors working on **loveletter**.

## Project summary

- **Language:** Rust (stable toolchain, 2024 edition).
- **Targets:** macOS, Linux and Windows desktop. Windows builds for ARM64 and x86_64 (`aarch64-pc-windows-gnullvm`, `x86_64-pc-windows-gnullvm`, with the open-source LLVM toolchain), and is tested on ARM64 in a UTM virtual machine on the Mac.
- **UI:** native platform UI. Prefer the platform's own widgets and conventions over cross-platform lookalikes.
- **Method:** problems are analysed with TRIZ; interfaces are judged against Nielsen's ten usability heuristics.
- **Surfaces and their audiences:** the GUI is for humans. The CLI is for humans and agents. Every capability lives in the CLI first, with a JSON reply, a JSON Schema entry and a plain-language error with a next step, so an agent can discover and drive the whole tool from the binary alone. The GUI shows the same state and offers the same operations and nothing more; its job is to let a person watch, steer and correct what an agent does. Every command runs from the GUI as well, and the GUI shows the command's output in the platform's own widgets. A feature that exists only in the GUI is a bug, and so is a command that exists only in the CLI.

## Working principles

### 1. TRIZ as the way we think

TRIZ is not a form to fill in. It is how we look at every problem, from a data structure choice to a layout question. The habit is: refuse to trade off, look for the contradiction, and dissolve it.

TRIZ here is a way of thinking, not a ceremony. Every step below, and every line of the backlog form, is a place where a contradiction gets found. So do not skip a step, shorten it, or treat it as paperwork, even when the answer seems obvious. If a step looks empty, do it anyway and say what it showed. When a step seems to add nothing, the fault lies in how it was done, not in the step. Do it properly, and show the thinking in the report: the reader checks the reasoning, not only the result.

**The mindset**

- **Every hard problem hides a contradiction.** When a solution feels like a compromise, that is the signal. Ask what improves and what gets worse, and hold both in view instead of picking a side.
- **Aim at the Ideal Final Result.** Imagine the version where the problem does not exist and nothing was added to remove it. The gap between that and the current design is where to work. A feature that needs a setting to be tolerable is not yet at the ideal.
- **Separate before you add.** Most contradictions dissolve when the two demands are split by time, by place, by condition, or by level of the system. Try that before adding a mechanism, a flag, or a layer.
- **The system already has what you need.** Look at what exists first: OS services, data already in memory, a crate already in the tree, a widget the platform already provides. New parts are a last resort, and each one is a new source of contradictions.
- **A fix that creates a worse problem is not a fix.** Think through what the change harms. Solve that too, or find a different move.
- **Evolution has a direction.** Systems move toward more dynamic, more segmented, more self-serving, and more ideal. When choosing between designs, prefer the one further along that path.

**Moves that come up constantly in software**

Treat the 40 inventive principles as a vocabulary. These earn their keep most often:

- Segmentation: split into independent modules, crates, or processes.
- Taking out: move the troublesome part somewhere it does no harm.
- Local quality: stop treating different cases uniformly.
- Merging: combine operations that always happen together.
- Prior action: precompute, cache, prepare state ahead of time.
- Dynamics: let structure adapt at runtime rather than fixing it at build time.
- Self-service: idempotent operations, auto-recovery, systems that repair themselves.
- Feedback: close the loop and measure.
- Copying: a cheap approximation where the real thing is expensive.
- Discarding and recovering: short-lived resources, dropped and reused.

When you find yourself writing "add an option for both", "just make it bigger", or "handle that in a special case", stop. Name the contradiction and try a separation or a principle first.

**Where the vocabulary goes, and where it does not.** The backlog is where the thinking is decided, so every item in it is written as a TRIZ problem (below). Do not tag commit messages and code comments with principle names (*Separation by condition*, *Local quality*) where the move is just a fix: say what changed and why in plain words. The method is how we think, not a label on every line.

**Every backlog item, in this form.** An item that is added to the plan, or rewritten there, opens with these lines before its facts:

- **Contradiction:** what gets better and what gets worse when the obvious fix is made. A task with no contradiction says so in one line.
- **Ideal Final Result:** the state in which the problem is gone and nothing was added to remove it.
- **Resources:** what the system already has that could solve it: data in memory, a crate in the tree, an OS service, a part of the font.
- **Move:** the separation (in time, in place, by condition, by level) or the inventive principle that dissolves the contradiction, or the moves tried and why they failed.

Then follow the facts: what was seen, with numbers, and who saw it. An item that only patches one case (a glyph placed by hand, a setting for one font) also names the rule that would make the patch unnecessary.

**Performance problems — time, memory and size — step by step**

A resource problem is diagnosed and fixed the same way whatever the resource is: time (a slow test, a UI that stalls, a font that takes too long to build), processor or memory (a command that saturates the cores or the RAM), or size (a history file of a gigabyte, a build folder that fills the disk, a report of hundreds of files). Work it as a TRIZ problem end to end. Do not optimise the first hot spot you notice; put the target and the measurement in place first. In the steps below, "cost" means the resource the problem is about: seconds, processor seconds, bytes of memory, or bytes on disk.

1. **State the problem from the user's point of view.** What does the person (or the agent driving the CLI) experience: a wait, a full disk, a machine that swaps? How much is too much? A problem without a target is not yet a problem.
2. **Understand the current flow carefully.** Walk the code from the user's request to the result and list, in order, every step that spends the resource (that the user waits on, or that holds memory, or that writes what is stored) and what each step does. No diagram required — just a careful, complete accounting of the steps and how they call each other.
3. **State the Ideal Final Result from TRIZ.** The version where the cost does not exist (no wait, no memory held, nothing stored that could be derived) and nothing was added to remove it, as the mindset above defines it. Keep it as the reference for every later step.

When profiling already names the costly function or file, skip straight to step 7.

4. **Measure each step of the current flow, in bulk first.** Read or add logs to time each block, and read or add logs (or read the code) to size the data each block moves and the memory it uses, peak resident size and what each block allocates. A missing instrument is not an excuse to guess. Also record the whole run's wall time against its processor time and how many cores were busy: if wall ≈ processor while cores sit idle, the cost is serialization, not any block, and the move is step 9, not a faster block. For a size problem, take the stored thing apart: its records by kind and by size, the largest of them, and what inside a record takes the room (data that could be derived again, data repeated in every record, data no reader uses).
5. **Annotate each step with the numbers** from step 4: time, data volume, memory, and bytes stored.
6. **Rank the steps by cost.** The bottleneck is the block that costs the most of the resource in question, not the one that is easiest to fix.
7. **Analyse the problem blocks deeply.** Profile them to find their potential — what the same work costs done well.
8. **Reality check.** Confirm that fixing the current blocks as they are can reach the target from step 1. Do not optimise toward a floor that still misses the goal.
9. **If it cannot, go back to the potential experience (3) and change the steps toward it.** The result the user wants is what matters; the steps are only the current way to it, and they can be changed freely toward the Ideal Final Result. Take steps out, swap them for a different algorithm that does less work, or restructure the enclosing stage — separation in time, place or condition, taking-out, merging, a supersystem move. The contradiction usually lives in the stage, not in the step.
10. **Describe the new flow** from the current (2) and the potential (3) — what will actually ship.
11. **Write the gap analysis.** In: step 1 and the new flow. Out: the list of tasks that move from "now" to "will be".
12. **Fix the cause, not the symptom.**
13. **Verify with the same logs you collected.** Re-measure against the target and record the actual result. A change that did not move the number is not a fix.
14. **Explain what was done and why.** Say what changed and the reason it fixes the cause from step 12, in the words of the measurement or profile that found it, not a story added afterwards.

The report of a resource problem shows the thinking, not only the before and after numbers:
- the current flow with its numbers (steps 2, 4 and 5);
- the Ideal Final Result (step 3);
- the new flow (step 10);
- the gap analysis (step 11).

The cause usually shows up there: in the stage around the steps, not in the step that profiled hottest.

### 2. Nielsen's heuristics for UI

Every UI change must be checked against all ten. Treat them as a lens you apply while designing, not a checklist run afterward.

1. **Visibility of system status.** Long operations show progress. Saving, syncing, and background work are visible. Never leave the user guessing whether an action happened.
2. **Match between system and the real world.** Use the user's vocabulary, not internal names. Order and group items the way the user thinks about them.
3. **User control and freedom.** Undo and redo work everywhere state changes. Cancel is always available on long operations. Destructive actions can be reversed or confirmed.
4. **Consistency and standards.** Follow the platform's Human Interface Guidelines on macOS, the GNOME HIG on Linux and the Windows design guidance on Windows. Use standard shortcuts, menu layouts, and dialog button order for each platform.
5. **Error prevention.** Validate early. Disable or hide actions that cannot succeed. Prefer constraints over error messages.
6. **Recognition rather than recall.** Show options, recent items, and current state. Do not require the user to remember values from another screen.
7. **Flexibility and efficiency of use.** Keyboard shortcuts for everything a power user repeats. Accelerators must not be the only path.
8. **Aesthetic and minimalist design.** Every element competes for attention. Remove what does not serve the current task.
9. **Help users recognize, diagnose, and recover from errors.** Errors are plain language, say what happened, and offer a next step. No raw error codes or stack traces in the UI.
10. **Help and documentation.** Where help is needed, it is contextual and short. Tooltips and empty-state hints before manuals.

### 3. Rust conventions

- **Toolchain:** stable Rust. Pin with `rust-toolchain.toml`.
- **Formatting and lints:** `cargo fmt` and `cargo clippy --all-targets -- -D warnings` must pass before commit.
- **Errors:** library code returns typed errors (`thiserror`). Binaries may use `anyhow` at the top level. No `unwrap` or `expect` outside tests unless a comment proves it cannot fail.
- **Unsafe:** no `unsafe` outside the platform crates (`loveletter-ui-macos`, `loveletter-ui-gtk`, `loveletter-ui-windows`, `loveletter-ui-driver`, `loveletter-ocr`, `loveletter-process`), where the platform bindings force it. There, every `unsafe` block is as small as possible and has a `// SAFETY:` comment. If a piece of UI code can be written without `unsafe` (an `Rc` instead of a raw pointer, a safe wrapper instead of a `msg_send!`), it is.
- **Async:** UI work stays on the main thread. Long work runs on a background task and reports back through channels or platform-native callbacks.
- **Testing:** unit tests next to the code, integration tests in `tests/`. UI logic is separated from rendering so it can be tested without a display.
- **Dependencies:** each new crate must earn its place. Prefer well-maintained crates with few transitive dependencies. Run `cargo deny check` before committing.
- **Structure:** a workspace with a platform-neutral font crate (`loveletter-font`: model, operations, sessions, layout, templates), thin per-platform UI crates, a `loveletter-ocr` crate that reads letters off a picture with each platform's own recogniser (Vision on macOS, Tesseract on Linux, Windows.Media.Ocr on Windows), and a `loveletter-process` crate that holds the other platform services: it runs other programs (process groups and signals on Unix, job objects and console events on Windows) and finds installed fonts on Windows (DirectWrite). Business logic never imports platform code.
- **Performance habits.** Every slow spot found so far was one of these five;
  read them before writing a loop over the font.
  - *Derive once, keep it beside the source.* Parse, sort or cut a thing when
    it is loaded or written, store the derived form next to the stored one,
    and read that afterwards. Outline text re-parsed on every read
    (`SvgPath::to_bezpath`), kerning rows re-sorted for every candidate
    (`PairRows`), extrema re-cut for every row (`MonotonePieces`) were each
    a tenfold cost.
  - *Per batch, not per op.* An index over the font (who is drawn on whom,
    which forms follow which letter) is built once at the start of a batch
    and read by every op; checks run once at its end. Rebuilding it after
    each op of a batch made a join run quadratic.
  - *Compare by stamp, never by clone.* A stamp is a cheap marker that moves
    whenever the thing moves (a content hash such as `outline_sha`, a file's
    modification time, a version counter such as `JOIN_ENGINE`): equal
    stamps prove equal things without reading them. To learn what a change
    moved, read the record of the change (the history names its glyphs;
    `ink_places` keeps their files) or compare stamps. Cloning the font and
    diffing it cost 2.4 s per run.
  - *Work in the unit the person waits on.* A one-glyph edit saves one
    glyph (`save_changed`), reloads the `.glif` files that moved, and
    reviews the glyph against a sample of the set, not all 19,000. A
    per-glyph action that touches the whole font is the bug to fix.
  - *Parallel only where independent; UI on the main thread.* `par_iter`
    over glyphs for measuring and drawing; nothing on the main thread that
    waits. Wall ≈ processor time with idle cores is serialization, not a
    slow block (the method's step 4).
  - Measure in release builds; test budgets are processor seconds.

### 4. Native UI on macOS, Linux and Windows

- **macOS:** AppKit via `objc2` and `objc2-app-kit`. Follow the Apple Human Interface Guidelines. Respect system appearance (light and dark mode, accent color, reduced motion). Ship a `.app` bundle with `Info.plist`, signed ad hoc (`codesign --sign -`).
- **Linux:** GTK 4 via `gtk4-rs` and `libadwaita` as the default. Follow the GNOME HIG. Respect the desktop theme, scaling, and accessibility settings.
- **Windows:** WinUI 3 (the Windows App SDK) from Rust, through Microsoft's `windows` crate. A view's layout is XAML markup, which the app reads at run time (`XamlReader.Load`, through `markup.rs`). The Rust code finds the controls by the names that the markup gives them (`x:Name`) and sets what the markup cannot know: the handlers, the identifiers from `loveletter-ui-ids`, and the captions, which follow the language. Only what depends on data is built in code: the fields of a form, the rows of a reply, a drawing surface. The app is not written in C#, and it has no XAML compiler: the Mac lints and builds it with the open-source toolchain. The download holds only loveletter's own files: the app uses the Windows App Runtime that is installed on the PC, and says at start what to install when it is missing. Follow the Windows design guidance (Fluent 2). Respect the system's light or dark mode, accent colour, contrast themes, text scaling and animation settings. Canvases (the glyph editor, the rows the tool draws) are Direct2D and DirectWrite surfaces with a UI Automation provider of their own.
- **Shared rules:**
  - Platform widgets over custom drawing. Custom drawing only when no native widget exists, and it must support the platform's accessibility API.
  - Keyboard navigation and screen readers work on every screen.
  - Menus, shortcuts, and dialog button order follow each platform's convention, even when they differ.
  - No web views for the main UI.

**One icon everywhere: the sealed envelope.** Every place where a system shows the app's icon shows the cream envelope with the red heart seal from `assets/` (`logo.svg` is the master; `assets/README.md` lists the files and how to make them again). No app ships with a system's default icon, and no surface draws another picture for the app.

- **macOS:** the bundle carries `Loveletter.icns` (`CFBundleIconFile`), and a program run outside a bundle sets the same picture as the application's icon at start. It shows in the Dock, the app switcher and Finder.
- **Linux:** the app registers the icon `loveletter` with the icon theme at start and makes it the default icon of its windows; the desktop entry (`assets/nettsundere.loveletter.desktop`) names the same icon. It shows in the dash, the window switcher and the About dialog. A GNOME header bar shows no icon, and the app adds none there.
- **Windows:** `assets/Loveletter.ico`. The window takes it at start (`AppWindow.SetIcon`), for the title bar, the taskbar and the task switcher, and the build puts it into the program file as a resource, for File Explorer.
- A change to the artwork changes `logo.svg` first, and every file made from it in the same change. A new window, dialog or installer takes the icon from these files.
- The pictures at the top of the README (`assets/screenshots`, taken by `cargo xtask picture`) show the icon wherever the system shows it. A picture with a default icon is a bug in the app, not in the picture.

**Accessibility is a requirement, not an extra.** A screen that a person cannot use with the keyboard alone, or that a screen reader cannot read, is broken, and the change that breaks it does not land.

- Every control has a role and a name in the person's language that says what it does; VoiceOver on macOS, Orca on Linux and Narrator on Windows read that name. An identifier for tests is never what a screen reader announces: tests find controls by the platform's identifier field (AXIdentifier on macOS, AT-SPI's AccessibleId on Linux, UI Automation's AutomationId on Windows), not by the name a person hears.
- Every action is reachable by keyboard, in a focus order that follows the layout, with the focus visible.
- Nothing is shown by colour alone; text and controls keep their contrast and follow the system's text size, increased contrast and reduced motion.
- Canvases and pictures (the glyph editor, the sheets and rows the tool draws) say in words what they show, as the blackbox scenarios already read them.
- Every UI change is checked with the keyboard and with the platform's screen reader before it is called done, and its blackbox scenario reaches its controls through the accessibility tree.

**Each app looks and behaves like an app of its platform.** Nielsen's heuristics say whether a screen is usable; the platform's design guide says whether it belongs on that desktop. A person who uses the Mac every day should not be able to tell the macOS app from one Apple made, and the same holds for a GNOME user and the Linux app, and for a Windows user and the Windows app. Check every UI change against the guide of its platform, as against the ten heuristics.

- **macOS, the Apple Human Interface Guidelines:**
  - Structure: a document window per font, with a toolbar for the frequent actions and a sidebar or inspector where the guidelines put them. Use sheets for a task bound to a window, separate windows for tools that stay open, and a Settings window (⌘,) for preferences.
  - Controls: standard AppKit controls at their standard sizes and spacing, SF Symbols for icons, and the system font. Never style a control by hand into something the platform already offers.
  - The menu bar: the app, File, Edit, View, the app's own menus, Window and Help, in that order, with the standard items and shortcuts in each. An item that cannot act now is greyed out, not hidden.
  - Behaviour: undo for every change; Esc and ⌘. cancel; ⏎ presses the default button; the window remembers its size and place.
  - Appearance: light and dark mode, the accent colour, increased contrast, reduced motion and transparency, all from the system.
- **Linux, the GNOME Human Interface Guidelines with libadwaita:**
  - Structure: a header bar in place of a title bar and menu bar, with the primary menu (☰) on the right and the main actions in the header bar. The layout adapts to narrow windows.
  - Controls: libadwaita widgets (preference pages and rows, toasts for short notices, dialogs that follow the libadwaita pattern) and symbolic icons from the icon theme.
  - Behaviour: the GNOME keyboard shortcuts, a shortcuts window, and the dialog button order of GNOME (cancel on the left, the action on the right).
  - Appearance: the system's light or dark style, its accent colour, and its text scaling.
- **Windows, the Windows design guidance (Fluent 2) with WinUI 3:**
  - Structure: a window per font with its title in the title bar, a command bar or a menu bar for the frequent actions, navigation or panes where the guidance puts them, and Settings as a page of its own.
  - Controls: WinUI 3 controls at their standard sizes and spacing, Segoe Fluent Icons, and the system font (Segoe UI Variable). Dialogs are `ContentDialog`s.
  - Behaviour: the Windows keyboard conventions, access keys (Alt and an underlined letter) and F10 for the menu, and the dialog button order of Windows: the primary button first, on the left, and Cancel last.
  - Appearance: light and dark mode, the accent colour, contrast themes, text scaling, and the animation setting, all from the system.

### 5. Testing: inverted pyramid, blackbox at every level

The largest and primary layer is **blackbox end-to-end UI testing**. The real app binary is driven from outside through the platform accessibility API (macOS AX, Linux AT-SPI, Windows UI Automation) and verified through what a user or a screen reader can observe, plus the files it writes.

- **Go down only when necessary.** Each lower layer (crate integration, unit) exists only for behaviour the layers above cannot reach or cannot verify reliably. The CLI e2e tests are not such a layer: the CLI is a surface of its own, for agents, and every command has its CLI e2e test. Every unit test module and every crate integration test file says why the CLI and the UI could not own its tests:
  - the reason is a comment that starts with `// Why not the CLI or the UI:`, right above the module's `#[cfg(test)]` line or at the top of the module or the file;
  - when the CLI could own the tests but lacks something, the reason starts with `moves up to the CLI:` and names what the CLI lacks;
  - a check (`every_test_below_the_cli_and_the_ui_says_why_it_is_there`, run by `cargo test` and first by `cargo xtask test`) names each place without a reason, so none can land.
- **Blackbox always.** Tests touch only the public surface of the thing under test: the accessibility tree for UIs, the built binary for the CLI, the `pub` API for crates. No test hooks into internals, no `pub(crate)` reach-through, no mocks of the font crate inside UI tests.
- **A pin of a drawing is a ceiling, not a number.** A test that records what the drawings measure today (a review count, the list of glyphs still crowded, a kern digest) states the invariant it protects, and pins it as a bound that only moves down: "no more than these crowd", "the counts do not rise past", never "exactly 71". A drawing pass then clears debt without touching the test, and a regression still fails. Equality is for what must not move at all: a format version, a digest the reply promises, a value the README shows.
- **Same scenario, every surface.** A UI scenario ends by asserting that the GUI state equals what the CLI reports for the same font. The GUI adds nothing the CLI cannot do, and the tests prove it.
- **Ships together.** Every new command or UI action lands with its blackbox UI scenario and its CLI e2e test in the same change.
- **The README is always up to date.** A change that adds, removes or changes what a person or agent can do (a command, a flag, a menu item, a sheet, a default, a template, a script) updates `README.md` in the same change. Both directions are checked by tests, so neither a stale nor a missing entry can land:
  - every `sh` line in the README runs in the CLI tests (`the_readme_commands_run`), so a stale example fails the build;
  - every command in the CLI's command table and every built-in template is named in the README (`every_command_is_in_the_readme`), so a missing one fails the build.
  A worker that changes behaviour re-reads the README sections it touches before finishing, not only the line it added.
- **Every command runs from both apps.** `COMMAND_CONTROLS` in `loveletter-ui-ids` names, for each command in the CLI's command table, the control that runs it and the place where the app shows its reply. Both apps set the same identifiers on their controls. A check (`every_command_runs_from_both_apps`, in `crates/loveletter-ui-ids/tests/`) reads the CLI's command table, `COMMAND_CONTROLS` and the code of both apps. It fails in these cases:
  - a command has no control and is not on `COMMANDS_WITHOUT_A_CONTROL`;
  - a row names an identifier that one of the apps does not set;
  - a command on `COMMANDS_WITHOUT_A_CONTROL` has gained a control, or has left the command table.
  `COMMANDS_WITHOUT_A_CONTROL` is a ceiling, and it only shrinks. A new command lands with its control in both apps and its row in `COMMAND_CONTROLS`, never on that list.
- **Coverage is measured on `main`, not in a change's branch.** In its worktree, a change runs its tests plainly, without coverage, and commits no report. After changes merge, the tests run on `main` with coverage, and that run refreshes the one combined report and commits it.
  - Each test command keeps its coverage as a slice of its own: `cargo xtask test` the CLI and crate layers, `cargo xtask ui-macos` each macOS scenario that it ran, `cargo xtask linux` the Linux layers, `cargo xtask windows` the Windows layers and `cargo xtask ui-windows` each Windows scenario that it ran. A run replaces only its own slices and assembles one report in `tests/coverage/`. A run in a worktree assembles the same page in `target/coverage/` instead, says so in one line, and leaves `tests/coverage/` as it is.
  - The report is one page, `index.html`, with its style inside it. It shows every file on the three platforms and in every layer, each block of lines marked run (and by which platform and layer) or not, each layer's share, and each layer's last test run. So the inverted pyramid is measured, not assumed.
  - The tests themselves are not counted: files under a `tests/` folder and `#[cfg(test)]` modules are left out, so the report measures what the tests cover of the product.
  - Each slice records when it was taken and from which tree. A slice older than the code that it covers is marked stale.
  - Merges go on while a coverage run measures `main`. The report measures the commits that its slices name, and `cargo xtask coverage-check` compares it as it stands. When files have changed since its slices were taken, the check says which slices are stale and names the commands that refresh them, and the next run on `main` refreshes them.
  - `tests/coverage/` holds three committed files: `index.html`, `report.md` (every file as a table) and `totals.json`. A person opens `index.html` from git and sees the gaps in the testing. The slices, the merged `lcov.info` and the raw test times stay in `target/coverage/`.
  - `cargo xtask coverage-check` fails when the total on `main` drops below the last committed total. The total must not decrease. Two totals are compared only when one compiler counted both: compilers count the lines of one file differently, so the first report after a change of the pinned Rust version starts a new baseline, and the check says so in one line.
  - The combined total stays above 80% of lines. `cargo xtask coverage-check` fails a whole report at 80% or below, whatever the last total was.
- **Blackbox UI runs must exit gracefully.** Drivers quit the app through its own Quit action, never by killing it, so coverage profiles flush.

### 6. Licensing and vulnerabilities

Every dependency must be MIT-compatible so the project can be open-sourced under MIT at any time. Allowed: MIT, Apache-2.0, BSD-2/3-Clause, Zlib, ISC, CC0, Unicode, MPL-2.0. Anything GPL, LGPL, or AGPL in the Rust dependency tree fails `cargo deny check`. GTK and libadwaita are LGPL C libraries linked dynamically, which is acceptable. Check the license before adding a crate.

Every dependency is also checked against the RustSec advisory database. `cargo deny check` fails on known vulnerabilities, unmaintained crates, and yanked versions. Fix an advisory by upgrading the crate. If no fixed version exists, add an `ignore` entry in `deny.toml` with the advisory id, why it does not apply to loveletter, and when to revisit. Never ignore an advisory without a reason. Review the ignore list whenever a dependency is upgraded.

### 7. Naming

Call things what they are. A crate, module, type, test layer, or file is named by what it does in plain words: `ui-driver`, not `drive`; `blackbox UI tests`, not `L1`. No invented labels, no abbreviations, no code names. If a name needs a glossary, it is the wrong name.

Words that describe a position in an architecture rather than a job are banned as names: `core`, `common`, `base`, `util`, `shared`, `misc`, `helpers`. The crate that holds the font model and its operations is `loveletter-font`, not `loveletter-core`; a module of path maths is `geometry`, not `util`.

### 8. Writing for people

These rules apply to every text a person reads:

- the documentation (`README.md`, the plan files);
- the UI (menu items, labels, status lines, tooltips, errors and their hints, sheet text, and every translation in `loveletter-ui-text`);
- the CLI's messages and hints;
- code comments;
- commit messages.

Machine-generated text tends to pack meaning tightly, and readers pay for that. Clark, Martin and Mahowald (2026, ["Why is AI-generated language so hard to understand?"](https://arxiv.org/html/2610.29162v1)) measured which habits slow human readers down. Avoid these habits:

1. **Give actions to an actor.** The subject of an action is a person or a part of the program that acts. Write "the review reports a crack", not "the review says"; write "loveletter places the mark", not "the mark is seated". Avoid living verbs on lifeless things: a measure does not judge, and a pen does not move like a hand.
2. **Keep "that" and "which".** Write "the font that the agent drew", not "the font the agent drew".
3. **Use verbs, not nouns turned into verbs.** Write "fix the value in the test", not "pin it"; write "turn the outline into the source", not "bake it". A term of our own (bake, seat, pin, stamp) is allowed after one plain definition in the same document.
4. **Use common phrases.** If a phrase would not appear in an ordinary technical text, say it the ordinary way. Write "a fraction of the pen width", not "a share of the pen"; write "drawn in advance", not "drawn ahead".
5. **Put at most two nouns in a row.** Write "the number of glyphs in the template", not "the template glyph count".
6. **Write one idea per sentence.** Keep sentences under about 25 words, and keep each subject near its verb.
7. **Spread the information evenly.** Explain a mechanism in a short paragraph, and list facts one to a line. Do not pack four facts into one sentence.
8. **Define a term once, then use only that term.** Do not alternate between synonyms for the same thing.

When you change a text, rewrite the sentences you touch to follow these rules. Leave the sentences you do not touch alone.

## Workflow for agents

1. Read this file.
2. Make each change in a git worktree of its own. A change is one backlog item or one fix.
   - Create the worktree from the current `main` with `cargo xtask worktree <change>`, run in the main checkout. It adds `../loveletter-<change>` on a new branch `<change>` and gives it a build folder of its own (below). Work, build and run the tests there, without coverage (see the coverage rule in section 5).
   - Nobody edits the main checkout while changes are in flight. So changes that run side by side never touch each other's files, a half-saved file stops no one else's build, and a gate tests exactly one change.
   - The worktree's build folder is a copy of the main checkout's. On APFS the copy is instant and takes no room until it changes, so the dependencies need not build again. Each build folder is `target.noindex`, with a `target` link to it: Spotlight leaves a folder alone only when its name ends in `.noindex`, and it otherwise read every file of every copy. Cargo and every path that names `target/` follow the link. On a Mac, `cargo xtask merge` hands the merged worktree's build to the main checkout the same way, so that the copy which the next worktree starts from is of the commit that `main` stands at. Do not share one `CARGO_TARGET_DIR` between checkouts. Cargo gives a workspace crate the same name in every checkout and judges by file times whether it is up to date, so one worktree can run another's build of `loveletter-font`. Delete the folder with the worktree.
   - When the change is done, commit it on its branch without waiting to be asked. Rebase it onto `main` and run its gate again. Then merge it through `cargo xtask merge <change>` in the main checkout, never with a bare `git merge`. The command refuses a branch that is not rebased on `main` or has changes that are not committed. It runs fmt, clippy (with the Windows ARM64 and x86_64 cross-checks when llvm-mingw is found, on the PATH or in the cache that `cargo xtask windows-toolchain` fills) and the quick checks (the reason line of every test below the CLI and the UI, the pinned replies, every command in the README and running from both apps, every control that a Windows scenario names set by the Windows app, the translations of every hint, the whole CLI suite when the branch changes the code that draws outlines or a template and no run of `cargo xtask suite` passed on the same tree, `cargo deny check` when `Cargo.lock` changed) in a gate checkout beside the main one (`../loveletter-gate`, moved to the branch's tip, with a build folder that it keeps from merge to merge, so a check compiles only what the branch changed), and then fast-forwards `main`. If `main` moved meanwhile, rebase and run it again. `cargo xtask merge <change> --remove` also deletes the worktree and the branch.
3. Find the contradiction in the task before choosing a solution. If there is none, the task is straightforward. Just do it.
4. Implement in the font crate first, then the CLI, then wire the platform UIs.
5. Write the blackbox UI scenario and CLI e2e test for the change. Add lower-layer tests only where those cannot reach. Update `README.md` for anything a user can now do differently.
6. Run `cargo fmt`, `cargo clippy`, `cargo deny check`, and `cargo test` on every target you can reach. Run the whole CLI suite with `cargo xtask suite`, after the commit and the rebase, never with the plain command: it waits for its turn, so that two runs never share the cores, and the merge takes its record and runs no second one.
7. Look at the UI change through the ten heuristics and its platform's design guide, and use it with the keyboard alone and with the platform's screen reader, before calling it done.
8. Keep changes small and focused.
9. A finished change is committed and merged into `main` without asking (step 2). Commit messages carry no attribution trailer (no `Co-Authored-By`, `Generated with`, or similar).
10. Commit messages are short: one line saying what was done, and a body of a few sentences saying why, when the subject does not say. No narration of the work, no lists of every file touched, no numbers that belong in the report. The owner's own commits are the measure: `Measure aperture only for the letters that use it`, then two or three lines on the reason.

## Commands

```sh
cargo build --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
cargo xtask test                                           # on main: CLI e2e, integration, unit, instrumented; refreshes their coverage slices and the report
cargo test --workspace --exclude loveletter-ui-blackbox        # in a change's branch: the same tests, plain and without coverage
cargo xtask suite [tests…]                                 # the whole CLI suite (`cargo test -p loveletter-cli --test cli`) in its turn: one run of it at a time on this machine, and a run that waits says so every minute; a whole run that passed on a tree with every file committed is recorded, and the merge of that tree runs no second one (with test names: only those, in the same turn, and no record)
cargo xtask suite --recorded                               # run nothing: say whether a run that passed is recorded for this checkout's tree, as the merge would say it
cargo xtask windows-toolchain                                                                 # put llvm-mingw for the Windows cross-check in ~/.cache/loveletter, once per machine
cargo xtask windows-parity --done "<command>"…                                               # take commands off the Windows waiting list once their scenarios passed in the VM; lowers the ceiling too
cargo clippy --target aarch64-pc-windows-gnullvm --workspace --all-targets -- -D warnings   # Windows ARM64, cross-checked from the Mac (llvm-mingw's bin on the PATH; README, Windows)
cargo test --no-run --target x86_64-pc-windows-gnullvm --workspace --exclude loveletter-ui-blackbox   # the Windows x86_64 tests build; they run inside Windows
cargo xtask ui-macos [scenarios…]                          # blackbox UI on macOS, in a macOS VM (works while the Mac is locked or in use; the Mac lends it its text recogniser); refreshes those scenarios' coverage (in a worktree, the report goes to target/coverage/ and tests/coverage/ stays as it is); for one test alone, see `<file>::<test>` below
cargo xtask ui-macos --setup                               # create and prepare that VM once (lume, 60 GB disk, macOS 27 by default)
cargo xtask ui-macos --run "<command>"                     # start that VM, run one shell command there, stop it: a look inside (its disk, its build folder) without its address or key
cargo xtask ui-macos --host [scenarios…]                   # blackbox UI on this Mac itself (unlocked; terminal needs Accessibility permission)
cargo test -p loveletter-ui-blackbox --features ui              # the same suite straight from cargo, on this Mac (Linux: under Xvfb, see xtask linux)
cargo xtask ui-windows --setup [--iso <path>]              # create the Windows 11 ARM64 test VM in UTM once, from the ISO in ~/Downloads, with nobody at the keyboard; no window, SSH on 127.0.0.1:52722
cargo xtask ui-windows --run "<command>" [--desktop]       # start that VM, copy the tree in, run a PowerShell command there (--desktop: in the logged-on desktop session, where UI Automation sees windows), stop it
cargo xtask ui-windows --screen <png> | --keys <key>…      # save the VM's screen, or press keys in it (ret, tab, shift+tab), through QEMU's monitor, even while a run holds the VM: a look at a VM that answers nothing else
cargo xtask ui-windows [scenarios…] [--from <scenario>] [--screens <folder>]   # blackbox UI in that VM (--from: every scenario from that one on, the rest of a run that stopped; --screens: a picture of the VM's screen every 5 s, named by scenario, the repeats left out), in its desktop session through UI Automation (needs --setup once); without names, every scenario that compiles for Windows; measured on `main`, so each scenario leaves its coverage slice, and plain in a worktree, which builds the programs on the Mac with llvm-mingw, so the VM only runs them and answers sooner (--measured: the instrumented build there too, for a race that shows only in the slower build); for one test alone, see `<file>::<test>` below
cargo xtask ui-all <scenarios…>                            # the named scenarios in the macOS VM, the Linux container and the Windows VM, one after another; a failing platform does not stop the others, and the run ends with one line per platform
cargo xtask linux <file>::<test>… [--times <n>]            # one test of a scenario file alone, to look into a fault (the same form for ui-macos, ui-windows and ui-all): the plain build, the test's output as it comes with the driver's steps and the app's standard error, and nothing measured (no coverage, no report, no second run), so it proves nothing for a gate; --times runs it n times in a row and stops at the first run that fails; a failed run keeps its record in target/coverage/failed/
cargo xtask picture --out <folder> [pictures…]             # a picture of each app's main window with a font open (linux.png, macos.png, windows.png), taken by the scenario window_picture in the container and the two VMs, and one of the CLI in a terminal (cli.svg), drawn from what the commands answer
cargo xtask worktree <change>                              # in the main checkout: ../loveletter-<change> on a new branch from main, with a copy of the main checkout's build folder (target.noindex behind a target link)
cargo xtask merge <branch> [--remove]                      # in the main checkout: check the rebased branch in its worktree (fmt, clippy, the Windows ARM64 and x86_64 clippy when llvm-mingw is found, the quick CLI checks, cargo deny when Cargo.lock changed), then fast-forward main; --remove deletes the worktree and the branch
cargo xtask prune                                          # delete stale build outputs and incremental caches from target/ (every gate does this first, and refuses to start below 15 GB free; LOVELETTER_DISK_FLOOR_GB changes the floor)
cargo xtask coverage                                       # every layer on the three platforms (macOS UI in the VM, Linux in the container, Windows in its VM, last, since its layers take four hours together): the whole report in tests/coverage/ (committed)
cargo xtask coverage --this-platform                       # this machine's layers only; the other platforms' slices stay and the report says what is stale
cargo xtask coverage --platform macos --platform linux     # only the platforms named (macos, linux, windows); the others' slices stay, and the report marks the stale ones
cargo xtask coverage-merge                                 # re-assemble the report from the slices there are
cargo xtask coverage-check                                 # fail if the total dropped below main's committed tests/coverage/totals.json, or if slices are stale
cargo xtask linux                                          # the same gate on Linux, in a container (needs Docker); refreshes the Linux slices
cargo xtask windows [--layer crate|cli|ui]                 # the same layers on Windows, in the Windows VM, measured; refreshes the Windows slices (the CLI layer takes an hour and a half there, the UI layer over two hours)
cargo xtask linux [scenarios…]                             # only the named blackbox UI scenarios in that container, measured: the Linux check of one change to the GTK app; for one test alone, see `<file>::<test>` above
LOVELETTER_UI_SCENARIO_LIMIT_SECS=150 cargo xtask linux <scenario>   # the same with a limit of 150 s a scenario, not 15 minutes: a scenario that hangs is ended sooner and named with the test that it was in; the variable reaches ui-macos and ui-windows too, and every one of their runs (a single test as well) has the same limit, the line `ui: still running: …` once a minute, and keeps the record of a scenario that it ended
cargo xtask linux --run "<command>"                        # one shell command in that container (a CLI test, a crate's tests), with the tree, the build volume and the cargo cache in place
cargo xtask corpus [--accept] [--font <path>…]             # every template's fresh font (and any local font named, never written) through derive, check, release, release-check and a picture; a picture that moved stops the run until it is accepted into tests/corpus/
cargo xtask font-diff <a> <b> [--most <n>]                 # which glyphs of two loveletter fonts differ: only in one, in what they are (and which fields), or only in their records; fails when they differ in more than records
```

## Definition of done

- `README.md` describes the change, its commands still run, and every command and template is named in it (`the_readme_commands_run`, `every_command_is_in_the_readme`).
- Builds and tests pass on macOS, Linux and Windows (ARM64 in the test VM; x86_64 builds).
- Blackbox UI scenario and CLI e2e test exist for the change.
- Every command in the CLI's table runs from both apps, which show its reply (`every_command_runs_from_both_apps`).
- Every unit test module and crate integration test file says why the CLI and the UI could not own it (`every_test_below_the_cli_and_the_ui_says_why_it_is_there`).
- After the merge, the coverage run on `main` keeps the total at or above the last committed one, and above 80% of lines (`cargo xtask coverage-check`).
- No new clippy warnings. `cargo deny check` passes.
- The design resolves its contradiction rather than compromising on it.
- The UI holds up against the ten heuristics and against its platform's design guide (Apple's Human Interface Guidelines on macOS, the GNOME HIG on Linux, the Windows design guidance on Windows).
- Every text written or changed (docs, UI, CLI messages, code comments, commit messages) follows [Writing for people](#8-writing-for-people).
- Native look, keyboard access, and screen reader access verified on the target platform; a change that breaks accessibility does not land.
