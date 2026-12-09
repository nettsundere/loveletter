//! The copy of the tree that the macOS VM and the Linux container build and
//! test. Other workers edit the working tree while a run goes on, and a
//! half-done edit there stopped a VM run (`cannot find function
//! prune_target`, 2026-11-08). So a run takes its own copy at the start:
//! HEAD, and the files of the working tree that differ from it, each read
//! once. With `--files`, only the named files and folders come from the
//! working tree, and every other file is as HEAD has it, so no other edit
//! can reach the run.
//!
//! A file that changes while the copy reads it is read again, until two
//! readings agree. A file that a worker has only half edited reads the
//! same twice, so only the build can find it. When a run fails, the gate
//! names the files that changed since the copy, since one of them may have
//! been caught halfway.
//!
//! There is one copy for the VM and one for the Linux container's build
//! volume, kept between runs and shared by every checkout of the tree
//! (`place`). A run writes only the files whose contents differ from what
//! the copy holds, and each of them gets the time of the copy. Every other
//! file keeps its time, so cargo builds again only what changed. This is
//! sound because the VM and the volume build nothing but this copy: the
//! copy always holds what they built last. A copy per checkout would not
//! be. Cargo gives a crate of the workspace the same name in every
//! checkout, so a file that kept its time in one checkout's copy could look
//! older than a build of another checkout's contents, and cargo would use
//! that build. A list beside the copy (`<name>.files`) records the git
//! object of each file taken from HEAD, with its size and time in the copy.
//! So a file from HEAD is checked by its record, without being read.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// How often the copy reads a file that changes while it reads it, before
/// it takes the last reading.
const READS: usize = 5;

/// How long the copy waits before it reads a changing file again.
const BETWEEN_READS: Duration = Duration::from_millis(200);

/// The top-level folders of the copy that the copy leaves alone: Docker
/// makes the points where the container mounts its build volume and the
/// coverage folder there.
const MOUNT_POINTS: [&str; 2] = ["target", "target-linux"];

/// A copy of the tree, held for one run: a second run that wants the same
/// copy waits until this one is dropped.
#[derive(Debug)]
pub struct Snapshot {
    /// Where the copy is.
    pub dir: PathBuf,
    /// The commit that the copy starts from, abbreviated.
    pub commit: String,
    /// The paths that the copy took from the working tree, relative to the
    /// tree's root; a path that the working tree deleted is among them.
    pub from_tree: Vec<String>,
    /// The paths named with `--files`, relative to the tree's root; `None`
    /// when the copy took every change.
    pub only: Option<Vec<String>>,
    /// How many files this run wrote into the copy or deleted from it.
    pub rewritten: usize,
    /// The files that kept changing while the copy read them.
    pub moving: Vec<String>,
    /// How long taking the copy took.
    pub took: Duration,
    _lock: File,
}

impl Snapshot {
    /// Whether the copy holds changes that HEAD does not.
    pub fn dirty(&self) -> bool {
        !self.from_tree.is_empty()
    }

    /// What the copy holds, in one line for the run's output.
    pub fn summary(&self) -> String {
        let changes = match self.from_tree.len() {
            0 => "no changes from the working tree".to_owned(),
            1 => format!("1 changed file ({})", self.from_tree[0]),
            n if n <= 3 => format!("{n} changed files ({})", self.from_tree.join(", ")),
            n => format!("{n} changed files"),
        };
        let only = match &self.only {
            Some(only) => format!(
                " from {} only; every other file is as HEAD has it",
                only.join(", ")
            ),
            None => ". Edits made from now on do not reach the run; --files takes only the named files from the working tree".to_owned(),
        };
        let mut line = format!(
            "the run tests a copy of the tree in {}: HEAD ({}) and {changes}{only}. Taking the copy took {:.1} s and rewrote {} files.",
            self.dir.display(),
            self.commit,
            self.took.as_secs_f64(),
            self.rewritten,
        );
        if !self.moving.is_empty() {
            line.push_str(&format!(
                " These files were still being written while the copy read them, so the copy holds their last reading: {}.",
                self.moving.join(", ")
            ));
        }
        line
    }

    /// The files that the copy took from the working tree, or could have,
    /// that differ there now from what the copy holds. A failed run names
    /// them: a file that changed since the copy may have been caught in the
    /// middle of an edit.
    pub fn changed_since(&self, root: &Path) -> Vec<String> {
        let mut paths: BTreeSet<String> = self.from_tree.iter().cloned().collect();
        if let Ok(now) = changed_paths(root) {
            paths.extend(now);
        }
        paths
            .into_iter()
            .filter(|path| self.only.as_ref().is_none_or(|only| is_named(path, only)))
            .filter(|path| {
                let theirs = read_file(&root.join(path)).ok();
                let ours = read_file(&self.dir.join(path)).ok();
                theirs != ours
            })
            .collect()
    }

    /// The sentence that a failed run adds: which files changed since the
    /// copy, and what to do; empty when none did.
    pub fn failure_hint(&self, root: &Path) -> String {
        let changed = self.changed_since(root);
        if changed.is_empty() {
            return String::new();
        }
        let shown: Vec<&str> = changed.iter().take(8).map(String::as_str).collect();
        let more = if changed.len() > shown.len() {
            format!(" and {} more", changed.len() - shown.len())
        } else {
            String::new()
        };
        let next = if self.only.is_some() {
            "run again once they are saved"
        } else {
            "run again, or name your own files with --files so that other edits stay out"
        };
        // The note opens by saying that it is not the cause. As " These
        // files changed …" straight after the error, two readers took it
        // for the reason why a test failed (2026-11-13).
        format!(
            " A note, not the cause of a failed test: the run tested a copy of the tree, and {} changed in the working tree after the copy was taken: {}{more}. Only if the build failed in one of them may the copy have caught an edit halfway; then {next}.",
            if changed.len() == 1 {
                "1 file".to_owned()
            } else {
                format!("{} files", changed.len())
            },
            shown.join(", ")
        )
    }
}

/// Where the copies are kept, one place for every checkout:
/// `~/Library/Caches/Loveletter/gate-copies` on a Mac, as the readings are,
/// and `~/.cache/loveletter/gate-copies` on Linux. Docker shares the home
/// folder with its containers.
pub fn place() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    Ok(if cfg!(target_os = "macos") {
        home.join("Library/Caches/Loveletter/gate-copies")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map_or_else(|| home.join(".cache"), PathBuf::from)
            .join("loveletter/gate-copies")
    })
}

/// Refuse paths named with `--files` that the tree does not hold, before a
/// gate starts its VM or its container.
pub fn check_files(root: &Path, files: &[PathBuf]) -> Result<()> {
    named_paths(root, files, &head_files(root)?).map(|_| ())
}

/// Take the copy called `name` in `place` of the tree at `root`: HEAD, and
/// the files of the working tree that differ from it. With `only`, the
/// working tree gives only the files under those paths. Waits while
/// another run holds the same copy, and says so.
pub fn take(root: &Path, place: &Path, name: &str, only: &[PathBuf]) -> Result<Snapshot> {
    fs::create_dir_all(place).with_context(|| format!("create {}", place.display()))?;
    let lock_path = place.join(format!("{name}.lock"));
    let lock = crate::run_lock::take(
        &lock_path,
        &format!(
            "{name}: another run is using the copy of the tree in {}; waiting for it to finish",
            place.join(name).display()
        ),
    )?;
    let started = Instant::now();
    let head = head_files(root)?;
    let only = named_paths(root, only, &head)?;
    let commit = git(root, &["rev-parse", "--short=12", "HEAD"])?
        .trim()
        .to_owned();
    let mut wanted: BTreeMap<String, Source> = head
        .into_iter()
        .map(|(path, file)| (path, Source::Head(file)))
        .collect();
    let mut from_tree = Vec::new();
    for path in changed_paths(root)? {
        if only.as_ref().is_some_and(|only| !is_named(&path, only)) {
            continue;
        }
        match fs::symlink_metadata(root.join(&path)) {
            Ok(meta) if meta.is_file() || meta.is_symlink() => {
                wanted.insert(path.clone(), Source::Tree);
            }
            // A folder that git lists as one path holds a repository of
            // its own; the copy leaves it out.
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                wanted.remove(&path);
            }
            Err(e) => {
                return Err(e).with_context(|| format!("read {}", root.join(&path).display()));
            }
        }
        from_tree.push(path);
    }
    from_tree.sort();
    from_tree.dedup();
    let dir = place.join(name);
    fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let list_path = place.join(format!("{name}.files"));
    let old = read_list(&list_path);
    let mut list: BTreeMap<String, Record> = BTreeMap::new();
    let mut rewritten = 0;
    let mut moving = Vec::new();
    let mut from_head: HashMap<String, Vec<(String, Kind)>> = HashMap::new();
    for (path, source) in &wanted {
        let dest = dir.join(path);
        match source {
            Source::Head(file) => {
                let kept = old.get(path).is_some_and(|record| {
                    record.object == file.object
                        && record.kind == file.kind
                        && stamp(&dest) == Some(record.stamp)
                });
                if kept {
                    list.insert(path.clone(), old[path].clone());
                } else {
                    from_head
                        .entry(file.object.clone())
                        .or_default()
                        .push((path.clone(), file.kind));
                }
            }
            Source::Tree => {
                let Some(read) = read_settled(&root.join(path))? else {
                    // Deleted since git listed it.
                    continue;
                };
                if read.moving {
                    moving.push(path.clone());
                }
                let same = read_file(&dest).is_ok_and(|ours| ours == read.file);
                if !same {
                    write_file(&dir, path, &read.file)?;
                    rewritten += 1;
                }
                if let Some(stamp) = stamp(&dest) {
                    list.insert(
                        path.clone(),
                        Record {
                            object: String::new(),
                            kind: read.file.kind,
                            stamp,
                        },
                    );
                }
            }
        }
    }
    let objects: Vec<String> = from_head.keys().cloned().collect();
    read_objects(root, &objects, |object, bytes| {
        for (path, kind) in from_head.get(object).into_iter().flatten() {
            write_file(
                &dir,
                path,
                &FileBytes {
                    kind: *kind,
                    bytes: bytes.to_vec(),
                },
            )?;
            rewritten += 1;
            if let Some(stamp) = stamp(&dir.join(path)) {
                list.insert(
                    path.clone(),
                    Record {
                        object: object.to_owned(),
                        kind: *kind,
                        stamp,
                    },
                );
            }
        }
        Ok(())
    })?;
    rewritten += delete_others(&dir, &wanted)?;
    write_list(&list_path, &list)?;
    Ok(Snapshot {
        dir,
        commit,
        from_tree,
        only,
        rewritten,
        moving,
        took: started.elapsed(),
        _lock: lock,
    })
}

/// Where a file of the copy comes from.
#[derive(Debug)]
enum Source {
    Head(HeadFile),
    Tree,
}

/// What kind of file a path holds, as git records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Program,
    Link,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Program => "program",
            Kind::Link => "link",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "file" => Some(Kind::File),
            "program" => Some(Kind::Program),
            "link" => Some(Kind::Link),
            _ => None,
        }
    }
}

/// A file of HEAD: its git object and its kind.
#[derive(Debug, Clone)]
struct HeadFile {
    object: String,
    kind: Kind,
}

/// A file's size and modification time in nanoseconds: equal stamps show
/// that the copy's file is still the one that the list records.
type Stamp = (u64, i128);

/// One line of the list beside the copy: the git object that a file from
/// HEAD holds (empty for a file from the working tree), its kind, and its
/// stamp in the copy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    object: String,
    kind: Kind,
    stamp: Stamp,
}

/// A file's contents and kind; a link's contents are where it points.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileBytes {
    kind: Kind,
    bytes: Vec<u8>,
}

/// A file read from the working tree, and whether it kept changing.
struct Settled {
    file: FileBytes,
    moving: bool,
}

/// Run git in `root` and return what it printed.
fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .context("run git; the copy of the tree needs it")?;
    if !out.status.success() {
        bail!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every file of HEAD, by path.
fn head_files(root: &Path) -> Result<BTreeMap<String, HeadFile>> {
    let listing = git(root, &["ls-tree", "-r", "-z", "--full-tree", "HEAD"])?;
    let mut files = BTreeMap::new();
    for entry in listing.split('\0').filter(|e| !e.is_empty()) {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut meta = meta.split(' ');
        let (Some(mode), Some(kind), Some(object)) = (meta.next(), meta.next(), meta.next()) else {
            continue;
        };
        // A submodule is a commit, not a file; the tree has none.
        if kind != "blob" {
            continue;
        }
        let kind = match mode {
            "100755" => Kind::Program,
            "120000" => Kind::Link,
            _ => Kind::File,
        };
        files.insert(
            path.to_owned(),
            HeadFile {
                object: object.to_owned(),
                kind,
            },
        );
    }
    Ok(files)
}

/// The paths where the working tree differs from HEAD: changed, added,
/// deleted and untracked files that git does not ignore.
fn changed_paths(root: &Path) -> Result<Vec<String>> {
    let status = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules",
        ],
    )?;
    Ok(status
        .split('\0')
        .filter(|e| e.len() > 3)
        .map(|e| e[3..].to_owned())
        .collect())
}

/// The paths named with `--files`, relative to `root` with `/` between
/// their parts; `None` when none are named or one names the whole tree.
/// A path that neither the working tree nor HEAD holds is refused, since it
/// is most likely mistyped.
fn named_paths(
    root: &Path,
    named: &[PathBuf],
    head: &BTreeMap<String, HeadFile>,
) -> Result<Option<Vec<String>>> {
    if named.is_empty() {
        return Ok(None);
    }
    let here = std::env::current_dir().context("the current folder is gone")?;
    let mut paths = Vec::new();
    for name in named {
        let relative = relative_to(root, &here.join(name)).with_context(|| {
            format!(
                "`{}` lies outside the tree at {}; --files takes files and folders of this tree",
                name.display(),
                root.display()
            )
        })?;
        if relative.is_empty() {
            return Ok(None);
        }
        let in_head = head.contains_key(&relative)
            || head
                .range(format!("{relative}/")..)
                .next()
                .is_some_and(|(path, _)| is_named(path, std::slice::from_ref(&relative)));
        if !in_head && fs::symlink_metadata(root.join(&relative)).is_err() {
            bail!(
                "`{}` is neither in the working tree nor in HEAD; --files takes files and folders of this tree, such as `xtask` or `tools/macos-vm/run-ui.sh`",
                name.display()
            );
        }
        paths.push(relative);
    }
    Ok(Some(paths))
}

/// `path` relative to `root`, with `/` between its parts. `.` and `..` are
/// read off the words, and links in the folders that exist are followed:
/// `/tmp` and `/private/tmp` are one folder on a Mac.
fn relative_to(root: &Path, path: &Path) -> Option<String> {
    let root = parts(&resolved(&joined(&parts(root))));
    let path = parts(&resolved(&joined(&parts(path))));
    Some(path.strip_prefix(root.as_slice())?.join("/"))
}

/// The names in an absolute path, with `.` and `..` taken into account.
fn parts(path: &Path) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            _ => {}
        }
    }
    parts
}

/// The absolute path of these names.
fn joined(parts: &[String]) -> PathBuf {
    PathBuf::from(format!("/{}", parts.join("/")))
}

/// `path` with the links of its longest existing part followed.
fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(found) = fs::canonicalize(existing) {
            return rest.iter().rev().fold(found, |path, name| path.join(name));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Whether `path` is one of the named paths or lies in one of them.
fn is_named(path: &str, named: &[String]) -> bool {
    named.iter().any(|name| {
        path == name
            || path
                .strip_prefix(name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// The size and modification time of the file at `path`, without
/// following a link.
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let nanoseconds = match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i128::try_from(after.as_nanos()).ok()?,
        Err(before) => -i128::try_from(before.duration().as_nanos()).ok()?,
    };
    Some((meta.len(), nanoseconds))
}

/// A file's contents and kind; a link is read as where it points.
fn read_file(path: &Path) -> std::io::Result<FileBytes> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_symlink() {
        let target = fs::read_link(path)?;
        return Ok(FileBytes {
            kind: Kind::Link,
            bytes: target.as_os_str().as_encoded_bytes().to_vec(),
        });
    }
    let kind = if crate::file_metadata::runnable(path, &meta) {
        Kind::Program
    } else {
        Kind::File
    };
    Ok(FileBytes {
        kind,
        bytes: fs::read(path)?,
    })
}

/// Read a file of the working tree until two stamps around one reading
/// agree, at most `READS` times; `None` when the file is gone.
fn read_settled(path: &Path) -> Result<Option<Settled>> {
    let mut last = None;
    for _ in 0..READS {
        let before = stamp(path);
        let file = match read_file(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        let after = stamp(path);
        let whole =
            file.kind == Kind::Link || after.is_some_and(|(len, _)| len == file.bytes.len() as u64);
        if before.is_some() && before == after && whole {
            return Ok(Some(Settled {
                file,
                moving: false,
            }));
        }
        last = Some(file);
        std::thread::sleep(BETWEEN_READS);
    }
    Ok(last.map(|file| Settled { file, moving: true }))
}

/// Write `file` at `path` in the copy `dir`, in place of whatever is there:
/// a folder of that name, or a file where a folder of the path should be.
fn write_file(dir: &Path, path: &str, file: &FileBytes) -> Result<()> {
    let dest = dir.join(path);
    let mut folder = dir.to_path_buf();
    let parts: Vec<&str> = path.split('/').collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        folder.push(part);
        match fs::symlink_metadata(&folder) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                fs::remove_file(&folder).with_context(|| format!("remove {}", folder.display()))?
            }
            Err(_) => {}
        }
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    match fs::symlink_metadata(&dest) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(&dest),
        Ok(_) => fs::remove_file(&dest),
        Err(_) => Ok(()),
    }
    .with_context(|| format!("remove {}", dest.display()))?;
    match file.kind {
        Kind::Link => {
            let target = PathBuf::from(String::from_utf8_lossy(&file.bytes).into_owned());
            crate::file_metadata::symlink(&target, &dest)
        }
        Kind::File | Kind::Program => fs::write(&dest, &file.bytes)
            .and_then(|()| crate::file_metadata::set_runnable(&dest, file.kind == Kind::Program)),
    }
    .with_context(|| format!("write {}", dest.display()))
}

/// Read git objects with one `git cat-file --batch`, and hand each one's
/// contents to `each` as it comes.
fn read_objects(
    root: &Path,
    objects: &[String],
    mut each: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    if objects.is_empty() {
        return Ok(());
    }
    let mut child = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("run git cat-file")?;
    let mut input = child.stdin.take().context("git cat-file takes its input")?;
    let asked: String = objects.iter().map(|o| format!("{o}\n")).collect();
    // git answers while it reads, so the questions go in from a thread of
    // their own: a full pipe either way would stop both.
    let writer = std::thread::spawn(move || input.write_all(asked.as_bytes()));
    let mut output = BufReader::new(child.stdout.take().context("git cat-file answers")?);
    for _ in objects {
        let mut header = String::new();
        output.read_line(&mut header)?;
        let mut words = header.split_whitespace();
        let (Some(object), Some("blob"), Some(size)) = (words.next(), words.next(), words.next())
        else {
            bail!(
                "git cat-file could not read an object of HEAD: {}",
                header.trim()
            );
        };
        let size: usize = size.parse().context("git cat-file gives each size")?;
        let mut bytes = vec![0; size + 1];
        output.read_exact(&mut bytes)?;
        bytes.pop();
        each(object, &bytes)?;
    }
    writer
        .join()
        .map_err(|_| anyhow::anyhow!("the thread that writes to git cat-file stopped"))??;
    child.wait()?;
    Ok(())
}

/// Delete every file and folder of the copy that the tree does not hold,
/// but for the mount points at its top; returns how many files went.
fn delete_others(dir: &Path, wanted: &BTreeMap<String, Source>) -> Result<usize> {
    let mut deleted = 0;
    let mut folders = vec![(dir.to_path_buf(), String::new())];
    let mut seen_folders = Vec::new();
    while let Some((folder, prefix)) = folders.pop() {
        for entry in fs::read_dir(&folder)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if prefix.is_empty() && MOUNT_POINTS.contains(&name.as_str()) {
                continue;
            }
            let path = format!("{prefix}{name}");
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push((entry.path(), format!("{path}/")));
                seen_folders.push(entry.path());
            } else if !wanted.contains_key(&path) {
                fs::remove_file(entry.path())
                    .with_context(|| format!("remove {}", entry.path().display()))?;
                deleted += 1;
            }
        }
    }
    // The deepest folders first, so that a folder that held only empty
    // folders goes too. A folder that is not empty stays.
    seen_folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    for folder in seen_folders {
        fs::remove_dir(&folder).ok();
    }
    Ok(deleted)
}

/// The list beside the copy, by path; empty when there is none or it
/// cannot be read, which makes the copy write every file of HEAD again.
fn read_list(path: &Path) -> BTreeMap<String, Record> {
    let mut list = BTreeMap::new();
    let Ok(mut file) = File::open(path) else {
        return list;
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return list;
    }
    for line in text.split('\0') {
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let words: Vec<&str> = meta.split(' ').collect();
        let [object, kind, len, time] = words[..] else {
            continue;
        };
        let (Some(kind), Ok(len), Ok(time)) = (Kind::from_word(kind), len.parse(), time.parse())
        else {
            continue;
        };
        let object = if object == "-" { "" } else { object };
        list.insert(
            path.to_owned(),
            Record {
                object: object.to_owned(),
                kind,
                stamp: (len, time),
            },
        );
    }
    list
}

/// Write the list beside the copy: `<object> <kind> <size> <time>\t<path>`,
/// each line ended by a zero byte, since a path may hold any other.
fn write_list(path: &Path, list: &BTreeMap<String, Record>) -> Result<()> {
    let mut text = String::new();
    for (file, record) in list {
        let object = if record.object.is_empty() {
            "-"
        } else {
            &record.object
        };
        text.push_str(&format!(
            "{object} {} {} {}\t{file}\0",
            record.kind.word(),
            record.stamp.0,
            record.stamp.1
        ));
    }
    let partial = path.with_extension("files-partial");
    fs::write(&partial, text).with_context(|| format!("write {}", partial.display()))?;
    fs::rename(&partial, path).with_context(|| format!("write {}", path.display()))
}

// Why not the CLI or the UI: no command or window runs xtask. These tests
// check the copy against a git repository that they make, which a gate's own
// run would never change on cue.
#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let status = Command::new(args[0])
            .args(&args[1..])
            .current_dir(dir)
            .stdout(Stdio::null())
            .status()
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(status.success(), "{args:?}");
    }

    fn write(dir: &Path, path: &str, text: &str) {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap_or(dir)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
    }

    fn text(dir: &Path, path: &str) -> Option<String> {
        fs::read_to_string(dir.join(path)).ok()
    }

    /// A repository with one commit of three files, one of them a program.
    fn repository() -> tempfile::TempDir {
        let repo = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = repo.path();
        run(dir, &["git", "init", "-q"]);
        write(dir, "src/lib.rs", "pub fn prune_target() {}\n");
        write(dir, "src/main.rs", "fn main() { lib::prune_target() }\n");
        write(dir, "tools/run.sh", "#!/bin/sh\n");
        crate::file_metadata::set_runnable(&dir.join("tools/run.sh"), true)
            .unwrap_or_else(|e| panic!("{e}"));
        write(dir, ".gitignore", "/target\n");
        run(dir, &["git", "add", "."]);
        run(
            dir,
            &[
                "git",
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "one",
            ],
        );
        repo
    }

    #[test]
    fn the_copy_holds_head_and_every_change_of_the_working_tree() {
        let repo = repository();
        let root = repo.path();
        write(root, "src/lib.rs", "pub fn prune_free() {}\n");
        write(root, "src/new.rs", "// new\n");
        fs::remove_file(root.join("src/main.rs")).unwrap_or_else(|e| panic!("{e}"));
        write(root, "target/debug/x", "built");
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let copy = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        let dir = &copy.dir;
        assert_eq!(
            text(dir, "src/lib.rs").as_deref(),
            Some("pub fn prune_free() {}\n")
        );
        assert_eq!(text(dir, "src/new.rs").as_deref(), Some("// new\n"));
        assert_eq!(
            text(dir, "src/main.rs"),
            None,
            "deleted in the working tree"
        );
        assert_eq!(text(dir, "target/debug/x"), None, "git ignores it");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("tools/run.sh"))
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0);
            assert_eq!(mode, 0o755);
        }
        assert_eq!(copy.from_tree, ["src/lib.rs", "src/main.rs", "src/new.rs"]);
        assert!(copy.dirty());
        assert!(
            copy.summary().contains("3 changed files"),
            "{}",
            copy.summary()
        );
    }

    #[test]
    fn with_files_named_every_other_file_is_as_head_has_it() {
        // 2026-11-08: a VM run stopped at `cannot find function
        // prune_target`, another worker's edit caught halfway.
        let repo = repository();
        let root = repo.path();
        write(root, "src/lib.rs", "pub fn prune_free() {}\n");
        write(root, "tools/run.sh", "#!/bin/sh\necho mine\n");
        write(root, "tools/new.sh", "echo new\n");
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let tools = [root.join("tools")];
        let copy = take(root, place.path(), "test", &tools).unwrap_or_else(|e| panic!("{e:#}"));
        let dir = &copy.dir;
        assert_eq!(
            text(dir, "src/lib.rs").as_deref(),
            Some("pub fn prune_target() {}\n"),
            "another worker's edit stays out"
        );
        assert_eq!(
            text(dir, "tools/run.sh").as_deref(),
            Some("#!/bin/sh\necho mine\n")
        );
        assert_eq!(text(dir, "tools/new.sh").as_deref(), Some("echo new\n"));
        assert_eq!(copy.from_tree, ["tools/new.sh", "tools/run.sh"]);
        assert_eq!(copy.only.as_deref(), Some(&["tools".to_owned()][..]));
        // The other worker's file differs from the copy, but the run left
        // it out by choice, so a failure does not name it.
        assert!(copy.changed_since(root).is_empty());
    }

    #[test]
    fn a_path_that_the_tree_does_not_hold_is_refused() {
        let repo = repository();
        let root = repo.path();
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let missing = [root.join("srcc")];
        let error = take(root, place.path(), "test", &missing)
            .map(|_| ())
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        assert!(
            error.contains("is neither in the working tree nor in HEAD"),
            "{error}"
        );
        let outside = [PathBuf::from("/")];
        let error = take(root, place.path(), "test", &outside)
            .map(|_| ())
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        assert!(error.contains("lies outside the tree"), "{error}");
    }

    #[test]
    fn a_second_copy_rewrites_only_what_changed_and_keeps_the_other_times() {
        // Cargo builds again what is newer than its last build: a file
        // written afresh in every copy would rebuild the whole workspace.
        let repo = repository();
        let root = repo.path();
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let first = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(first.rewritten, 4);
        let dir = first.dir.clone();
        let main_before = stamp(&dir.join("src/main.rs"));
        drop(first);
        write(root, "src/lib.rs", "pub fn prune_free() {}\n");
        // A stray file that a test wrote into the copy goes.
        write(&dir, "src/stray.rs", "");
        let second = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(second.rewritten, 2, "lib.rs written, stray.rs deleted");
        assert_eq!(stamp(&dir.join("src/main.rs")), main_before);
        assert_eq!(text(&dir, "src/stray.rs"), None);
        drop(second);
        // Back to HEAD: lib.rs comes from git again.
        write(root, "src/lib.rs", "pub fn prune_target() {}\n");
        let third = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(third.rewritten, 1);
        assert!(!third.dirty());
        drop(third);
        let fourth = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(fourth.rewritten, 0, "the copy already holds every file");
    }

    #[test]
    fn a_failed_run_names_the_files_that_changed_after_the_copy() {
        let repo = repository();
        let root = repo.path();
        write(root, "src/main.rs", "fn main() { lib::prune_target(); }\n");
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let copy = take(root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(copy.failure_hint(root), "");
        // The other worker finishes the edit after the copy.
        write(root, "src/lib.rs", "pub fn prune_free() {}\n");
        assert_eq!(copy.changed_since(root), ["src/lib.rs"]);
        let hint = copy.failure_hint(root);
        assert!(hint.contains("src/lib.rs"), "{hint}");
        assert!(hint.contains("--files"), "{hint}");
    }

    #[test]
    fn a_second_run_waits_for_the_copy_that_a_first_run_holds() {
        let repo = repository();
        let root = repo.path().to_path_buf();
        let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let first = take(&root, place.path(), "test", &[]).unwrap_or_else(|e| panic!("{e:#}"));
        let (place_path, root_path) = (place.path().to_path_buf(), root.clone());
        let second = std::thread::spawn(move || {
            let started = Instant::now();
            take(&root_path, &place_path, "test", &[]).map(|_| started.elapsed())
        });
        std::thread::sleep(Duration::from_millis(300));
        drop(first);
        let waited = second
            .join()
            .unwrap_or_else(|_| panic!("the second run panicked"))
            .unwrap_or_else(|e| panic!("{e:#}"));
        assert!(waited >= Duration::from_millis(250), "{waited:?}");
    }

    #[test]
    fn paths_are_read_relative_to_the_tree() {
        let root = Path::new("/work/tree");
        assert_eq!(
            relative_to(root, Path::new("/work/tree/xtask/src")).as_deref(),
            Some("xtask/src")
        );
        assert_eq!(
            relative_to(root, Path::new("/work/tree/./tools/../xtask")).as_deref(),
            Some("xtask")
        );
        assert_eq!(
            relative_to(root, Path::new("/work/tree")).as_deref(),
            Some("")
        );
        assert_eq!(relative_to(root, Path::new("/work/other")), None);
        assert!(is_named("xtask/src/main.rs", &["xtask".to_owned()]));
        assert!(!is_named("xtask2/main.rs", &["xtask".to_owned()]));
    }
}
