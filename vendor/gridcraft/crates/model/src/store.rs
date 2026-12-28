//! Copy-on-write sparse cell storage.
//!
//! Cells live in blocks of 64 rows by one column. A band (the blocks of one 64-row strip) and each
//! of its blocks sit behind an `Arc`. Cloning a store (an undo snapshot) copies only the band
//! pointers; editing a cell copies its band's list of block pointers and its one block, so the
//! other columns stay shared.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef};
use serde::ser::{SerializeMap, SerializeStruct};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::cell::Cell;

#[cfg(test)]
mod old;

const BAND: u32 = 64;

fn has_value(cell: &Cell) -> bool {
    cell.has_content()
}

/// The set bits of `mask`, lowest first.
fn bits(mut mask: u64) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let bit = mask.trailing_zeros();
        mask &= mask - 1;
        Some(bit)
    })
}

/// The rows of `r0..=r1` that band `key` covers, as a block mask.
fn row_mask(key: u32, r0: u32, r1: u32) -> u64 {
    let base = key * BAND;
    let Some(hi) = r1.checked_sub(base) else { return 0 };
    let (lo, hi) = (r0.saturating_sub(base), hi.min(BAND - 1));
    if lo > hi { 0 } else { (u64::MAX << lo) & (u64::MAX >> (BAND - 1 - hi)) }
}

/// The cells of one column within one band. Bit `b` of `mask` says the band's row `b` stores a
/// cell, and `cells` holds those cells in row order. Every `bit` argument is below [`BAND`].
#[derive(Clone, Debug, Default, PartialEq)]
struct Block {
    mask: u64,
    cells: Vec<Cell>,
}

impl Block {
    fn has(&self, bit: u32) -> bool {
        self.mask & (1 << bit) != 0
    }
    /// Where the cell of row `bit` sits, or would sit, in `cells`.
    fn rank(&self, bit: u32) -> usize {
        (self.mask & ((1 << bit) - 1)).count_ones() as usize
    }
    fn get(&self, bit: u32) -> Option<&Cell> {
        if self.has(bit) { self.cells.get(self.rank(bit)) } else { None }
    }
    fn get_mut(&mut self, bit: u32) -> Option<&mut Cell> {
        if self.has(bit) {
            let at = self.rank(bit);
            self.cells.get_mut(at)
        } else {
            None
        }
    }
    /// Stores `cell` in row `bit`; `true` when that row held nothing.
    fn insert(&mut self, bit: u32, cell: Cell) -> bool {
        if let Some(slot) = self.get_mut(bit) {
            *slot = cell;
            return false;
        }
        self.cells.insert(self.rank(bit), cell);
        self.mask |= 1 << bit;
        true
    }
    fn remove(&mut self, bit: u32) -> Option<Cell> {
        if !self.has(bit) {
            return None;
        }
        let cell = self.cells.remove(self.rank(bit));
        self.mask &= !(1 << bit);
        Some(cell)
    }
    /// `(bit, cell)` in row order.
    fn iter(&self) -> impl Iterator<Item = (u32, &Cell)> + '_ {
        bits(self.mask).zip(&self.cells)
    }
    fn into_cells(self) -> impl Iterator<Item = (u32, Cell)> {
        bits(self.mask).zip(self.cells)
    }
    /// Moves the cells on the rows of `rows` into a new block.
    fn split_off(&mut self, rows: u64) -> Block {
        let hit = self.mask & rows;
        let mut taken = Block { mask: hit, cells: Vec::with_capacity(hit.count_ones() as usize) };
        let mut kept = Vec::with_capacity((self.mask & !hit).count_ones() as usize);
        for (bit, cell) in bits(self.mask).zip(std::mem::take(&mut self.cells)) {
            if hit & (1 << bit) != 0 {
                taken.cells.push(cell);
            } else {
                kept.push(cell);
            }
        }
        self.mask &= !hit;
        self.cells = kept;
        taken
    }
}

/// The non-empty blocks of one 64-row strip, by ascending column.
#[derive(Clone, Debug, Default, PartialEq)]
struct Band {
    cols: Vec<(u32, Arc<Block>)>,
}

impl Band {
    fn find(&self, col: u32) -> Result<usize, usize> {
        self.cols.binary_search_by_key(&col, |(c, _)| *c)
    }
    fn block(&self, col: u32) -> Option<&Arc<Block>> {
        self.cols.get(self.find(col).ok()?).map(|(_, block)| block)
    }
    /// The blocks of columns `c0..=c1`.
    fn span(&self, c0: u32, c1: u32) -> &[(u32, Arc<Block>)] {
        let lo = self.cols.partition_point(|(c, _)| *c < c0);
        let hi = self.cols.partition_point(|(c, _)| *c <= c1);
        self.cols.get(lo..hi).unwrap_or_default()
    }
    /// The rows that store a cell in any column, as a block mask.
    fn rows(&self) -> u64 {
        self.cols.iter().fold(0, |mask, (_, block)| mask | block.mask)
    }
    /// Stores `cell`; `true` when the position held nothing.
    fn insert(&mut self, col: u32, bit: u32, cell: Cell) -> bool {
        match self.find(col) {
            Ok(i) => self.cols.get_mut(i).is_some_and(|(_, block)| Arc::make_mut(block).insert(bit, cell)),
            Err(i) => {
                self.cols.insert(i, (col, Arc::new(Block { mask: 1 << bit, cells: vec![cell] })));
                true
            }
        }
    }
    /// Moves the cells on `rows` in columns `c0..=c1` (`c0 <= c1`) to `out`. A block that moves
    /// whole keeps its `Arc`.
    fn take(&mut self, key: u32, rows: u64, (c0, c1): (u32, u32), out: &mut Vec<Piece>) {
        let lo = self.cols.partition_point(|(c, _)| *c < c0);
        let hi = self.cols.partition_point(|(c, _)| *c <= c1);
        let span: Vec<(u32, Arc<Block>)> = self.cols.drain(lo..hi).collect();
        let mut kept = Vec::with_capacity(span.len());
        for (col, mut block) in span {
            let hit = block.mask & rows;
            if hit == block.mask {
                out.push(Piece { band: key, col, block });
                continue;
            }
            if hit != 0 {
                let taken = Arc::make_mut(&mut block).split_off(hit);
                out.push(Piece { band: key, col, block: Arc::new(taken) });
            }
            kept.push((col, block));
        }
        self.cols.splice(lo..lo, kept);
    }
}

/// Cells taken out of a store, or about to be put into one: a block and where it sits.
struct Piece {
    band: u32,
    col: u32,
    block: Arc<Block>,
}

impl Piece {
    fn into_cells(self) -> impl Iterator<Item = (CellRef, Cell)> {
        let (base, col) = (self.band * BAND, self.col);
        Arc::unwrap_or_clone(self.block).into_cells().map(move |(bit, cell)| (CellRef::new(base + bit, col), cell))
    }
}

/// The cells of some columns of one band, row-major.
struct BandCells<'a> {
    cols: &'a [(u32, Arc<Block>)],
    base: u32,
    /// Rows still to visit.
    rows: u64,
    /// The next column to try on the lowest of those rows.
    next: usize,
}

impl<'a> BandCells<'a> {
    fn new(key: u32, cols: &'a [(u32, Arc<Block>)], rows: u64) -> Self {
        let stored = cols.iter().fold(0, |mask, (_, block)| mask | block.mask);
        BandCells { cols, base: key * BAND, rows: rows & stored, next: 0 }
    }
}

impl<'a> Iterator for BandCells<'a> {
    type Item = (CellRef, &'a Cell);
    fn next(&mut self) -> Option<Self::Item> {
        while self.rows != 0 {
            let bit = self.rows.trailing_zeros();
            while let Some((col, block)) = self.cols.get(self.next) {
                self.next += 1;
                if let Some(cell) = block.get(bit) {
                    return Some((CellRef::new(self.base + bit, *col), cell));
                }
            }
            self.rows &= self.rows - 1;
            self.next = 0;
        }
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellStore {
    /// Keyed by `row / BAND`. No band and no block is empty.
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
    fn block(&self, c: CellRef) -> Option<&Block> {
        self.bands.get(&(c.row / BAND))?.block(c.col).map(|block| &**block)
    }
    pub fn get(&self, c: CellRef) -> Option<&Cell> {
        self.block(c)?.get(c.row % BAND)
    }
    /// Mutable access (copies the band's block list and the block if shared).
    pub fn get_mut(&mut self, c: CellRef) -> Option<&mut Cell> {
        let bit = c.row % BAND;
        let band = self.bands.get_mut(&(c.row / BAND))?;
        let at = band.find(c.col).ok()?;
        // A miss must not copy anything.
        if !band.cols.get(at)?.1.has(bit) {
            return None;
        }
        Arc::make_mut(&mut Arc::make_mut(band).cols.get_mut(at)?.1).get_mut(bit)
    }
    /// Stores a cell; a default (empty, unstyled) cell is removed instead.
    pub fn set(&mut self, c: CellRef, cell: Cell) {
        if cell.is_blank() {
            self.remove(c);
            return;
        }
        self.store(c, cell);
    }
    /// Stores a cell as it is, blank or not.
    fn store(&mut self, c: CellRef, cell: Cell) {
        let band = Arc::make_mut(self.bands.entry(c.row / BAND).or_default());
        if band.insert(c.col, c.row % BAND, cell) {
            self.len += 1;
        }
    }
    /// Puts every cell in the band its row says and recounts the length — serialized band keys
    /// and the cached count are derived state, and the ones a file carries are not trusted. Cells
    /// outside the sheet grid are dropped; returns how many (#1008).
    pub fn rebuild(&mut self) -> usize {
        let mut out = CellStore::new();
        let mut dropped = 0;
        for (key, band) in std::mem::take(&mut self.bands) {
            for (col, block) in Arc::unwrap_or_clone(band).cols {
                for (at, cell) in (Piece { band: key, col, block }).into_cells() {
                    if at.is_valid() {
                        out.set(at, cell);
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
        let (key, bit) = (c.row / BAND, c.row % BAND);
        let band = self.bands.get_mut(&key)?;
        let at = band.find(c.col).ok()?;
        // A miss must not copy anything.
        if !band.cols.get(at)?.1.has(bit) {
            return None;
        }
        let band = Arc::make_mut(band);
        let (_, block) = band.cols.get_mut(at)?;
        let old = Arc::make_mut(block).remove(bit);
        if block.mask == 0 {
            band.cols.remove(at);
        }
        if band.cols.is_empty() {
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
        // `BTreeMap::range` rejects an inverted range; the row and column spans leave it empty.
        self.bands
            .range(b0.min(b1)..=b1)
            .flat_map(move |(key, band)| BandCells::new(*key, band.span(r.start.col, r.end.col), row_mask(*key, r.start.row, r.end.row)))
    }
    pub fn iter(&self) -> impl Iterator<Item = (CellRef, &Cell)> + '_ {
        self.bands.iter().flat_map(|(key, band)| BandCells::new(*key, &band.cols, u64::MAX))
    }
    /// Cells of one row in `c0..=c1`.
    pub fn row(&self, row: u32, c0: u32, c1: u32) -> impl Iterator<Item = (u32, &Cell)> + '_ {
        let cols = self.bands.get(&(row / BAND)).map(|band| band.span(c0, c1)).unwrap_or_default();
        cols.iter().filter_map(move |(col, block)| Some((*col, block.get(row % BAND)?)))
    }
    /// Smallest range containing every stored cell, `None` when empty.
    pub fn used_range(&self) -> Option<RangeRef> {
        let (first, top) = self.bands.iter().next()?;
        let (last, bottom) = self.bands.iter().next_back()?;
        let r0 = first * BAND + top.rows().trailing_zeros();
        let r1 = last * BAND + bottom.rows().checked_ilog2()?;
        let mut c0 = u32::MAX;
        let mut c1 = 0;
        for band in self.bands.values() {
            if let (Some((a, _)), Some((b, _))) = (band.cols.first(), band.cols.last()) {
                c0 = c0.min(*a);
                c1 = c1.max(*b);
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
    /// Looks up the column's block once per band, so a long, densely-populated run costs a bit
    /// test per row rather than a search per row.
    pub fn contiguous_value_run(&self, from: CellRef, cap: u32) -> Option<u32> {
        let mut last = None;
        let mut row = from.row;
        while row <= cap {
            let Some(block) = self.block(CellRef::new(row, from.col)) else { break };
            for bit in row % BAND..BAND {
                if row > cap || block.get(bit).is_none_or(|c| c.value.is_empty()) {
                    return last;
                }
                last = Some(row);
                let Some(next) = row.checked_add(1) else { return last };
                row = next;
            }
        }
        last
    }
    /// Positions whose cells differ between `self` and `other` (stored on one side only, or not
    /// equal). Bands and blocks both stores share are skipped, so comparing an edited copy with
    /// the store it was cloned from only visits the blocks the edit touched.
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
            diff_band(k, a, b, &mut out);
        }
        out
    }
    /// Approximate heap storage kept alive by this snapshot's bands and blocks that `newer` no
    /// longer shares. This is for bounding Undo history, not for reporting process memory:
    /// BTreeMap nodes and allocator overhead vary by platform. Shared formulas and values are
    /// counted only when the newer cell no longer holds the same Arc.
    pub fn retained_bytes_against(&self, newer: &CellStore) -> usize {
        use std::mem::size_of;

        let mut bytes = 0usize;
        for (key, band) in &self.bands {
            let next = newer.bands.get(key);
            if next.is_some_and(|b| Arc::ptr_eq(b, band)) {
                continue;
            }
            bytes = bytes.saturating_add(size_of::<Band>() + band.cols.len() * size_of::<(u32, Arc<Block>)>());
            for (col, block) in &band.cols {
                let next_block = next.and_then(|b| b.block(*col));
                if next_block.is_some_and(|b| Arc::ptr_eq(b, block)) {
                    continue;
                }
                // The block's `Arc` counts, the block and its cells are duplicated even when
                // the cells' formula/value Arcs are still shared with the next snapshot.
                bytes = bytes.saturating_add(2 * size_of::<usize>() + size_of::<Block>() + block.cells.capacity() * size_of::<Cell>());
                for (bit, cell) in block.iter() {
                    bytes = bytes.saturating_add(retained_by_cell(cell, next_block.and_then(|b| b.get(bit))));
                }
            }
        }
        bytes
    }
    /// Removes every cell in `r` and returns them, row-major.
    pub fn take_range(&mut self, r: RangeRef) -> Vec<(CellRef, Cell)> {
        let pieces = self.take_block(r.start.row..=r.end.row, r.start.col..=r.end.col);
        let mut out = Vec::with_capacity(pieces.iter().map(|p| p.block.cells.len()).sum());
        let mut pieces = pieces.into_iter().peekable();
        while let Some(first) = pieces.next() {
            let (band, start) = (first.band, out.len());
            out.extend(first.into_cells());
            while let Some(piece) = pieces.next_if(|p| p.band == band) {
                out.extend(piece.into_cells());
            }
            // Column by column so far; the bands are already in order.
            if let Some(added) = out.get_mut(start..) {
                added.sort_unstable_by_key(|(c, _)| *c);
            }
        }
        out
    }
    /// Rows strictly greater than or equal to `from` moved by `delta` (positive = down). Rows that
    /// would land before `from`... callers delete the vacated block first.
    pub fn shift_rows(&mut self, from: u32, delta: i64) {
        let moved = self.take_block(from..=u32::MAX, 0..=u32::MAX);
        self.put_rows(moved, |row| shifted(row, delta, gridcraft_core::MAX_ROWS));
    }
    pub fn shift_cols(&mut self, from: u32, delta: i64) {
        let moved = self.take_block(0..=u32::MAX, from..=u32::MAX);
        self.put_cols(moved, |col| shifted(col, delta, gridcraft_core::MAX_COLS));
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
        if rows {
            let r = RangeRef::new(CellRef::new(first, 0), CellRef::new(gridcraft_core::MAX_ROWS - 1, gridcraft_core::MAX_COLS - 1));
            let moved = self.take_block(r.start.row..=r.end.row, r.start.col..=r.end.col);
            self.put_rows(moved, map);
        } else {
            let moved = self.take_block(0..=u32::MAX, first..=u32::MAX);
            self.put_cols(moved, map);
        }
    }
    /// Shifts cells within rows `r0..=r1` and columns `>= from` horizontally (Insert/Delete Cells
    /// with shift right/left).
    pub fn shift_cols_in_rows(&mut self, r0: u32, r1: u32, from: u32, delta: i64) {
        let r = RangeRef::new(CellRef::new(r0, from), CellRef::new(r1, gridcraft_core::MAX_COLS - 1));
        let moved = self.take_block(r.start.row..=r.end.row, r.start.col..=r.end.col);
        self.put_cols(moved, |col| shifted(col, delta, gridcraft_core::MAX_COLS));
    }
    /// Shifts cells within columns `c0..=c1` and rows `>= from` vertically.
    pub fn shift_rows_in_cols(&mut self, c0: u32, c1: u32, from: u32, delta: i64) {
        let r = RangeRef::new(CellRef::new(from, c0), CellRef::new(gridcraft_core::MAX_ROWS - 1, c1));
        let moved = self.take_block(r.start.row..=r.end.row, r.start.col..=r.end.col);
        self.put_rows(moved, |row| shifted(row, delta, gridcraft_core::MAX_ROWS));
    }
    /// Removes the cells in `rows` x `cols` and returns them as pieces, by band and then column.
    /// Only copies bands and splits blocks that hold a cell in the region, so snapshots keep
    /// sharing the others.
    fn take_block(&mut self, rows: RangeInclusive<u32>, cols: RangeInclusive<u32>) -> Vec<Piece> {
        let (r0, r1, c0, c1) = (*rows.start(), *rows.end(), *cols.start(), *cols.end());
        let mut out = Vec::new();
        if r0 > r1 || c0 > c1 {
            return out;
        }
        let keys: Vec<u32> = self
            .bands
            .range(r0 / BAND..=r1 / BAND)
            .filter(|(key, band)| {
                let mask = row_mask(**key, r0, r1);
                band.span(c0, c1).iter().any(|(_, block)| block.mask & mask != 0)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            let Some(band) = self.bands.get_mut(&key) else { continue };
            let band = Arc::make_mut(band);
            band.take(key, row_mask(key, r0, r1), (c0, c1), &mut out);
            if band.cols.is_empty() {
                self.bands.remove(&key);
            }
        }
        self.len -= out.iter().map(|p| p.block.cells.len()).sum::<usize>();
        out
    }
    /// Stores a piece the way `set` stores each of its cells: a cell replaces what is there, and
    /// a blank cell clears its destination instead of being stored. A block with nothing at its
    /// destination and no blank cell goes in as it is.
    fn put_piece(&mut self, piece: Piece) {
        let occupied = self.bands.get(&piece.band).is_some_and(|band| band.block(piece.col).is_some());
        if occupied || piece.block.cells.iter().any(Cell::is_blank) {
            for (at, cell) in piece.into_cells() {
                self.set(at, cell);
            }
            return;
        }
        let band = Arc::make_mut(self.bands.entry(piece.band).or_default());
        if let Err(i) = band.find(piece.col) {
            self.len += piece.block.cells.len();
            band.cols.insert(i, (piece.col, piece.block));
        }
    }
    /// Puts each piece in the column `to` gives for its own; a piece given none is dropped.
    fn put_cols(&mut self, pieces: Vec<Piece>, to: impl Fn(u32) -> Option<u32>) {
        for piece in pieces {
            if let Some(col) = to(piece.col) {
                self.put_piece(Piece { col, ..piece });
            }
        }
    }
    /// Puts each cell of `pieces` in the row `to` gives for its own; a cell given none is dropped.
    fn put_rows(&mut self, pieces: Vec<Piece>, to: impl Fn(u32) -> Option<u32>) {
        for piece in regroup_rows(pieces, to) {
            self.put_piece(piece);
        }
    }
}

/// The cells of `pieces` moved to the rows `to` gives, cut into the blocks of their new bands.
/// `pieces` come by ascending band and `to` keeps rows in order, so each block fills top down.
fn regroup_rows(pieces: Vec<Piece>, to: impl Fn(u32) -> Option<u32>) -> impl Iterator<Item = Piece> {
    // Count first, so that each new block is allocated once, at its exact size.
    let mut out: BTreeMap<(u32, u32), (usize, Block)> = BTreeMap::new();
    for piece in &pieces {
        let base = piece.band * BAND;
        let mut rows = bits(piece.block.mask).filter_map(|bit| to(base + bit)).peekable();
        while let Some(row) = rows.next() {
            let key = row / BAND;
            let mut count = 1;
            while rows.next_if(|r| r / BAND == key).is_some() {
                count += 1;
            }
            out.entry((key, piece.col)).or_default().0 += count;
        }
    }
    for piece in pieces {
        let col = piece.col;
        let mut cells = piece.into_cells().filter_map(|(at, cell)| Some((to(at.row)?, cell))).peekable();
        while let Some(key) = cells.peek().map(|(row, _)| row / BAND) {
            let Some((count, block)) = out.get_mut(&(key, col)) else { break };
            block.cells.reserve_exact(count.saturating_sub(block.cells.len()));
            while let Some((row, cell)) = cells.next_if(|(row, _)| row / BAND == key) {
                block.insert(row % BAND, cell);
            }
        }
    }
    out.into_iter().map(|((band, col), (_, block))| Piece { band, col, block: Arc::new(block) })
}

/// Appends the positions of one band that differ: first those `a` stores that `b` lacks or holds
/// differently, then those only `b` stores, each row-major.
fn diff_band(key: u32, a: &Band, b: &Band, out: &mut Vec<CellRef>) {
    let base = key * BAND;
    let start = out.len();
    for (col, block) in &a.cols {
        let other = b.block(*col);
        if other.is_some_and(|o| Arc::ptr_eq(o, block)) {
            continue;
        }
        let changed = block.iter().filter(|&(bit, cell)| other.and_then(|o| o.get(bit)) != Some(cell));
        out.extend(changed.map(|(bit, _)| CellRef::new(base + bit, *col)));
    }
    if let Some(added) = out.get_mut(start..) {
        added.sort_unstable();
    }
    let start = out.len();
    for (col, block) in &b.cols {
        let missing = block.mask & !a.block(*col).map_or(0, |o| o.mask);
        out.extend(bits(missing).map(|bit| CellRef::new(base + bit, *col)));
    }
    if let Some(added) = out.get_mut(start..) {
        added.sort_unstable();
    }
}

/// The formula and value storage `cell` holds that `next`, the newer cell at its position, does
/// not share. Inline scalars have none.
fn retained_by_cell(cell: &Cell, next: Option<&Cell>) -> usize {
    use std::mem::size_of;

    let mut bytes = 0usize;
    if let Some(formula) = &cell.formula
        && !next.and_then(|c| c.formula.as_ref()).is_some_and(|f| Arc::ptr_eq(f, formula))
    {
        bytes = bytes.saturating_add(size_of::<crate::cell::Formula>() + formula.text.len());
        if let Some(expr) = &formula.expr {
            expr.walk(&mut |_| bytes = bytes.saturating_add(size_of::<gridcraft_formula::Expr>()));
        }
    }
    match &cell.value {
        gridcraft_core::Value::Text(text) if !next.and_then(|c| c.value.as_text()).is_some_and(|t| std::ptr::eq(t, text.as_ref())) => {
            bytes = bytes.saturating_add(text.len());
        }
        gridcraft_core::Value::Array(array)
            if !next.is_some_and(|c| matches!(&c.value, gridcraft_core::Value::Array(a) if Arc::ptr_eq(a, array))) =>
        {
            bytes = bytes.saturating_add(size_of::<gridcraft_core::Array>() + array.data.len().saturating_mul(size_of::<gridcraft_core::Value>()));
        }
        _ => {}
    }
    bytes
}

/// `at + delta` when it lies in `0..limit`.
fn shifted(at: u32, delta: i64, limit: u32) -> Option<u32> {
    let to = (at as i64).checked_add(delta)?;
    if (0..limit as i64).contains(&to) { Some(to as u32) } else { None }
}

// The saved form is the one of the earlier row-map store: `{"bands": {key: {"rows": {row: {col:
// cell}}}}, "len": n}`.

impl Serialize for CellStore {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct("CellStore", 2)?;
        out.serialize_field("bands", &SaveBands(&self.bands))?;
        out.serialize_field("len", &self.len)?;
        out.end()
    }
}

struct SaveBands<'a>(&'a BTreeMap<u32, Arc<Band>>);

impl Serialize for SaveBands<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(key, band)| (key, SaveBand { key: *key, band })))
    }
}

struct SaveBand<'a> {
    key: u32,
    band: &'a Band,
}

impl Serialize for SaveBand<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct("Band", 1)?;
        out.serialize_field("rows", &SaveRows(self))?;
        out.end()
    }
}

struct SaveRows<'a>(&'a SaveBand<'a>);

impl Serialize for SaveRows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let SaveBand { key, band } = *self.0;
        let rows = band.rows();
        let mut out = serializer.serialize_map(Some(rows.count_ones() as usize))?;
        for bit in bits(rows) {
            out.serialize_entry(&(key * BAND + bit), &SaveRow { band, bit })?;
        }
        out.end()
    }
}

struct SaveRow<'a> {
    band: &'a Band,
    bit: u32,
}

impl Serialize for SaveRow<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let cells = || self.band.cols.iter().filter_map(|(col, block)| Some((col, block.get(self.bit)?)));
        let mut out = serializer.serialize_map(Some(cells().count()))?;
        for (col, cell) in cells() {
            out.serialize_entry(col, cell)?;
        }
        out.end()
    }
}

#[derive(Deserialize)]
#[serde(rename = "CellStore")]
struct SavedStore {
    bands: BTreeMap<u32, SavedBand>,
    /// Required, and recounted.
    #[serde(rename = "len")]
    _len: usize,
}

#[derive(Deserialize)]
#[serde(rename = "Band")]
struct SavedBand {
    rows: BTreeMap<u32, BTreeMap<u32, Cell>>,
}

impl<'de> Deserialize<'de> for CellStore {
    /// Each cell goes where its row and column say, whatever band key the file put it under.
    /// Blank and off-grid cells are kept for [`CellStore::rebuild`] to deal with.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = SavedStore::deserialize(deserializer)?;
        let mut out = CellStore::new();
        for band in saved.bands.into_values() {
            for (row, cols) in band.rows {
                for (col, cell) in cols {
                    out.store(CellRef::new(row, col), cell);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gridcraft_core::{MAX_COLS, MAX_ROWS, Value};

    fn c(r: u32, col: u32) -> CellRef {
        CellRef::new(r, col)
    }

    #[test]
    fn set_get_remove() -> Result<(), Box<dyn std::error::Error>> {
        let mut s = CellStore::new();
        s.set(c(0, 0), Cell::value(1.0.into()));
        s.set(c(100, 5), Cell::value("x".into()));
        assert_eq!(s.len(), 2);
        assert_eq!(s.get(c(100, 5)).map(|x| x.value.clone()), Some(Value::from("x")));
        assert_eq!(s.used_range().ok_or("none")?.a1(), "A1:F101");
        s.set(c(0, 0), Cell::default());
        assert_eq!(s.len(), 1);
        assert!(s.remove(c(100, 5)).is_some());
        assert!(s.is_empty());
        assert!(s.used_range().is_none());
        Ok(())
    }

    #[test]
    fn cow_snapshots() -> Result<(), Box<dyn std::error::Error>> {
        let mut s = CellStore::new();
        for r in 0..1000 {
            s.set(c(r, 0), Cell::value((r as f64).into()));
        }
        let snap = s.clone();
        s.set(c(5, 0), Cell::value(99.0.into()));
        assert_eq!(snap.get(c(5, 0)).ok_or("none")?.value, Value::Number(5.0));
        assert_eq!(s.get(c(5, 0)).ok_or("none")?.value, Value::Number(99.0));
        Ok(())
    }

    #[test]
    fn diff_visits_changed_bands() {
        let mut s = CellStore::new();
        for r in 0..1000 {
            s.set(c(r, 0), Cell::value((r as f64).into()));
        }
        let snap = s.clone();
        assert!(s.diff(&snap).is_empty());
        s.set(c(5, 0), Cell::value(99.0.into()));
        s.set(c(700, 3), Cell::value("new".into()));
        s.remove(c(900, 0));
        assert_eq!(snap.diff(&s), [c(5, 0), c(700, 3), c(900, 0)]);
    }

    #[test]
    fn range_iteration_order() -> Result<(), Box<dyn std::error::Error>> {
        let mut s = CellStore::new();
        s.set(c(70, 2), Cell::value(3.0.into()));
        s.set(c(1, 1), Cell::value(1.0.into()));
        s.set(c(1, 3), Cell::value(2.0.into()));
        s.set(c(500, 0), Cell::value(4.0.into()));
        let v: Vec<f64> =
            s.iter_range(RangeRef::parse("A1:D100").ok_or("none")?).map(|(_, x)| x.value.as_f64()).collect::<Option<_>>().ok_or("none")?;
        assert_eq!(v, [1.0, 2.0, 3.0]);
        Ok(())
    }

    #[test]
    fn shifting() {
        let mut s = CellStore::new();
        s.set(c(2, 0), Cell::value(1.0.into()));
        s.set(c(5, 0), Cell::value(2.0.into()));
        s.shift_rows(3, 2);
        assert!(s.get(c(7, 0)).is_some());
        assert!(s.get(c(2, 0)).is_some());
        s.shift_cols(0, 1);
        assert!(s.get(c(7, 1)).is_some());
    }

    /// The per-cell algorithms the shifts used before they moved whole rows (#3575), kept as the
    /// reference the structural versions must match cell for cell.
    mod per_cell {
        use super::*;

        fn reset(s: &mut CellStore, moved: Vec<(CellRef, Cell)>, to: impl Fn(CellRef) -> Option<CellRef>) {
            for (at, cell) in moved {
                if let Some(at) = to(at) {
                    s.set(at, cell);
                }
            }
        }
        fn row_by(delta: i64) -> impl Fn(CellRef) -> Option<CellRef> {
            move |at| {
                let r = at.row as i64 + delta;
                (0..MAX_ROWS as i64).contains(&r).then(|| CellRef::new(r as u32, at.col))
            }
        }
        fn col_by(delta: i64) -> impl Fn(CellRef) -> Option<CellRef> {
            move |at| {
                let c = at.col as i64 + delta;
                (0..MAX_COLS as i64).contains(&c).then(|| CellRef::new(at.row, c as u32))
            }
        }
        pub fn take_range(s: &mut CellStore, r: RangeRef) -> Vec<(CellRef, Cell)> {
            let keys: Vec<CellRef> = s.iter_range(r).map(|(c, _)| c).collect();
            keys.into_iter().filter_map(|c| s.remove(c).map(|cell| (c, cell))).collect()
        }
        pub fn shift_rows(s: &mut CellStore, from: u32, delta: i64) {
            let keys: Vec<CellRef> = s.iter().filter(|(c, _)| c.row >= from).map(|(c, _)| c).collect();
            let moved = keys.into_iter().filter_map(|c| s.remove(c).map(|cell| (c, cell))).collect();
            reset(s, moved, row_by(delta));
        }
        pub fn shift_cols(s: &mut CellStore, from: u32, delta: i64) {
            let keys: Vec<CellRef> = s.iter().filter(|(c, _)| c.col >= from).map(|(c, _)| c).collect();
            let moved = keys.into_iter().filter_map(|c| s.remove(c).map(|cell| (c, cell))).collect();
            reset(s, moved, col_by(delta));
        }
        pub fn shift_cols_in_rows(s: &mut CellStore, r0: u32, r1: u32, from: u32, delta: i64) {
            let moved = take_range(s, RangeRef::new(CellRef::new(r0, from), CellRef::new(r1, MAX_COLS - 1)));
            reset(s, moved, col_by(delta));
        }
        pub fn shift_rows_in_cols(s: &mut CellStore, c0: u32, c1: u32, from: u32, delta: i64) {
            let moved = take_range(s, RangeRef::new(CellRef::new(from, c0), CellRef::new(MAX_ROWS - 1, c1)));
            reset(s, moved, row_by(delta));
        }
    }

    struct Lcg(u64);
    impl Lcg {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n.max(1)
        }
        fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
            xs[self.below(xs.len() as u64) as usize]
        }
    }

    /// A position near a band edge, the sheet edge, or anywhere below `max`.
    fn coord(rng: &mut Lcg, max: u32, edges: &[u32]) -> u32 {
        match rng.below(3) {
            0 => rng.pick(edges).min(max - 1),
            1 => max - 1 - rng.below(70.min(max as u64)) as u32,
            _ => rng.below(max as u64) as u32,
        }
    }

    /// Random store with values, styled-only cells, a few cells off the grid, and blank cells left
    /// behind by `get_mut` (which `set` never stores, but the old shifts dropped and let clear
    /// their destination).
    fn random_store(rng: &mut Lcg, max_r: u32, max_c: u32) -> CellStore {
        let row_edges = [0, 1, 62, 63, 64, 65, 127, 128, 129, 191, 192, MAX_ROWS - 64, MAX_ROWS - 1];
        let col_edges = [0, 1, 2, 63, 64, 65, MAX_COLS - 2, MAX_COLS - 1];
        let mut s = CellStore::new();
        for _ in 0..rng.below(300) {
            let mut at = CellRef::new(coord(rng, max_r, &row_edges), coord(rng, max_c, &col_edges));
            // Now and then a cell outside the grid (`set` does not check): the shifts must treat
            // it as the old code did.
            match rng.below(60) {
                0 => at.row = MAX_ROWS + rng.below(3) as u32,
                1 => at.col = MAX_COLS + rng.below(3) as u32,
                _ => {}
            }
            let cell = match rng.below(5) {
                0 => Cell { style: crate::style::StyleId(1 + rng.below(3) as u32), ..Cell::default() },
                1 => Cell::value(Value::from("t")),
                _ => Cell::value(Value::Number(rng.below(1000) as f64)),
            };
            s.set(at, cell);
            if rng.below(8) == 0
                && let Some(cell) = s.get_mut(at)
            {
                *cell = Cell::default();
            }
        }
        s
    }

    fn assert_same(new: &CellStore, old: &CellStore, base: &CellStore, base_copy: &CellStore, what: &str) {
        assert_eq!(new, old, "{what}");
        assert_eq!(new.len(), new.iter().count(), "{what}: len");
        assert!(new.iter().map(|(c, x)| (c, x.clone())).eq(old.iter().map(|(c, x)| (c, x.clone()))), "{what}: iteration");
        assert_sound(new, what);
        // Copy-on-write: every band the old code left shared with the snapshot stays shared.
        for (k, b) in &base.bands {
            if old.bands.get(k).is_some_and(|o| Arc::ptr_eq(o, b)) {
                assert!(new.bands.get(k).is_some_and(|n| Arc::ptr_eq(n, b)), "{what}: band {k} copied");
            }
        }
        assert_eq!(base, base_copy, "{what}: snapshot changed");
    }

    #[test]
    fn structural_shifts_match_per_cell_shifts() {
        let mut rng = Lcg(3575);
        let deltas = [0i64, 1, -1, 2, -2, 63, -63, 64, -64, 65, -65, 128, -128, 1000, -1000, MAX_ROWS as i64, -(MAX_ROWS as i64)];
        let row_edges = [0, 1, 63, 64, 65, 127, 128, MAX_ROWS - 1, MAX_ROWS];
        let col_edges = [0, 1, 63, 64, 65, MAX_COLS - 1, MAX_COLS];
        for trial in 0..3000 {
            let max_r = [200, 5000, MAX_ROWS][trial % 3];
            let max_c = [30, MAX_COLS][trial / 3 % 2];
            let mut base = random_store(&mut rng, max_r, max_c);
            for step in 0..4 {
                let snapshot = base.clone();
                let (mut new, mut old) = (base.clone(), base.clone());
                let delta = if rng.below(2) == 0 { rng.pick(&deltas) } else { rng.below(301) as i64 - 150 };
                let row = if rng.below(2) == 0 { rng.pick(&row_edges) } else { rng.below(max_r as u64 + 1) as u32 };
                let col = if rng.below(2) == 0 { rng.pick(&col_edges) } else { rng.below(max_c as u64 + 1) as u32 };
                let (row2, col2) = (rng.below(max_r as u64 + 1) as u32, rng.below(max_c as u64 + 1) as u32);
                let op = rng.below(5);
                match op {
                    0 => {
                        new.shift_rows(row, delta);
                        per_cell::shift_rows(&mut old, row, delta);
                    }
                    1 => {
                        new.shift_cols(col, delta);
                        per_cell::shift_cols(&mut old, col, delta);
                    }
                    2 => {
                        new.shift_cols_in_rows(row, row2, col, delta);
                        per_cell::shift_cols_in_rows(&mut old, row, row2, col, delta);
                    }
                    3 => {
                        new.shift_rows_in_cols(col, col2, row, delta);
                        per_cell::shift_rows_in_cols(&mut old, col, col2, row, delta);
                    }
                    _ => {
                        let r = RangeRef::new(CellRef::new(row, col), CellRef::new(row2, col2));
                        assert_eq!(new.take_range(r), per_cell::take_range(&mut old, r), "trial {trial} step {step}: taken cells");
                    }
                }
                let what = format!("trial {trial} step {step} op {op} row {row}..{row2} col {col}..{col2} delta {delta}");
                assert_same(&new, &old, &base, &snapshot, &what);
                base = new;
            }
        }
    }

    #[test]
    fn off_grid_cells_right_of_a_block_stay_put() {
        let mut s = CellStore::new();
        for col in [0, 5, MAX_COLS - 1, MAX_COLS + 1] {
            s.set(c(3, col), Cell::value((col as f64).into()));
        }
        let mut old = s.clone();
        s.shift_cols_in_rows(3, 3, 0, 1);
        per_cell::shift_cols_in_rows(&mut old, 3, 3, 0, 1);
        assert_eq!(s, old);
        assert_eq!(s.get(c(3, MAX_COLS + 1)).map(|x| x.value.clone()), Some(Value::Number((MAX_COLS + 1) as f64)));
        let r = RangeRef::rows(3, 3);
        assert_eq!(s.take_range(r), per_cell::take_range(&mut old, r));
        assert_eq!(s, old);
    }

    #[test]
    fn moved_blank_cell_clears_its_destination() {
        let mut s = CellStore::new();
        s.set(c(3, 0), Cell::value(1.0.into()));
        s.set(c(5, 0), Cell::value(2.0.into()));
        s.set(c(5, 1), Cell::value(3.0.into()));
        if let Some(cell) = s.get_mut(c(5, 0)) {
            *cell = Cell::default();
        }
        s.shift_rows(5, -2);
        assert!(s.get(c(3, 0)).is_none());
        assert_eq!(s.get(c(3, 1)).map(|x| x.value.clone()), Some(Value::Number(3.0)));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn shifting_keeps_untouched_bands_shared() {
        let mut s = CellStore::new();
        for r in 0..256 {
            s.set(c(r, 0), Cell::value((r as f64).into()));
        }
        s.set(c(200, 5), Cell::value("x".into()));
        let snap = s.clone();
        s.shift_rows(130, 1);
        assert!(Arc::ptr_eq(&s.bands[&0], &snap.bands[&0]));
        assert!(Arc::ptr_eq(&s.bands[&1], &snap.bands[&1]));
        s.shift_cols(5, 1);
        assert!(Arc::ptr_eq(&s.bands[&0], &snap.bands[&0]));
        assert_eq!(s.get(c(201, 6)).map(|x| x.value.clone()), Some(Value::from("x")));
    }

    /// Bands and blocks are never empty, columns are ascending, and the count is right.
    fn assert_sound(s: &CellStore, what: &str) {
        let mut cells = 0;
        for band in s.bands.values() {
            assert!(!band.cols.is_empty(), "{what}: empty band");
            assert!(band.cols.windows(2).all(|w| w[0].0 < w[1].0), "{what}: column order");
            for (_, block) in &band.cols {
                assert!(block.mask != 0, "{what}: empty block");
                assert_eq!(block.cells.len(), block.mask.count_ones() as usize, "{what}: mask");
                cells += block.cells.len();
            }
        }
        assert_eq!(s.len(), cells, "{what}: len");
    }

    /// The block store and the store it replaced, driven by the same calls.
    #[derive(Clone, Default)]
    struct Pair {
        new: CellStore,
        old: old::CellStore,
    }

    /// Coordinates a random test draws from: the sheet corner it works in.
    #[derive(Clone, Copy)]
    struct Area {
        rows: u32,
        cols: u32,
    }

    impl Area {
        fn row(self, rng: &mut Lcg) -> u32 {
            let edges = [0, 1, 62, 63, 64, 65, 127, 128, 129, 191, 192, MAX_ROWS - 64, MAX_ROWS - 1];
            match rng.below(40) {
                0 => rng.pick(&[MAX_ROWS, MAX_ROWS + 1, MAX_ROWS + 64, u32::MAX - 300]),
                _ => coord(rng, self.rows, &edges),
            }
        }
        fn col(self, rng: &mut Lcg) -> u32 {
            let edges = [0, 1, 2, 63, 64, 65, MAX_COLS - 2, MAX_COLS - 1];
            match rng.below(40) {
                0 => rng.pick(&[MAX_COLS, MAX_COLS + 1, u32::MAX]),
                _ => coord(rng, self.cols, &edges),
            }
        }
        fn at(self, rng: &mut Lcg) -> CellRef {
            CellRef::new(self.row(rng), self.col(rng))
        }
        /// A position that usually holds a cell.
        fn stored(self, rng: &mut Lcg, s: &CellStore) -> CellRef {
            if rng.below(4) == 0 || s.is_empty() {
                return self.at(rng);
            }
            s.iter().nth(rng.below(s.len() as u64) as usize).map_or_else(|| self.at(rng), |(c, _)| c)
        }
        fn range(self, rng: &mut Lcg) -> RangeRef {
            RangeRef::new(self.at(rng), self.at(rng))
        }
    }

    fn random_cell(rng: &mut Lcg) -> Cell {
        match rng.below(8) {
            0 => Cell { style: crate::style::StyleId(1 + rng.below(3) as u32), ..Cell::default() },
            1 => Cell::value(Value::from("t")),
            2 => Cell::formula(crate::cell::Formula::new("=A1+1")),
            3 => Cell::default(),
            _ => Cell::value(Value::Number(rng.below(1000) as f64)),
        }
    }

    fn delta(rng: &mut Lcg) -> i64 {
        let edges = [0i64, 1, -1, 2, -2, 63, -63, 64, -64, 65, -65, 128, -128, 1000, -1000, MAX_ROWS as i64, -(MAX_ROWS as i64)];
        if rng.below(2) == 0 { rng.pick(&edges) } else { rng.below(301) as i64 - 150 }
    }

    /// One to three ascending, disjoint `(first, count)` spans.
    fn spans(rng: &mut Lcg, mut at: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for _ in 0..=rng.below(3) {
            let count = rng.below(70) as u32;
            out.push((at, count));
            at = at.saturating_add(count).saturating_add(1 + rng.below(70) as u32);
        }
        out
    }

    /// Cell calls: writes, mutable access and removal, hits and misses.
    fn edit(p: &mut Pair, rng: &mut Lcg, area: Area) -> String {
        let at = area.stored(rng, &p.new);
        match rng.below(6) {
            0 => {
                let cell = random_cell(rng);
                p.new.set(at, cell.clone());
                p.old.set(at, cell);
            }
            1 => {
                // A column run: dense blocks, and contiguous values to walk.
                let at = area.at(rng);
                for r in at.row..at.row.saturating_add(1 + rng.below(150) as u32) {
                    let cell = Cell::value(Value::Number(f64::from(r % 97)));
                    p.new.set(CellRef::new(r, at.col), cell.clone());
                    p.old.set(CellRef::new(r, at.col), cell);
                }
            }
            2 => {
                // `get_mut` can leave a blank cell behind, which `set` never stores.
                let cell = if rng.below(2) == 0 { Cell::default() } else { random_cell(rng) };
                let (a, b) = (p.new.get_mut(at), p.old.get_mut(at));
                assert_eq!(a, b, "get_mut {at:?}");
                if let (Some(a), Some(b)) = (a, b) {
                    *a = cell.clone();
                    *b = cell;
                }
            }
            3 => assert_eq!(p.new.remove(at), p.old.remove(at), "remove {at:?}"),
            4 => {
                for r in at.row..at.row.saturating_add(1 + rng.below(3) as u32) {
                    for c in at.col..at.col.saturating_add(1 + rng.below(8) as u32) {
                        let cell = random_cell(rng);
                        p.new.set(CellRef::new(r, c), cell.clone());
                        p.old.set(CellRef::new(r, c), cell);
                    }
                }
            }
            _ => assert_eq!(p.new.rebuild(), p.old.rebuild(), "rebuild"),
        }
        format!("edit at {at:?}")
    }

    /// Block moves: every shift and delete, and `take_range`.
    fn move_cells(p: &mut Pair, rng: &mut Lcg, area: Area) -> String {
        let (from, to, by) = (area.stored(rng, &p.new), area.at(rng), delta(rng));
        let op = rng.below(7);
        match op {
            0 => {
                p.new.shift_rows(from.row, by);
                p.old.shift_rows(from.row, by);
            }
            1 => {
                p.new.shift_cols(from.col, by);
                p.old.shift_cols(from.col, by);
            }
            2 => {
                p.new.shift_cols_in_rows(from.row, to.row, from.col, by);
                p.old.shift_cols_in_rows(from.row, to.row, from.col, by);
            }
            3 => {
                p.new.shift_rows_in_cols(from.col, to.col, from.row, by);
                p.old.shift_rows_in_cols(from.col, to.col, from.row, by);
            }
            4 => {
                let spans = spans(rng, from.row);
                p.new.delete_rows(&spans);
                p.old.delete_rows(&spans);
            }
            5 => {
                let spans = spans(rng, from.col);
                p.new.delete_cols(&spans);
                p.old.delete_cols(&spans);
            }
            _ => {
                let r = RangeRef::new(from, to);
                assert_eq!(p.new.take_range(r), p.old.take_range(r), "take_range {r:?}");
            }
        }
        format!("move {op} from {from:?} to {to:?} by {by}")
    }

    fn owned<'a>(cells: impl Iterator<Item = (CellRef, &'a Cell)>) -> Vec<(CellRef, Cell)> {
        cells.map(|(c, x)| (c, x.clone())).collect()
    }

    /// Every read gives the same answer from both stores.
    fn assert_reads_match(p: &Pair, rng: &mut Lcg, area: Area, what: &str) {
        assert_sound(&p.new, what);
        assert_eq!((p.new.len(), p.new.is_empty()), (p.old.len(), p.old.is_empty()), "{what}: len");
        assert_eq!(owned(p.new.iter()), owned(p.old.iter()), "{what}: iter");
        assert_eq!(p.new.used_range(), p.old.used_range(), "{what}: used_range");
        for _ in 0..4 {
            let at = area.stored(rng, &p.new);
            assert_eq!(p.new.get(at), p.old.get(at), "{what}: get {at:?}");
            assert_eq!(p.new.has(at), p.old.has(at), "{what}: has {at:?}");
            let r = if rng.below(3) == 0 { RangeRef::new(CellRef::new(0, at.col), CellRef::new(u32::MAX, at.col)) } else { area.range(rng) };
            assert_eq!(owned(p.new.iter_range(r)), owned(p.old.iter_range(r)), "{what}: iter_range {r:?}");
            let (c0, c1) = (r.start.col, r.end.col);
            assert!(p.new.row(at.row, c0, c1).eq(p.old.row(at.row, c0, c1)), "{what}: row {} {c0}..={c1}", at.row);
            let cap = if rng.below(2) == 0 { MAX_ROWS - 1 } else { at.row.saturating_add(rng.below(200) as u32) };
            assert_eq!(p.new.contiguous_value_run(at, cap), p.old.contiguous_value_run(at, cap), "{what}: run {at:?} to {cap}");
        }
    }

    fn json<T: Serialize>(store: &T) -> String {
        serde_json::to_string(store).unwrap_or_default()
    }

    /// The saved text is the same, and each store reads what the other wrote.
    fn assert_saved_match(p: &Pair, what: &str) {
        let (new, old) = (json(&p.new), json(&p.old));
        assert_eq!(new, old, "{what}: saved form");
        assert_eq!(serde_json::from_str::<CellStore>(&old).ok().as_ref(), Some(&p.new), "{what}: reading the old form");
        assert_eq!(serde_json::from_str::<old::CellStore>(&new).ok().as_ref(), Some(&p.old), "{what}: old reading the new form");
    }

    #[test]
    fn block_store_matches_the_row_map_store() {
        let mut rng = Lcg(64);
        let mut restored = 0;
        for trial in 0..1200 {
            let area = Area { rows: [200, 500, MAX_ROWS][trial % 3], cols: [6, 90, MAX_COLS][trial / 3 % 3] };
            let mut pair = Pair::default();
            // Snapshots with what they held when taken.
            let mut snapshots: Vec<(Pair, String)> = Vec::new();
            for step in 0..40 {
                if rng.below(6) == 0 {
                    if snapshots.len() == 3 {
                        snapshots.remove(0);
                    }
                    snapshots.push((pair.clone(), json(&pair.new)));
                }
                // Undo goes back to a snapshot and keeps the state it left for a redo; edits go on
                // from either.
                let undone = if rng.below(6) == 0 { snapshots.last_mut() } else { None };
                let did = if let Some((snap, saved)) = undone {
                    std::mem::swap(&mut pair, snap);
                    *saved = json(&snap.new);
                    restored += 1;
                    "undo or redo".to_string()
                } else if step < 8 || rng.below(3) != 0 {
                    edit(&mut pair, &mut rng, area)
                } else {
                    move_cells(&mut pair, &mut rng, area)
                };
                let what = format!("trial {trial} step {step}: {did}");
                assert_reads_match(&pair, &mut rng, area, &what);
                assert_eq!(json(&pair.new), json(&pair.old), "{what}: saved form");
                if step % 8 == 7 {
                    assert_saved_match(&pair, &what);
                }
                for (snap, saved) in &snapshots {
                    assert_eq!(pair.new.diff(&snap.new), pair.old.diff(&snap.old), "{what}: diff");
                    assert_eq!(snap.new.diff(&pair.new), snap.old.diff(&pair.old), "{what}: reverse diff");
                    if step % 8 == 7 {
                        assert_eq!(&json(&snap.new), saved, "{what}: snapshot changed");
                    }
                }
            }
        }
        assert!(restored > 1000, "{restored}");
    }

    /// Four columns over three bands, with their blocks' addresses.
    fn four_columns() -> CellStore {
        let mut s = CellStore::new();
        for r in 0..192 {
            for col in 0..4 {
                s.set(c(r, col), Cell::value((r as f64).into()));
            }
        }
        s
    }

    fn shares(s: &CellStore, other: &CellStore, key: u32, col: u32, other_col: u32) -> bool {
        match (s.bands.get(&key).and_then(|b| b.block(col)), other.bands.get(&key).and_then(|b| b.block(other_col))) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    #[test]
    fn editing_a_column_keeps_every_other_block_shared() {
        let snap = four_columns();
        let edits: [fn(&mut CellStore); 3] = [
            |s| s.set(c(70, 2), Cell::value(99.0.into())),
            |s| {
                if let Some(cell) = s.get_mut(c(70, 2)) {
                    cell.value = 99.0.into();
                }
            },
            |s| {
                s.remove(c(70, 2));
            },
        ];
        for edit in edits {
            let mut s = snap.clone();
            edit(&mut s);
            assert!(Arc::ptr_eq(&s.bands[&0], &snap.bands[&0]));
            assert!(Arc::ptr_eq(&s.bands[&2], &snap.bands[&2]));
            for col in [0, 1, 3] {
                assert!(shares(&s, &snap, 1, col, col), "column {col} copied");
            }
            assert!(!shares(&s, &snap, 1, 2, 2));
            assert_eq!(snap.get(c(70, 2)).map(|x| x.value.clone()), Some(Value::Number(70.0)));
        }
    }

    #[test]
    fn misses_copy_nothing() {
        let mut snap = four_columns();
        snap.set(c(300, 0), Cell::value(1.0.into()));
        let mut s = snap.clone();
        // No band, no block in the band, and no cell in the block.
        for at in [c(1000, 0), c(70, 9), c(301, 0)] {
            assert!(s.get_mut(at).is_none());
            assert!(s.remove(at).is_none());
            s.set(at, Cell::default());
        }
        s.shift_rows(1000, 1);
        s.shift_cols(9, 1);
        assert!(s.take_range(RangeRef::new(c(301, 0), c(350, 9))).is_empty());
        for (key, band) in &snap.bands {
            assert!(s.bands.get(key).is_some_and(|b| Arc::ptr_eq(b, band)), "band {key} copied");
        }
    }

    #[test]
    fn moving_columns_keeps_their_blocks() {
        let snap = four_columns();
        let mut s = snap.clone();
        s.shift_cols(1, 2);
        for key in 0..3 {
            assert!(shares(&s, &snap, key, 0, 0));
            for col in 1..4 {
                assert!(shares(&s, &snap, key, col + 2, col), "band {key} column {col} copied");
            }
        }
        s.delete_cols(&[(1, 2)]);
        assert_eq!(s, snap);
        for key in 0..3 {
            for col in 0..4 {
                assert!(shares(&s, &snap, key, col, col), "band {key} column {col} copied");
            }
        }
    }

    #[test]
    fn moved_rows_fill_blocks_of_the_exact_size() {
        let mut s = four_columns();
        s.shift_rows(0, 10);
        for band in s.bands.values() {
            for (_, block) in &band.cols {
                assert_eq!(block.cells.capacity(), block.cells.len());
            }
        }
    }

    #[test]
    fn saved_cells_go_where_their_rows_say() -> Result<(), Box<dyn std::error::Error>> {
        let cell = json(&Cell::value(1.0.into()));
        let blank = json(&Cell::default());
        let text = format!(
            r#"{{"bands":{{"9":{{"rows":{{"3":{{"0":{cell},"1":{blank}}}}}}},"0":{{"rows":{{"200":{{"2":{cell}}},"{MAX_ROWS}":{{"0":{cell}}}}}}}}},"len":77}}"#
        );
        let mut s: CellStore = serde_json::from_str(&text)?;
        assert_sound(&s, "read");
        assert_eq!(s.len(), 4);
        assert_eq!(s.bands.keys().copied().collect::<Vec<_>>(), [0, 3, MAX_ROWS / BAND]);
        assert_eq!(s.rebuild(), 1);
        assert_eq!(s.iter().map(|(at, _)| at).collect::<Vec<_>>(), [c(3, 0), c(200, 2)]);
        assert!(serde_json::from_str::<CellStore>(r#"{"bands":{}}"#).is_err(), "len is still required");
        Ok(())
    }

    #[test]
    fn retained_bytes_count_only_unshared_bands_and_blocks() {
        use std::mem::size_of;

        let older = four_columns();
        let mut newer = older.clone();
        assert_eq!(older.retained_bytes_against(&newer), 0);
        newer.set(c(70, 2), Cell::value(99.0.into()));
        let capacity = older.bands[&1].block(2).map_or(0, |b| b.cells.capacity());
        let band = size_of::<Band>() + 4 * size_of::<(u32, Arc<Block>)>();
        let block = 2 * size_of::<usize>() + size_of::<Block>() + capacity * size_of::<Cell>();
        assert_eq!(older.retained_bytes_against(&newer), band + block);
    }
}
