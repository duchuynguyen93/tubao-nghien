//! The store that kept each band as maps of rows, as it was before cells moved into per-column
//! blocks. Test builds only: the reference the block store must match.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ops::RangeInclusive;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef};
use serde::{Deserialize, Serialize};

use crate::cell::Cell;

const BAND: u32 = 64;

fn has_value(cell: &Cell) -> bool {
    cell.has_content()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Band {
    /// row → (col → cell)
    rows: BTreeMap<u32, BTreeMap<u32, Cell>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellStore {
    bands: BTreeMap<u32, Arc<Band>>,
    len: usize,
}

impl CellStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, c: CellRef) -> Option<&Cell> {
        self.bands.get(&(c.row / BAND))?.rows.get(&c.row)?.get(&c.col)
    }
    /// Mutable access (copies the band if shared).
    pub fn get_mut(&mut self, c: CellRef) -> Option<&mut Cell> {
        let band = self.bands.get_mut(&(c.row / BAND))?;
        // A miss only needs preflight if make_mut would copy a shared band.
        if Arc::strong_count(band) > 1 && !band.rows.get(&c.row).is_some_and(|r| r.contains_key(&c.col)) {
            return None;
        }
        Arc::make_mut(band).rows.get_mut(&c.row)?.get_mut(&c.col)
    }
    /// Stores a cell; a default (empty, unstyled) cell is removed instead.
    pub fn set(&mut self, c: CellRef, cell: Cell) {
        if cell.is_blank() {
            self.remove(c);
            return;
        }
        let band = Arc::make_mut(self.bands.entry(c.row / BAND).or_default());
        if band.rows.entry(c.row).or_default().insert(c.col, cell).is_none() {
            self.len += 1;
        }
    }
    /// Puts every cell in the band its row says and recounts the length — serialized band keys
    /// and the cached count are derived state, and the ones a file carries are not trusted. Cells
    /// outside the sheet grid are dropped; returns how many (#1008).
    pub fn rebuild(&mut self) -> usize {
        let mut out = CellStore::new();
        let mut dropped = 0;
        for (_, band) in std::mem::take(&mut self.bands) {
            for (row, cols) in band.rows.iter() {
                for (col, cell) in cols.iter() {
                    let at = CellRef::new(*row, *col);
                    if at.is_valid() {
                        out.set(at, cell.clone());
                    } else {
                        dropped += 1;
                    }
                }
            }
        }
        *self = out;
        dropped
    }

    pub fn remove(&mut self, c: CellRef) -> Option<Cell> {
        let key = c.row / BAND;
        let band = self.bands.get_mut(&key)?;
        if !band.rows.get(&c.row).is_some_and(|r| r.contains_key(&c.col)) {
            return None;
        }
        let b = Arc::make_mut(band);
        let row = b.rows.get_mut(&c.row)?;
        let old = row.remove(&c.col);
        if row.is_empty() {
            b.rows.remove(&c.row);
        }
        if b.rows.is_empty() {
            self.bands.remove(&key);
        }
        if old.is_some() {
            self.len -= 1;
        }
        old
    }
    /// Cells in `r`, row-major. Efficient for sparse data: skips empty bands and rows.
    pub fn iter_range(&self, r: RangeRef) -> impl Iterator<Item = (CellRef, &Cell)> + '_ {
        let (b0, b1) = (r.start.row / BAND, r.end.row / BAND);
        self.bands.range(b0..=b1).flat_map(move |(_, band)| {
            band.rows
                .range(r.start.row..=r.end.row)
                .flat_map(move |(row, cols)| cols.range(r.start.col..=r.end.col).map(move |(col, cell)| (CellRef::new(*row, *col), cell)))
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = (CellRef, &Cell)> + '_ {
        self.bands
            .values()
            .flat_map(|band| band.rows.iter().flat_map(|(row, cols)| cols.iter().map(move |(col, cell)| (CellRef::new(*row, *col), cell))))
    }
    /// Cells of one row in `c0..=c1`.
    pub fn row(&self, row: u32, c0: u32, c1: u32) -> impl Iterator<Item = (u32, &Cell)> + '_ {
        self.bands.get(&(row / BAND)).and_then(|b| b.rows.get(&row)).into_iter().flat_map(move |cols| cols.range(c0..=c1).map(|(c, cell)| (*c, cell)))
    }
    /// Smallest range containing every stored cell, `None` when empty.
    pub fn used_range(&self) -> Option<RangeRef> {
        let first_band = self.bands.values().next()?;
        let last_band = self.bands.values().next_back()?;
        let r0 = *first_band.rows.keys().next()?;
        let r1 = *last_band.rows.keys().next_back()?;
        let mut c0 = u32::MAX;
        let mut c1 = 0;
        for band in self.bands.values() {
            for cols in band.rows.values() {
                if let (Some(a), Some(b)) = (cols.keys().next(), cols.keys().next_back()) {
                    c0 = c0.min(*a);
                    c1 = c1.max(*b);
                }
            }
        }
        if c0 == u32::MAX {
            return None;
        }
        Some(RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1)))
    }
    /// Last stored row in column `col` at or above `below_or_at` (for Ctrl+arrow navigation).
    pub fn has(&self, c: CellRef) -> bool {
        self.get(c).is_some_and(has_value)
    }
    /// Last row (inclusive, capped at `cap`) of the maximal run of contiguous rows at or after
    /// `from.row` that store a cell in `from.col` with a non-empty *value* in `from.col`. `None`
    /// when `from` itself doesn't qualify.
    ///
    /// Deliberately narrower than `has`/`get` (which also count a formula with no cached value
    /// yet, for Ctrl+arrow navigation): this matches `Sheet::value_ref`, whose callers test the
    /// `Value` it returns with `!v.is_empty()` regardless of whether a formula produced it — a
    /// formula cell with an empty cached value (`=""`, or not yet recalculated) is "empty" to
    /// them. A stored cell with no value and no formula (for example a formatted spill child) does
    /// fall through to `spill` in `value_ref`, so `last_contiguous_nonempty` asks `value_ref`
    /// about the row where this run stops.
    ///
    /// Walks each band's row map with `BTreeMap::range` (one in-order pass per band) instead of
    /// one `get` per row, so a long, densely-populated run costs roughly one tree-traversal step
    /// per row rather than one binary search per row.
    pub fn contiguous_value_run(&self, from: CellRef, cap: u32) -> Option<u32> {
        let mut last = None;
        let mut expect = from.row;
        while expect <= cap {
            let band_key = expect / BAND;
            let Some(band) = self.bands.get(&band_key) else { break };
            let band_hi = ((band_key + 1) * BAND - 1).min(cap);
            let mut advanced = false;
            for (r, cols) in band.rows.range(expect..=band_hi) {
                if *r != expect || cols.get(&from.col).is_none_or(|c| c.value.is_empty()) {
                    return last;
                }
                last = Some(expect);
                expect += 1;
                advanced = true;
            }
            if !advanced {
                break;
            }
        }
        last
    }
    /// Positions whose cells differ between `self` and `other` (stored on one side only, or not
    /// equal). Bands both stores share are skipped, so comparing an edited copy with the store
    /// it was cloned from only visits the bands the edit touched.
    pub fn diff(&self, other: &CellStore) -> Vec<CellRef> {
        let empty = Band::default();
        let mut keys: Vec<u32> = self.bands.keys().chain(other.bands.keys()).copied().collect();
        keys.sort_unstable();
        keys.dedup();
        let mut out = Vec::new();
        for k in keys {
            let (a, b) = (self.bands.get(&k), other.bands.get(&k));
            if let (Some(a), Some(b)) = (a, b)
                && Arc::ptr_eq(a, b)
            {
                continue;
            }
            let (a, b) = (a.map_or(&empty, |x| x), b.map_or(&empty, |x| x));
            for (row, cols) in &a.rows {
                for (col, cell) in cols {
                    if b.rows.get(row).and_then(|r| r.get(col)) != Some(cell) {
                        out.push(CellRef::new(*row, *col));
                    }
                }
            }
            for (row, cols) in &b.rows {
                for col in cols.keys() {
                    if !a.rows.get(row).is_some_and(|r| r.contains_key(col)) {
                        out.push(CellRef::new(*row, *col));
                    }
                }
            }
        }
        out
    }
    /// Approximate heap storage kept alive by this snapshot's bands that `newer` no longer
    /// shares. This is for bounding Undo history, not for reporting process memory: BTreeMap
    /// nodes and allocator overhead vary by platform. Shared formulas and values are counted
    /// only when the newer band no longer holds the same Arc.
    #[allow(dead_code)] // The block store charges by block, so there is nothing to compare.
    pub fn retained_bytes_against(&self, newer: &CellStore) -> usize {
        use std::mem::size_of;

        let mut bytes = 0usize;
        for (key, band) in &self.bands {
            let next = newer.bands.get(key);
            if next.is_some_and(|b| Arc::ptr_eq(b, band)) {
                continue;
            }
            bytes = bytes.saturating_add(size_of::<Band>());
            for (row, cols) in &band.rows {
                bytes = bytes.saturating_add(size_of::<u32>() + 3 * size_of::<usize>());
                let next_row = next.and_then(|b| b.rows.get(row));
                for (col, cell) in cols {
                    // Cells and BTreeMap nodes are duplicated with a cloned band even when
                    // their formula/value Arcs are still shared with the next snapshot.
                    bytes = bytes.saturating_add(size_of::<u32>() + size_of::<Cell>() + 3 * size_of::<usize>());
                    // Inline scalars have no separately retained allocations. Their
                    // node and cell sizes have already been charged above.
                    if cell.formula.is_none() && !matches!(cell.value, gridcraft_core::Value::Text(_) | gridcraft_core::Value::Array(_)) {
                        continue;
                    }
                    let next_cell = next_row.and_then(|r| r.get(col));
                    if let Some(formula) = &cell.formula
                        && !next_cell.and_then(|c| c.formula.as_ref()).is_some_and(|f| Arc::ptr_eq(f, formula))
                    {
                        bytes = bytes.saturating_add(size_of::<crate::cell::Formula>() + formula.text.len());
                        if let Some(expr) = &formula.expr {
                            expr.walk(&mut |_| bytes = bytes.saturating_add(size_of::<gridcraft_formula::Expr>()));
                        }
                    }
                    match &cell.value {
                        gridcraft_core::Value::Text(text)
                            if !next_cell.and_then(|c| c.value.as_text()).is_some_and(|t| std::ptr::eq(t, text.as_ref())) =>
                        {
                            bytes = bytes.saturating_add(text.len());
                        }
                        gridcraft_core::Value::Array(array)
                            if !next_cell.is_some_and(|c| matches!(&c.value, gridcraft_core::Value::Array(a) if Arc::ptr_eq(a, array))) =>
                        {
                            bytes = bytes.saturating_add(
                                size_of::<gridcraft_core::Array>() + array.data.len().saturating_mul(size_of::<gridcraft_core::Value>()),
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
        bytes
    }
    /// Removes every cell in `r` and returns them, row-major.
    pub fn take_range(&mut self, r: RangeRef) -> Vec<(CellRef, Cell)> {
        if r.end.col < gridcraft_core::MAX_COLS - 1 {
            // A block with columns to its right: cutting it out of each row map measured slower
            // than removing its cells one by one (#3575).
            let keys: Vec<CellRef> = self.iter_range(r).map(|(c, _)| c).collect();
            return keys.into_iter().filter_map(|c| self.remove(c).map(|cell| (c, cell))).collect();
        }
        let rows = self.take_rows(r.start.row..=r.end.row, r.start.col..=r.end.col);
        rows.into_iter().flat_map(|(row, cols)| cols.into_iter().map(move |(col, cell)| (CellRef::new(row, col), cell))).collect()
    }
    /// Rows strictly greater than or equal to `from` moved by `delta` (positive = down). Rows that
    /// would land before `from`... callers delete the vacated block first.
    pub fn shift_rows(&mut self, from: u32, delta: i64) {
        let moved = self.take_rows(from..=u32::MAX, 0..=u32::MAX);
        self.put_rows(moved.into_iter().filter_map(|(row, cols)| Some((shifted(row, delta, gridcraft_core::MAX_ROWS)?, cols))));
    }
    pub fn shift_cols(&mut self, from: u32, delta: i64) {
        let moved = self.take_rows(0..=u32::MAX, from..=u32::MAX);
        self.put_rows(moved.into_iter().map(|(row, cols)| (row, shift_keys(cols, delta))));
    }
    /// Deletes the rows in `spans` (`(first, count)`, ascending and disjoint) and closes the gaps
    /// in one pass: each later cell moves up once by the number of deleted rows above it.
    pub fn delete_rows(&mut self, spans: &[(u32, u32)]) {
        self.delete_lines(spans, true);
    }
    /// Column form of [`CellStore::delete_rows`].
    pub fn delete_cols(&mut self, spans: &[(u32, u32)]) {
        self.delete_lines(spans, false);
    }
    fn delete_lines(&mut self, spans: &[(u32, u32)], rows: bool) {
        let Some(&(first, _)) = spans.first() else { return };
        // Lines deleted before the end of each span, for mapping a kept line to its new place.
        let mut before = Vec::with_capacity(spans.len());
        let mut total = 0u32;
        for &(_, count) in spans {
            total = total.saturating_add(count);
            before.push(total);
        }
        let map = |v: u32| -> Option<u32> {
            let i = spans.partition_point(|&(at, _)| at <= v);
            let Some(i) = i.checked_sub(1) else { return Some(v) };
            let (at, count) = spans.get(i).copied().unwrap_or_default();
            if v - at < count { None } else { Some(v - before.get(i).copied().unwrap_or_default()) }
        };
        let keys: Vec<CellRef> = if rows {
            let r = RangeRef::new(CellRef::new(first, 0), CellRef::new(gridcraft_core::MAX_ROWS - 1, gridcraft_core::MAX_COLS - 1));
            self.iter_range(r).map(|(c, _)| c).collect()
        } else {
            self.iter().filter(|(c, _)| c.col >= first).map(|(c, _)| c).collect()
        };
        let moved: Vec<(CellRef, Cell)> = keys.into_iter().filter_map(|c| self.remove(c).map(|cell| (c, cell))).collect();
        for (c, cell) in moved {
            let to = if rows { map(c.row).map(|r| CellRef::new(r, c.col)) } else { map(c.col).map(|x| CellRef::new(c.row, x)) };
            if let Some(to) = to {
                self.set(to, cell);
            }
        }
    }
    /// Shifts cells within rows `r0..=r1` and columns `>= from` horizontally (Insert/Delete Cells
    /// with shift right/left).
    pub fn shift_cols_in_rows(&mut self, r0: u32, r1: u32, from: u32, delta: i64) {
        let r = RangeRef::new(CellRef::new(r0, from), CellRef::new(r1, gridcraft_core::MAX_COLS - 1));
        let moved = self.take_rows(r.start.row..=r.end.row, r.start.col..=r.end.col);
        self.put_rows(moved.into_iter().map(|(row, cols)| (row, shift_keys(cols, delta))));
    }
    /// Shifts cells within columns `c0..=c1` and rows `>= from` vertically.
    pub fn shift_rows_in_cols(&mut self, c0: u32, c1: u32, from: u32, delta: i64) {
        // Cell by cell: the moved cells sit between columns that stay, so moving row maps
        // measured no faster here (#3575).
        let range = RangeRef::new(CellRef::new(from, c0), CellRef::new(gridcraft_core::MAX_ROWS - 1, c1));
        for (c, cell) in self.take_range(range) {
            if let Some(nr) = shifted(c.row, delta, gridcraft_core::MAX_ROWS) {
                self.set(CellRef::new(nr, c.col), cell);
            }
        }
    }
    /// Removes the cells in `rows` x `cols` and returns them grouped by row, in row order. Moves
    /// whole column maps (or the split-off part of one) instead of removing cell by cell, and only
    /// copies bands that hold a cell in the block, so snapshots keep sharing the others.
    fn take_rows(&mut self, rows: RangeInclusive<u32>, cols: RangeInclusive<u32>) -> Vec<(u32, BTreeMap<u32, Cell>)> {
        let (r0, r1, c0, c1) = (*rows.start(), *rows.end(), *cols.start(), *cols.end());
        let mut out = Vec::new();
        if r0 > r1 || c0 > c1 {
            return out;
        }
        let whole_rows = c0 == 0 && c1 == u32::MAX;
        let keys: Vec<u32> = self
            .bands
            .range(r0 / BAND..=r1 / BAND)
            .filter(|(_, band)| band.rows.range(r0..=r1).any(|(_, row)| row.range(c0..=c1).next().is_some()))
            .map(|(k, _)| *k)
            .collect();
        for key in keys {
            let Some(band) = self.bands.get_mut(&key) else { continue };
            let inside = |row: Option<&u32>| row.is_some_and(|r| (r0..=r1).contains(r));
            if whole_rows && inside(band.rows.keys().next()) && inside(band.rows.keys().next_back()) {
                // The whole band moves: no splitting.
                let Some(band) = self.bands.remove(&key) else { continue };
                for (row, taken) in Arc::unwrap_or_clone(band).rows {
                    self.len -= taken.len();
                    out.push((row, taken));
                }
                continue;
            }
            let band = Arc::make_mut(band);
            let mut block = band.rows.split_off(&r0);
            let mut tail = match r1.checked_add(1) {
                Some(next) => block.split_off(&next),
                None => BTreeMap::new(),
            };
            for (row, mut kept) in block {
                let taken = if whole_rows {
                    std::mem::take(&mut kept)
                } else if c1.checked_add(1).is_none_or(|next| kept.range(next..).next().is_none()) {
                    // Nothing right of the block: one split.
                    kept.split_off(&c0)
                } else {
                    let mut taken = BTreeMap::new();
                    for (col, cell) in kept.extract_if(c0..=c1, |_, _| true) {
                        taken.insert(col, cell);
                    }
                    taken
                };
                if !kept.is_empty() {
                    band.rows.insert(row, kept);
                }
                if !taken.is_empty() {
                    self.len -= taken.len();
                    out.push((row, taken));
                }
            }
            band.rows.append(&mut tail);
            if band.rows.is_empty() {
                self.bands.remove(&key);
            }
        }
        out
    }
    /// Stores rows of cells (each row at most once) the way `set` stores each cell: a cell
    /// replaces what is there, and a blank cell clears its destination instead of being stored.
    /// A row with nothing stored yet takes the whole map. Rows in order share one band lookup.
    fn put_rows(&mut self, rows: impl Iterator<Item = (u32, BTreeMap<u32, Cell>)>) {
        let mut rows = rows.peekable();
        let mut group = Vec::new();
        while let Some((first, cols)) = rows.next() {
            let key = first / BAND;
            group.clear();
            group.push((first, cols));
            while let Some(next) = rows.next_if(|(row, _)| row / BAND == key) {
                group.push(next);
            }
            // Leave the band shared when only blank cells land on empty positions.
            let existing = self.bands.get(&key);
            let writes = group.iter().any(|(row, cols)| {
                let dest = existing.and_then(|band| band.rows.get(row));
                cols.iter().any(|(col, cell)| !cell.is_blank() || dest.is_some_and(|d| d.contains_key(col)))
            });
            if !writes {
                continue;
            }
            let band = Arc::make_mut(self.bands.entry(key).or_default());
            for (row, mut cols) in group.drain(..) {
                match band.rows.entry(row) {
                    Entry::Vacant(slot) => {
                        if cols.values().any(Cell::is_blank) {
                            cols.retain(|_, cell| !cell.is_blank());
                        }
                        if !cols.is_empty() {
                            self.len += cols.len();
                            slot.insert(cols);
                        }
                    }
                    Entry::Occupied(mut slot) => {
                        let dest = slot.get_mut();
                        for (col, cell) in cols {
                            if cell.is_blank() {
                                if dest.remove(&col).is_some() {
                                    self.len -= 1;
                                }
                            } else if dest.insert(col, cell).is_none() {
                                self.len += 1;
                            }
                        }
                        if dest.is_empty() {
                            slot.remove();
                        }
                    }
                }
            }
            if band.rows.is_empty() {
                self.bands.remove(&key);
            }
        }
    }
}

/// `at + delta` when it lies in `0..limit`.
fn shifted(at: u32, delta: i64, limit: u32) -> Option<u32> {
    let to = (at as i64).checked_add(delta)?;
    if (0..limit as i64).contains(&to) { Some(to as u32) } else { None }
}

/// The cells of one row with their columns moved by `delta`; cells that would leave the sheet are
/// dropped.
fn shift_keys(cols: BTreeMap<u32, Cell>, delta: i64) -> BTreeMap<u32, Cell> {
    let mut out = BTreeMap::new();
    for (col, cell) in cols {
        if let Some(c) = shifted(col, delta, gridcraft_core::MAX_COLS) {
            out.insert(c, cell);
        }
    }
    out
}
