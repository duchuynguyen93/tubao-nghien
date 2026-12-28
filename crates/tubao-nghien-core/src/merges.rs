//! Looking merged areas up without walking all of them.

use gridcraft_core::{CellRef, RangeRef};

/// Merges at least this tall are kept apart, so that one whole-column merge doesn't make every
/// lookup scan everything above it.
const TALL: u32 = 256;

#[derive(Default)]
pub struct MergeIndex {
    /// Sorted by first row.
    short: Vec<RangeRef>,
    tall: Vec<RangeRef>,
}

impl MergeIndex {
    pub fn new(merges: &[RangeRef]) -> MergeIndex {
        let (tall, mut short): (Vec<_>, Vec<_>) = merges.iter().copied().partition(|m| m.height() >= TALL);
        short.sort_by_key(|m| (m.start.row, m.start.col));
        MergeIndex { short, tall }
    }

    /// The merges that intersect `range`, in no particular order.
    pub fn intersecting(&self, range: RangeRef) -> impl Iterator<Item = RangeRef> + '_ {
        let from = self.short.partition_point(|m| m.start.row < range.start.row.saturating_sub(TALL - 1));
        let to = self.short.partition_point(|m| m.start.row <= range.end.row);
        let short = self.short.get(from..to).unwrap_or_default();
        short.iter().chain(&self.tall).copied().filter(move |m| m.intersects(&range))
    }

    /// The merged area holding `cell`.
    pub fn at(&self, cell: CellRef) -> Option<RangeRef> {
        self.intersecting(RangeRef::cell(cell)).next()
    }

    /// `range` grown until every merge it touches is inside it. Whole rows and columns stay as
    /// they are.
    pub fn expand(&self, range: RangeRef) -> RangeRef {
        if range.is_full_cols() || range.is_full_rows() {
            return range;
        }
        let mut current = range;
        loop {
            let grown = self.intersecting(current).fold(current, |a, m| a.union(&m));
            if grown == current {
                return current;
            }
            current = grown;
        }
    }
}
