//! Count, sum and average of a selection, cancellable so a large one never stalls the window.

use std::sync::atomic::{AtomicBool, Ordering};

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_model::Sheet;

/// Cells walked between two looks at the cancel flag.
const CHECK_EVERY: u32 = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Non-empty cells.
    pub count: u64,
    pub numeric: u64,
    pub sum: f64,
    pub average: Option<f64>,
}

struct Tally<'a> {
    sheet: &'a Sheet,
    cancel: &'a AtomicBool,
    stats: Stats,
    walked: u32,
}

impl Tally<'_> {
    /// False once cancelled.
    fn step(&mut self) -> bool {
        let check = self.walked.is_multiple_of(CHECK_EVERY);
        self.walked = self.walked.wrapping_add(1);
        !(check && self.cancel.load(Ordering::Relaxed))
    }

    fn add(&mut self, at: CellRef, value: &Value, earlier: &[RangeRef]) {
        if value.is_empty() || earlier.iter().any(|r| r.contains(at)) || self.sheet.is_row_hidden(at.row) {
            return;
        }
        self.stats.count += 1;
        if let Value::Number(n) = value {
            self.stats.numeric += 1;
            self.stats.sum += n;
        }
    }
}

/// Matches `gridcraft_engine::display::stats`, except that the engine leaves out spilled values in
/// cells that are formatted. `None` when cancelled.
pub fn compute(sheet: &Sheet, ranges: &[RangeRef], cancel: &AtomicBool) -> Option<Stats> {
    let mut tally = Tally { sheet, cancel, stats: Stats::default(), walked: 0 };
    let used = sheet.used_range();
    let clipped: Vec<RangeRef> = used.map(|u| ranges.iter().filter_map(|r| r.intersection(&u)).collect()).unwrap_or_default();
    for (i, &range) in clipped.iter().enumerate() {
        let earlier = clipped.get(..i).unwrap_or_default();
        for (at, cell) in sheet.cells.iter_range(range) {
            if !tally.step() {
                return None;
            }
            tally.add(at, &cell.value, earlier);
        }
        for (&at, value) in sheet.spill.range(range.start..=range.end) {
            if !tally.step() {
                return None;
            }
            // A cell that is only formatted still shows the spilled value, as `Sheet::value` says.
            let covered = sheet.cells.get(at).is_some_and(|c| !c.value.is_empty() || c.formula.is_some());
            if range.contains(at) && !covered {
                tally.add(at, value, earlier);
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut stats = tally.stats;
    stats.average = (stats.numeric > 0).then_some(stats.sum / stats.numeric as f64);
    Some(stats)
}
