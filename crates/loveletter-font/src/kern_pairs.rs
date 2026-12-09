//! The kerning numbers of each pair of glyph readings, kept for reuse. To
//! measure them, loveletter reads every row of both sides, so they are
//! expensive. They are the pull, and how near the ink of the two sides may
//! come. They depend on the two sides, on the font's stems and lines, and on
//! the measure's depths. They do not depend on the voice: the voice only sets
//! what fraction of the pull a kind of pair is kerned by. So when the voice
//! changes (a pair set by hand in the Kerning Check, or `kern voice set`),
//! loveletter kerns the whole font again by arithmetic on the numbers kept
//! here. The same holds for a second `kern auto`, for the queue of the
//! Kerning Check, and for the voice fit.
//!
//! The numbers are kept the way the glyph readings are (see `kern_profiles`):
//! in memory for the life of the process, and in the font's `.loveletter`
//! folder between processes. A pair is found by what it was measured from:
//! the content of its two sides and of the font's context (see `spacing`'s
//! `Stems`). So one pair is never mistaken for another. A glyph whose
//! outline, advance or pen changed has different sides. A font whose stems,
//! lines, measure depths or measure version changed has a different context.
//! The file holds the pairs that the font needs at the time it is written.
//!
//! In most pairs of a font, nothing pulls the two sides together and their
//! ink touches nowhere. Whatever the voice, such a pair gets no kern. This
//! module calls it an empty pair and keeps it as one bit. So a table is a
//! grid:
//!
//! - a row for each left side;
//! - a column for each right side;
//! - a bit for each pair measured;
//! - numbers for the few pairs that are not empty.
//!
//! A whole-font run asks one row at a time which of its pairs have numbers,
//! and computes kerns only for those.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The numbers of one pair, in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PairNumbers {
    /// What draws the pair together before any voice.
    pub pull: f64,
    /// The tightest kern that keeps the clearance; `-inf` when no ink of
    /// the two comes within its reach.
    pub nearest: f64,
    /// The tightest kern that keeps touching ink apart.
    pub touching: f64,
}

impl PairNumbers {
    /// An empty pair: nothing pulls it together and none of its ink
    /// touches. Whatever the voice, it gets no kern, so only that fact is
    /// kept.
    fn nothing(&self) -> bool {
        self.pull == 0.0 && self.touching <= 0.0
    }

    /// The numbers that a lookup returns for an empty pair.
    const NOTHING: PairNumbers = PairNumbers {
        pull: 0.0,
        nearest: f64::NEG_INFINITY,
        touching: f64::NEG_INFINITY,
    };
}

/// A side's key is already a hash of everything in the side, so the hasher
/// uses the key as it is.
#[derive(Default)]
struct OwnHash(u64);

impl std::hash::Hasher for OwnHash {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 << 8) | u64::from(*b);
        }
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }

    fn write_u32(&mut self, key: u32) {
        self.0 = u64::from(key).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

type ByKey<T> = HashMap<u64, T, std::hash::BuildHasherDefault<OwnHash>>;
type ByColumn<T> = HashMap<u32, T, std::hash::BuildHasherDefault<OwnHash>>;

/// One bit for each column of a row.
#[derive(Default, Clone)]
struct Bits(Vec<u64>);

impl Bits {
    fn get(&self, at: u32) -> bool {
        self.0
            .get(at as usize / 64)
            .is_some_and(|word| word & (1 << (at % 64)) != 0)
    }

    fn set(&mut self, at: u32) {
        let word = at as usize / 64;
        if self.0.len() <= word {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1 << (at % 64);
    }
}

/// The pairs of one left side: one for each right side that it was measured
/// beside.
#[derive(Default)]
struct Row {
    /// The whole-font run in which the side was last looked up (see
    /// [`Table::run`]).
    run: u32,
    /// By column: whether the pair was measured.
    known: Bits,
    /// By column: whether the pair has numbers. A measured pair without
    /// numbers is an empty pair.
    pulled: Bits,
    numbers: ByColumn<PairNumbers>,
}

/// The pairs of one context.
struct Table {
    /// Each right side's column.
    columns: ByKey<u32>,
    /// By column: its side, and the whole-font run in which it was last
    /// looked up.
    sides: Vec<(u64, u32)>,
    rows: ByKey<Row>,
    /// The current whole-font run of the table. It is 1 until the first run
    /// begins, and grows by one with each run. Each side records the run in
    /// which it was last looked up (0: loaded from the file and not looked up
    /// yet). Once a run has begun, every side that the font needs was looked
    /// up in that run or just before it (by the voice fit that led to the
    /// run). The other sides belong to shapes that the font no longer has.
    run: u32,
    /// When the table was last looked up, so that the store knows which
    /// table to drop first.
    asked: u64,
}

impl Default for Table {
    fn default() -> Self {
        Table {
            columns: ByKey::default(),
            sides: Vec::new(),
            rows: ByKey::default(),
            run: 1,
            asked: 0,
        }
    }
}

impl Table {
    /// The column of a right side, made if it has none.
    fn column(&mut self, right: u64) -> u32 {
        if let Some(column) = self.columns.get(&right) {
            return *column;
        }
        let column = u32::try_from(self.sides.len()).unwrap_or(u32::MAX);
        self.sides.push((right, self.run));
        self.columns.insert(right, column);
        column
    }

    /// Keep a measured pair: with its numbers, or as an empty pair.
    fn keep(&mut self, left: u64, right: u64, numbers: Option<PairNumbers>, run: u32) {
        let column = self.column(right);
        self.sides[column as usize].1 = run;
        let row = self.rows.entry(left).or_default();
        row.run = run;
        row.known.set(column);
        if let Some(numbers) = numbers {
            row.pulled.set(column);
            row.numbers.insert(column, numbers);
        }
    }

    /// Whether the font, as it is now, needs a side that was last looked up
    /// in `run`: the current run of the table or the one just before.
    fn needs(&self, run: u32) -> bool {
        run != 0 && run + 1 >= self.run
    }

    /// The table without the sides the font no longer needs.
    fn current(&self) -> Table {
        let mut current = Table {
            run: self.run,
            asked: self.asked,
            ..Table::default()
        };
        // Old column to new, for the columns that stay.
        let mut moved: Vec<Option<u32>> = Vec::with_capacity(self.sides.len());
        for (side, run) in &self.sides {
            moved.push(self.needs(*run).then(|| {
                let column = u32::try_from(current.sides.len()).unwrap_or(u32::MAX);
                current.sides.push((*side, *run));
                current.columns.insert(*side, column);
                column
            }));
        }
        for (left, row) in &self.rows {
            if !self.needs(row.run) {
                continue;
            }
            let mut kept = Row {
                run: row.run,
                ..Row::default()
            };
            for (old, new) in moved.iter().enumerate() {
                let (Some(new), Ok(old)) = (new, u32::try_from(old)) else {
                    continue;
                };
                if row.known.get(old) {
                    kept.known.set(*new);
                }
                if let Some(numbers) = row.numbers.get(&old) {
                    kept.pulled.set(*new);
                    kept.numbers.insert(*new, *numbers);
                }
            }
            current.rows.insert(*left, kept);
        }
        current
    }
}

/// The most sides that one context keeps on either hand. Past that, the
/// table starts over.
const SIDES_MOST: usize = 60_000;
/// The most contexts that the store keeps. A font has one or two (its own
/// stems, and flat ones when `kern auto` was given a tightness), and one
/// sitting works on a few fonts.
const TABLES_MOST: usize = 8;

/// Every pair kept, by context.
#[derive(Default)]
struct Store {
    tables: HashMap<u64, Table>,
    /// Counts the lookups, so that the store knows which table was looked up
    /// longest ago.
    clock: u64,
}

impl Store {
    /// The table of `context`, made if there is none. To make room for a new
    /// table, the store drops the one looked up longest ago.
    fn table_of(&mut self, context: u64) -> &mut Table {
        if !self.tables.contains_key(&context)
            && self.tables.len() >= TABLES_MOST
            && let Some(oldest) = self
                .tables
                .iter()
                .min_by_key(|(_, t)| t.asked)
                .map(|(c, _)| *c)
        {
            self.tables.remove(&oldest);
        }
        self.clock += 1;
        let table = self.tables.entry(context).or_default();
        table.asked = self.clock;
        table
    }

    /// The kept numbers of a pair, with its sides marked as looked up in the
    /// current run. An empty pair serves only a `compact` reader. Any other
    /// reader needs the real numbers, so it measures them.
    fn kept(&mut self, context: u64, left: u64, right: u64, compact: bool) -> Option<PairNumbers> {
        let table = self.tables.get_mut(&context)?;
        let run = table.run;
        let column = *table.columns.get(&right)?;
        let row = table.rows.get_mut(&left)?;
        if !row.known.get(column) {
            return None;
        }
        let numbers = match row.numbers.get(&column) {
            Some(numbers) => *numbers,
            None if compact => PairNumbers::NOTHING,
            None => return None,
        };
        row.run = run;
        table.sides[column as usize].1 = run;
        Some(numbers)
    }

    /// Keep the numbers just measured for a pair. With `compact`, an empty
    /// pair is kept as a single bit.
    fn keep(&mut self, context: u64, left: u64, right: u64, compact: bool, numbers: PairNumbers) {
        let table = self.table_of(context);
        if table.rows.len() >= SIDES_MOST || table.sides.len() >= SIDES_MOST {
            *table = Table {
                run: table.run,
                asked: table.asked,
                ..Table::default()
            };
        }
        let run = table.run;
        let numbers = (!(compact && numbers.nothing())).then_some(numbers);
        table.keep(left, right, numbers, run);
    }

    /// Which pairs of `left` beside each of `rights` have numbers, given as
    /// their places in `rights`. `None` unless every one of the pairs was
    /// measured. The sides are marked as looked up in the current run.
    fn pulled(&mut self, context: u64, left: u64, rights: &[u64]) -> Option<Vec<usize>> {
        let table = self.tables.get_mut(&context)?;
        let run = table.run;
        let row = table.rows.get_mut(&left)?;
        let mut pulled = Vec::new();
        let mut columns = Vec::with_capacity(rights.len());
        for (at, right) in rights.iter().enumerate() {
            let column = *table.columns.get(right)?;
            if !row.known.get(column) {
                return None;
            }
            if row.pulled.get(column) {
                pulled.push(at);
            }
            columns.push(column);
        }
        row.run = run;
        for column in columns {
            table.sides[column as usize].1 = run;
        }
        Some(pulled)
    }

    fn whole_run_begins(&mut self, context: u64) {
        let table = self.table_of(context);
        table.run = table.run.saturating_add(1);
    }

    /// The pairs kept for `contexts`, in the file's format. After a
    /// whole-font run, these are the pairs that the font needs as it is now,
    /// and the store drops the rest from memory too. Before any run, every
    /// kept pair is written.
    fn written(&mut self, contexts: &[u64]) -> Vec<u8> {
        let mut out = Vec::from(MAGIC.as_slice());
        let mut seen = Vec::new();
        for context in contexts {
            if seen.contains(context) {
                continue;
            }
            seen.push(*context);
            let Some(table) = self.tables.get_mut(context) else {
                continue;
            };
            let all_needed = table.sides.iter().all(|(_, run)| table.needs(*run))
                && table.rows.values().all(|row| table.needs(row.run));
            if table.run > 1 && !all_needed {
                *table = table.current();
            }
            let words = table.sides.len().div_ceil(64);
            out.extend_from_slice(&context.to_le_bytes());
            out.extend_from_slice(&(table.sides.len() as u64).to_le_bytes());
            for (side, _) in &table.sides {
                out.extend_from_slice(&side.to_le_bytes());
            }
            out.extend_from_slice(&(table.rows.len() as u64).to_le_bytes());
            for (left, row) in &table.rows {
                out.extend_from_slice(&left.to_le_bytes());
                for word in 0..words {
                    let known = row.known.0.get(word).copied().unwrap_or(0);
                    out.extend_from_slice(&known.to_le_bytes());
                }
                out.extend_from_slice(&(row.numbers.len() as u64).to_le_bytes());
                for (column, n) in &row.numbers {
                    out.extend_from_slice(&column.to_le_bytes());
                    for v in [n.pull, n.nearest, n.touching] {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
        }
        out
    }

    /// Load the pairs from a file beside what this process has already
    /// measured. Those stay, because they are just as good. Bytes that are
    /// short or foreign give no pairs.
    fn take(&mut self, bytes: &[u8]) {
        let Some(mut rest) = bytes.strip_prefix(MAGIC) else {
            return;
        };
        let mut take = |n: usize| -> Option<&[u8]> {
            if rest.len() < n {
                return None;
            }
            let (head, tail) = rest.split_at(n);
            rest = tail;
            Some(head)
        };
        let u64_of = |b: &[u8]| b.try_into().ok().map(u64::from_le_bytes);
        let u32_of = |b: &[u8]| b.try_into().ok().map(u32::from_le_bytes);
        let f64_of = |b: &[u8]| b.try_into().ok().map(f64::from_le_bytes);
        // The whole file is parsed before any of it is loaded: half a file
        // gives no pairs.
        struct ReadRow {
            left: u64,
            known: Vec<u64>,
            numbers: Vec<(u32, PairNumbers)>,
        }
        struct Read {
            context: u64,
            sides: Vec<u64>,
            rows: Vec<ReadRow>,
        }
        let mut tables: Vec<Read> = Vec::new();
        while let Some(context) = take(8).and_then(u64_of) {
            let Some(count) = take(8).and_then(u64_of) else {
                return;
            };
            let Ok(count) = usize::try_from(count) else {
                return;
            };
            let Some(body) = count.checked_mul(8).and_then(&mut take) else {
                return;
            };
            let sides: Vec<u64> = body
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| u64::from_le_bytes(*c))
                .collect();
            let words = sides.len().div_ceil(64);
            let Some(rows) = take(8).and_then(u64_of) else {
                return;
            };
            let mut read = Read {
                context,
                sides,
                rows: Vec::new(),
            };
            for _ in 0..rows {
                let Some(left) = take(8).and_then(u64_of) else {
                    return;
                };
                let Some(body) = words.checked_mul(8).and_then(&mut take) else {
                    return;
                };
                let known: Vec<u64> = body
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|c| u64::from_le_bytes(*c))
                    .collect();
                let Some(pulled) = take(8).and_then(u64_of) else {
                    return;
                };
                let mut numbers = Vec::new();
                for _ in 0..pulled {
                    let Some(column) = take(4).and_then(u32_of) else {
                        return;
                    };
                    let mut n = [0.0; 3];
                    for slot in &mut n {
                        let Some(v) = take(8).and_then(f64_of) else {
                            return;
                        };
                        *slot = v;
                    }
                    numbers.push((
                        column,
                        PairNumbers {
                            pull: n[0],
                            nearest: n[1],
                            touching: n[2],
                        },
                    ));
                }
                read.rows.push(ReadRow {
                    left,
                    known,
                    numbers,
                });
            }
            tables.push(read);
        }
        for read in tables {
            let table = self.table_of(read.context);
            // The file's columns in this table: the table's own column for
            // each side that it has, and a new column for each other side.
            // The new columns are not looked up in any run yet.
            let columns: Vec<u32> = read
                .sides
                .iter()
                .map(|side| match table.columns.get(side) {
                    Some(column) => *column,
                    None => {
                        let column = table.column(*side);
                        table.sides[column as usize].1 = 0;
                        column
                    }
                })
                .collect();
            for ReadRow {
                left,
                known,
                numbers,
            } in read.rows
            {
                // A row that this process has not measured itself is not
                // looked up in any run yet (a new row's run is 0).
                let row = table.rows.entry(left).or_default();
                for (at, column) in columns.iter().enumerate() {
                    if known
                        .get(at / 64)
                        .is_some_and(|word| word & (1 << (at % 64)) != 0)
                    {
                        row.known.set(*column);
                    }
                }
                for (at, n) in numbers {
                    let Some(column) = columns.get(at as usize) else {
                        continue;
                    };
                    // What this process measured itself stays.
                    if !row.numbers.contains_key(column) {
                        row.pulled.set(*column);
                        row.numbers.insert(*column, n);
                    }
                }
            }
        }
    }
}

fn memory() -> &'static Mutex<Store> {
    static MEMORY: OnceLock<Mutex<Store>> = OnceLock::new();
    MEMORY.get_or_init(|| Mutex::new(Store::default()))
}

/// How many pairs were measured since the process began. A session reads
/// this count to learn that it has something new to write down.
static READ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn read_count() -> u64 {
    READ.load(Ordering::Relaxed)
}

/// A hash of many numbers into one, the same on every machine and in every
/// build. Sides and contexts are known by this hash, so that the next
/// process finds a file that an earlier process wrote.
pub(crate) struct Mix(u64);

impl Default for Mix {
    fn default() -> Self {
        Mix(0x9e37_79b9_7f4a_7c15)
    }
}

impl Mix {
    pub(crate) fn word(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0xff51_afd7_ed55_8ccd);
        self.0 ^= self.0 >> 32;
    }

    pub(crate) fn number(&mut self, number: f64) {
        self.word(number.to_bits());
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.word(text.len() as u64);
        for chunk in text.as_bytes().chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.word(u64::from_le_bytes(word));
        }
    }

    pub(crate) fn finish(self) -> u64 {
        let mut h = self.0;
        h = (h ^ (h >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 29)
    }
}

/// The numbers of the pair of sides `left` and `right` in `context`: the
/// kept ones, or else the ones that `read` measures now, which are then
/// kept. With `compact`, an empty pair is kept as a single bit. That is
/// correct wherever a kern of 0 is left out, which holds for every model
/// with a smallest kern above 0. Without `compact`, every pair keeps its
/// numbers.
pub(crate) fn numbers_of(
    context: u64,
    left: u64,
    right: u64,
    compact: bool,
    read: impl FnOnce() -> PairNumbers,
) -> PairNumbers {
    if let Ok(mut store) = memory().lock()
        && let Some(kept) = store.kept(context, left, right, compact)
    {
        return kept;
    }
    let numbers = read();
    READ.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut store) = memory().lock() {
        store.keep(context, left, right, compact, numbers);
    }
    numbers
}

/// Keep the pair of sides `left` and `right` as an empty pair without
/// measuring it. This is for a pair that the kerning policy leaves alone. So
/// every row of a whole-font run is complete, whatever pairs it contains.
pub(crate) fn keep_nothing(context: u64, left: u64, right: u64) {
    if let Ok(mut store) = memory().lock() {
        store.keep(context, left, right, true, PairNumbers::NOTHING);
    }
    READ.fetch_add(1, Ordering::Relaxed);
}

/// Which pairs of the side `left` beside each of the sides `rights` in
/// `context` have numbers at all, given as their places in `rights`. Every
/// other pair of the row gets no kern under any voice. `None` unless every
/// one of the pairs was measured (or kept by [`keep_nothing`]). In that
/// case, the caller looks up each pair in turn.
pub(crate) fn pulled_beside(context: u64, left: u64, rights: &[u64]) -> Option<Vec<usize>> {
    memory().lock().ok()?.pulled(context, left, rights)
}

/// A whole-font run in `context` begins. From here on, the run looks up
/// every pair that the font needs. So a pair that was looked up before and
/// is not looked up again belongs to shapes that the font no longer has.
pub(crate) fn whole_run_begins(context: u64) {
    if let Ok(mut store) = memory().lock() {
        store.whole_run_begins(context);
    }
}

const MAGIC: &[u8; 8] = b"LLKERNQ1";

/// The file in a family's `.loveletter` folder that holds one style's
/// pairs, beside its glyph readings.
pub fn file_name(style: &str) -> String {
    let style: String = style
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!("kern-pairs.{style}")
}

/// Load the pairs written for `style` in `dir` into memory, beside what the
/// process measured itself. A missing, short or foreign file gives no
/// pairs, and they are measured off the glyphs again.
pub fn load(dir: &Path, style: &str) {
    let Ok(bytes) = std::fs::read(dir.join(file_name(style))) else {
        return;
    };
    if let Ok(mut store) = memory().lock() {
        store.take(&bytes);
    }
}

/// Write down the pairs kept for `contexts` (the font's own contexts). The
/// write replaces the style's file in `dir` in one step, so a reader sees
/// the old file or the new one, never half of one. After a whole-font run,
/// the file holds the pairs that the font needs as it is now: those whose
/// sides were looked up in the run or just before it. The rest is dropped,
/// from memory too. Before any run, every kept pair is written. Call it
/// while holding the font lock.
pub(crate) fn save(dir: &Path, style: &str, contexts: &[u64]) -> std::io::Result<()> {
    let out = match memory().lock() {
        Ok(mut store) => store.written(contexts),
        Err(_) => return Ok(()),
    };
    let file = file_name(style);
    let temporary = dir.join(format!("{file}.{}", std::process::id()));
    std::fs::write(&temporary, out)?;
    std::fs::rename(temporary, dir.join(file))
}

/// Forget every pair kept in memory, so that the store knows only what a
/// newly started process knows. For measuring, and for tests that compare a
/// cold run with a warm one.
pub fn forget() {
    if let Ok(mut store) = memory().lock() {
        *store = Store::default();
    }
}

// Why not the CLI or the UI: no reply shows which pairs the store keeps and which it
// measures again; the CLI shows only the kerns, which are the same either way.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    // Each test uses a store of its own, so that the measure's tests
    // running beside these change nothing here.
    use super::*;

    fn numbers(pull: f64) -> PairNumbers {
        PairNumbers {
            pull,
            nearest: -40.0,
            touching: -90.0,
        }
    }

    #[test]
    fn a_pair_kept_is_found_again_and_another_context_is_another_pair() {
        let mut store = Store::default();
        assert_eq!(store.kept(7, 1, 2, true), None);
        store.keep(7, 1, 2, true, numbers(30.0));
        assert_eq!(store.kept(7, 1, 2, true), Some(numbers(30.0)));
        // The sides the other way round are another pair, and so is the
        // same pair in another context.
        assert_eq!(store.kept(7, 2, 1, true), None);
        assert_eq!(store.kept(8, 1, 2, true), None);
        // A side measured beside one neighbour is not measured beside
        // another.
        assert_eq!(store.kept(7, 1, 3, true), None);
        store.keep(7, 4, 3, true, numbers(5.0));
        assert_eq!(store.kept(7, 1, 3, true), None);
    }

    #[test]
    fn a_pair_nothing_pulls_is_kept_as_that_alone_for_a_compact_reader() {
        let mut store = Store::default();
        let idle = PairNumbers {
            pull: 0.0,
            nearest: 12.0,
            touching: -3.0,
        };
        store.keep(7, 1, 2, true, idle);
        // Kept as an empty pair: no pull, nothing touching, and no numbers.
        let kept = store.kept(7, 1, 2, true).unwrap();
        assert!(kept.pull == 0.0 && kept.touching <= 0.0);
        assert!(store.tables[&7].rows[&1].numbers.is_empty());
        // A reader that keeps a kern of 0 needs the numbers themselves.
        assert_eq!(store.kept(7, 1, 2, false), None);
        store.keep(7, 1, 2, false, idle);
        assert_eq!(store.kept(7, 1, 2, false), Some(idle));
        assert_eq!(store.kept(7, 1, 2, true), Some(idle));
        // A pair whose ink touches is never an empty pair.
        let touching = PairNumbers {
            pull: 0.0,
            nearest: 20.0,
            touching: 4.0,
        };
        store.keep(7, 3, 4, true, touching);
        assert_eq!(store.kept(7, 3, 4, true), Some(touching));
    }

    #[test]
    fn a_row_read_whole_names_its_pairs_with_numbers() {
        let mut store = Store::default();
        store.keep(7, 1, 10, true, numbers(0.0));
        store.keep(7, 1, 11, true, numbers(30.0));
        // One pair of the row is not measured yet, so the store cannot
        // answer for the row.
        assert_eq!(store.pulled(7, 1, &[10, 11, 12]), None);
        store.keep(7, 1, 12, true, PairNumbers::NOTHING);
        assert_eq!(store.pulled(7, 1, &[10, 11, 12]), Some(vec![1]));
        assert_eq!(store.pulled(7, 1, &[12, 11]), Some(vec![1]));
        assert_eq!(store.pulled(7, 1, &[]), Some(vec![]));
        // Nor can it answer for a side that was never measured beside
        // anything, or for a column that the table does not know.
        assert_eq!(store.pulled(7, 2, &[10]), None);
        assert_eq!(store.pulled(7, 1, &[13]), None);
        assert_eq!(store.pulled(8, 1, &[10]), None);
    }

    #[test]
    fn pairs_written_down_come_back_and_a_whole_run_lets_the_rest_go() {
        let mut store = Store::default();
        store.keep(7, 1, 2, true, numbers(30.0));
        store.keep(7, 1, 3, true, numbers(0.0));
        store.keep(7, 5, 4, true, numbers(12.0));
        // Before any whole-font run, every kept pair is written.
        let file = store.written(&[7, 7]);
        let mut next = Store::default();
        next.take(&file);
        assert_eq!(next.kept(7, 1, 2, true), Some(numbers(30.0)));
        assert_eq!(next.kept(7, 1, 3, true).unwrap().pull, 0.0);
        assert_eq!(next.kept(7, 5, 4, true), Some(numbers(12.0)));
        // A pair that the file never held is not made up from its sides.
        assert_eq!(next.kept(7, 5, 2, true), None);
        assert_eq!(next.pulled(7, 1, &[2, 3]), Some(vec![0]));

        // A fresh process: a voice fit looks up one pair, then a whole-font
        // run looks up another. Their sides are what the font needs. The side
        // from the file that was never looked up belongs to a shape that the
        // font no longer has.
        let mut next = Store::default();
        next.take(&file);
        next.kept(7, 1, 3, true).unwrap();
        next.whole_run_begins(7);
        next.kept(7, 1, 2, true).unwrap();
        let file = next.written(&[7]);
        assert_eq!(next.kept(7, 5, 4, true), None, "let go in memory too");
        let mut third = Store::default();
        third.take(&file);
        assert_eq!(third.kept(7, 1, 2, true), Some(numbers(30.0)));
        assert!(third.kept(7, 1, 3, true).is_some());
        assert_eq!(third.kept(7, 5, 4, true), None);

        // What the process measured itself is not replaced by the file's
        // numbers.
        let mut own = Store::default();
        own.keep(7, 1, 2, true, numbers(31.0));
        own.take(&file);
        assert_eq!(own.kept(7, 1, 2, true), Some(numbers(31.0)));
        assert!(own.kept(7, 1, 3, true).is_some());
        // Bytes cut short, or not a file of pairs, give no pairs.
        let mut none = Store::default();
        none.take(&file[..file.len() - 5]);
        none.take(b"not pairs at all");
        assert!(none.tables.is_empty());
    }

    #[test]
    fn the_table_asked_longest_ago_makes_room() {
        let mut store = Store::default();
        for context in 0..TABLES_MOST as u64 {
            store.keep(context, 1, 2, true, numbers(5.0));
        }
        // Look up the first table again, then keep a pair in a new context.
        // The second table, now the one looked up longest ago, is dropped.
        store.whole_run_begins(0);
        store.keep(100, 1, 2, true, numbers(5.0));
        assert!(store.tables.contains_key(&0));
        assert!(!store.tables.contains_key(&1));
        assert_eq!(store.tables.len(), TABLES_MOST);
    }

    #[test]
    fn the_file_is_written_and_read_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        // A context that no font has, so that the measure's tests leave it
        // alone.
        let context = 0x51de_0f11_e000_0001;
        let read = numbers_of(context, 1, 2, true, || numbers(30.0));
        save(dir.path(), "Bold Italic", &[context]).unwrap();
        assert!(dir.path().join("kern-pairs.Bold-Italic").exists());
        load(dir.path(), "Bold Italic");
        assert_eq!(numbers_of(context, 1, 2, true, || numbers(30.0)), read);
        // A missing file gives no pairs, not an error.
        load(dir.path(), "Regular");
    }
}
