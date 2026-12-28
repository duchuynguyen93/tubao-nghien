mod common;

use std::sync::atomic::AtomicBool;

use common::{Rng, hide_rows};
use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_engine::display::stats;
use gridcraft_model::{Cell, Sheet, StyleId};
use tubao_nghien_core::stats::compute;

fn random_value(rng: &mut Rng) -> Value {
    match rng.below(5) {
        0 => Value::Text("chữ".into()),
        1 => Value::Bool(true),
        2 => Value::Empty,
        _ => Value::Number(rng.below(100_000) as f64 / 7.0),
    }
}

#[test]
fn matches_the_engine_on_random_sheets() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let cancel = AtomicBool::new(false);
    for case in 0..400 {
        let mut s = Sheet::new("S");
        for _ in 0..rng.below(150) {
            let at = CellRef::new(rng.below(40) as u32, rng.below(8) as u32);
            match rng.below(6) {
                0 => {
                    s.spill.insert(at, random_value(&mut rng));
                }
                // A styled blank cell over a spilled value.
                1 => {
                    s.spill.insert(at, Value::Number(1.0));
                    s.cells.set(at, Cell { style: StyleId(1), ..Default::default() });
                }
                _ => s.set_value(at, random_value(&mut rng)),
            }
        }
        for _ in 0..rng.below(3) {
            let r = rng.below(40) as u32;
            hide_rows(&mut s, r..r + rng.below(6) as u32);
        }
        let corner = |rng: &mut Rng| CellRef::new(rng.below(50) as u32, rng.below(10) as u32);
        let mut ranges: Vec<RangeRef> = (0..rng.below(5)).map(|_| RangeRef::new(corner(&mut rng), corner(&mut rng))).collect();
        if case % 10 == 0 {
            ranges.push(RangeRef::all());
        }
        // The engine leaves out a spilled value under a blank formatted cell; store it there.
        let mut plain = s.clone();
        for (&at, value) in &s.spill {
            if s.cells.get(at).is_some_and(|c| c.value.is_empty()) {
                plain.set_value(at, value.clone());
            }
        }
        let want = stats(&plain, &ranges);
        let got = compute(&s, &ranges, &cancel).unwrap();
        assert_eq!((got.count, got.numeric), (want.count, want.numeric), "case {case} {ranges:?}");
        // Added in another order, so not to the last bit.
        assert!((got.sum - want.sum).abs() < 1e-6, "case {case}: {} {}", got.sum, want.sum);
        assert_eq!(got.average.is_some(), want.average.is_some());
        assert!((got.average.unwrap_or(0.0) - want.average.unwrap_or(0.0)).abs() < 1e-6, "case {case}");
    }
}

#[test]
fn stops_when_cancelled() {
    let mut s = Sheet::new("S");
    s.set_value(CellRef::new(0, 0), Value::Number(1.0));
    assert_eq!(compute(&s, &[RangeRef::all()], &AtomicBool::new(true)), None);
    assert_eq!(compute(&Sheet::new("S"), &[RangeRef::all()], &AtomicBool::new(true)), None);
}
