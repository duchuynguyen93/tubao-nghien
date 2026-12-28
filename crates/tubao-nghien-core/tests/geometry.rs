mod common;

use std::sync::Arc;

use common::{Rng, at, hide_cols, hide_rows, row_height, view, workbook};
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_model::{LineIndex, Sheet, Workbook};
use tubao_nghien_core::geometry::{Hit, Pane, SheetLines, Viewport, line_size, prev_visible};
use tubao_nghien_core::merges::MergeIndex;

#[test]
fn the_last_row_is_placed_exactly() {
    let wb = workbook(|s| {
        hide_rows(s, 1000..101_000);
        row_height(s, 5, 35.0);
        row_height(s, 500_000, 7.5);
        s.zoom = 137;
    });
    let last = CellRef::new(MAX_ROWS - 1, 0);
    let first = view(&wb, 800.0, 600.0, (0.0, 0.0));
    let there = view(&wb, 800.0, 600.0, first.reveal(last));
    let rows = &there.panes()[0].rows;
    let line = rows.last().unwrap();
    assert_eq!(line.index, MAX_ROWS - 1);
    assert!((f64::from(line.end) - 600.0).abs() < 0.01, "bottom edge {}", line.end);
    // Against a position worked out by hand.
    let zoom = 1.37;
    let row = rows[rows.len() - 3];
    let start = f64::from(row.index) * 20.0 + 15.0 - 100_000.0 * 20.0 - 12.5;
    let want = there.header_h + start * zoom - there.scroll.1;
    assert!((f64::from(row.start) - want).abs() < 0.01, "{} against {want}", row.start);
}

#[test]
fn a_long_hidden_run_is_stepped_over() {
    let wb = workbook(|s| hide_rows(s, 3..100_003));
    let v = view(&wb, 400.0, 200.0, (0.0, 0.0));
    let shown: Vec<u32> = v.panes()[0].rows.iter().map(|l| l.index).collect();
    assert_eq!(&shown[..5], &[0, 1, 2, 100_003, 100_004]);
    assert!(shown.len() < 12);
    assert_eq!(v.cell_at(100.0, f64::from(v.panes()[0].rows[3].start) + 1.0), Hit::Cell(CellRef::new(100_003, 0)));
}

#[test]
fn frozen_lines_stay_while_the_rest_scrolls() {
    let wb = workbook(|s| s.freeze = Some((2, 1)));
    let v = view(&wb, 600.0, 400.0, (100.0, 50.0));
    let panes = v.panes();
    assert_eq!(panes.len(), 4);
    let rows = |p: &Pane| p.rows.iter().map(|l| l.index).collect::<Vec<_>>();
    assert_eq!(rows(&panes[0]), [0, 1]);
    // 50 px on: rows 2 and 3 are gone, row 4 is half under the freeze line.
    assert_eq!(panes[3].rows[0].index, 4);
    assert_eq!(panes[3].cols[0].index, 2);
    assert_eq!(panes[0].rect.right, panes[1].rect.left);
    assert_eq!(panes[0].rect.bottom, panes[2].rect.top);
    assert_eq!(v.cell_at(f64::from(panes[0].rect.left) + 1.0, f64::from(panes[2].rect.top) + 1.0), Hit::Cell(CellRef::new(4, 0)));
}

#[test]
fn a_freeze_larger_than_the_window_is_harmless() {
    let wb = workbook(|s| s.freeze = Some((1000, 100)));
    for (w, h) in [(300.0, 200.0), (10.0, 10.0), (0.0, 0.0), (-5.0, -5.0)] {
        let v = view(&wb, w, h, (500.0, 500.0));
        for pane in v.panes() {
            assert!(pane.frozen_rows && pane.frozen_cols, "no room to scroll");
            assert!(pane.rect.width() > 0.0 && pane.rect.height() > 0.0);
            assert!(f64::from(pane.rect.right) <= w && f64::from(pane.rect.bottom) <= h);
        }
        v.cell_at(w / 2.0, h / 2.0);
        v.reveal(CellRef::new(5000, 500));
        v.clamp_scroll((1e12, 1e12), Some(CellRef::new(MAX_ROWS - 1, MAX_COLS - 1)));
    }
}

fn centres_round_trip(wb: &Workbook, scroll: (f64, f64)) {
    let v = view(wb, 900.0, 500.0, scroll);
    let mut tried = 0;
    for pane in v.panes() {
        for row in &pane.rows {
            for col in &pane.cols {
                let x = (col.start.max(pane.rect.left) + col.end.min(pane.rect.right)) / 2.0;
                let y = (row.start.max(pane.rect.top) + row.end.min(pane.rect.bottom)) / 2.0;
                let want = Hit::Cell(CellRef::new(row.index, col.index));
                assert_eq!(v.cell_at(x.into(), y.into()), want, "at {x},{y} scroll {scroll:?}");
                tried += 1;
            }
        }
    }
    assert!(tried > 50);
}

#[test]
fn the_centre_of_every_shown_cell_hits_that_cell() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let wb = workbook(|s| {
        hide_rows(s, 0..1);
        hide_cols(s, 0..1);
        for _ in 0..60 {
            let r = rng.below(120) as u32 + 1;
            if rng.below(3) == 0 {
                hide_rows(s, r..r + rng.below(4) as u32 + 1);
            } else {
                row_height(s, r, rng.below(60) as f32 + 3.0);
            }
        }
        hide_cols(s, 4..7);
        s.freeze = Some((3, 3));
        s.zoom = 150;
    });
    for _ in 0..20 {
        centres_round_trip(&wb, (rng.below(2000) as f64 / 3.0, rng.below(3000) as f64 / 7.0));
    }
}

#[test]
fn reveal_moves_no_more_than_needed() {
    let wb = workbook(|s| {
        s.freeze = Some((1, 1));
        row_height(s, 200, 900.0);
    });
    let v = view(&wb, 600.0, 400.0, (0.0, 0.0));
    assert_eq!(v.reveal(at("C3")), (0.0, 0.0));
    let down = view(&wb, 600.0, 400.0, v.reveal(at("Z100")));
    let cell = down.rect_of(RangeRef::cell(at("Z100")), &down.panes()[3]);
    assert!((cell.bottom - 400.0).abs() < 0.01 && (cell.right - 600.0).abs() < 0.01, "{cell:?}");
    assert_eq!(down.reveal(at("A1")), down.scroll, "frozen cells are always in sight");
    let up = down.reveal(at("B2"));
    assert_eq!(up, (0.0, 0.0));
    // Taller than the view: its top edge goes first.
    let big = view(&wb, 600.0, 400.0, v.reveal(at("B201")));
    let rect = big.rect_of(RangeRef::cell(at("B201")), &big.panes()[3]);
    assert!((rect.top - big.panes()[3].rect.top).abs() < 0.01, "{rect:?}");
}

#[test]
fn scrolling_stops_a_screen_past_the_data() {
    let wb = workbook(|s| common::put(s, "C100", common::text("end")));
    let v = view(&wb, 600.0, 400.0, (0.0, 0.0));
    assert_eq!(v.max_scroll(None), (192.0, 2000.0));
    assert_eq!(v.clamp_scroll((-10.0, 1e9), None), (0.0, 2000.0));
    // A selection or a position further out moves the limit.
    assert!(v.max_scroll(Some(at("A500"))).1 > 9000.0);
    let far = view(&wb, 600.0, 400.0, (0.0, 50_000.0));
    assert_eq!(far.max_scroll(None).1, 50_000.0);
    let end = view(&wb, 600.0, 400.0, (1e12, 1e12));
    assert_eq!(end.panes()[0].rows.last().unwrap().index, MAX_ROWS - 1);
    assert_eq!(end.panes()[0].cols.last().unwrap().index, MAX_COLS - 1);
}

#[test]
fn headers_grow_with_the_row_number_and_can_be_off() {
    let wb = workbook(|_| {});
    let near = view(&wb, 600.0, 400.0, (0.0, 0.0));
    let far = view(&wb, 600.0, 400.0, (0.0, 2_000_000.0));
    assert!(far.header_w > near.header_w);
    assert_eq!(near.cell_at(1.0, 1.0), Hit::Corner);
    assert_eq!(near.cell_at(near.header_w + 70.0, 1.0), Hit::ColHeader(1));
    assert_eq!(near.cell_at(1.0, near.header_h + 25.0), Hit::RowHeader(1));
    let edge = near.header_w + 64.0;
    assert_eq!(near.col_edge_at(edge + 3.0, 5.0), Some(0));
    assert_eq!(near.col_edge_at(edge - 3.0, 5.0), Some(0));
    assert_eq!(near.col_edge_at(edge - 10.0, 5.0), None);
    assert_eq!(near.col_edge_at(edge, 100.0), None);
    let off = view(&workbook(|s| s.show_headings = false), 600.0, 400.0, (0.0, 0.0));
    assert_eq!((off.header_w, off.header_h), (0.0, 0.0));
    assert_eq!(off.cell_at(1.0, 1.0), Hit::Cell(at("A1")));
}

#[test]
fn dragging_outside_gives_the_nearest_cell() {
    let v = view(&workbook(|_| {}), 600.0, 400.0, (0.0, 0.0));
    assert_eq!(v.nearest_cell(-50.0, -50.0), at("A1"));
    let last = v.nearest_cell(1e6, 1e6);
    assert_eq!(last.row, v.panes()[0].rows.last().unwrap().index);
    assert_eq!(last.col, v.panes()[0].cols.last().unwrap().index);
}

#[test]
fn prev_visible_matches_a_line_by_line_walk() {
    let mut rng = Rng(77);
    for _ in 0..200 {
        let mut sheet = Sheet::new("S");
        for _ in 0..rng.below(8) {
            let start = rng.below(100) as u32;
            hide_rows(&mut sheet, start..start + rng.below(30) as u32);
        }
        let index = LineIndex::new(&sheet.rows, sheet.default_row_height, 200);
        for line in 0..150 {
            let want = (0..=line).rev().find(|&l| !sheet.is_row_hidden(l));
            assert_eq!(prev_visible(&index, line), want, "line {line}");
        }
        assert!(line_size(&index, 199) >= 0.0);
    }
}

#[test]
fn the_merge_index_agrees_with_a_full_scan() {
    let mut rng = Rng(5);
    let mut merges = vec![RangeRef::parse("D1:D1048576").unwrap()];
    for i in 0..3000u32 {
        let row = rng.below(5000) as u32;
        let tall = if i % 97 == 0 { 700 } else { rng.below(4) as u32 };
        merges.push(RangeRef::new(CellRef::new(row, i % 3), CellRef::new(row + tall, i % 3)));
    }
    let index = MergeIndex::new(&merges);
    for _ in 0..500 {
        let row = rng.below(6000) as u32;
        let q = RangeRef::new(CellRef::new(row, 0), CellRef::new(row + rng.below(40) as u32, rng.below(5) as u32));
        let mut got: Vec<_> = index.intersecting(q).collect();
        let mut want: Vec<_> = merges.iter().copied().filter(|m| m.intersects(&q)).collect();
        let key = |m: &RangeRef| (m.start, m.end);
        got.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(got, want);
    }
    assert_eq!(index.at(at("D500000")), RangeRef::parse("D1:D1048576"));
}

#[test]
fn lines_go_stale_when_the_sheet_is_edited() {
    let mut wb = workbook(|_| {});
    let lines = SheetLines::of(&wb.sheets[0]);
    assert!(lines.is_current(&wb.sheets[0]));
    row_height(Arc::make_mut(&mut Arc::make_mut(&mut wb).sheets[0]), 0, 50.0);
    assert!(!lines.is_current(&wb.sheets[0]));
    let fresh = Viewport::new(&wb.sheets[0], Arc::new(SheetLines::of(&wb.sheets[0])), 300.0, 200.0, (0.0, 0.0));
    assert_eq!(fresh.panes()[0].rows[0].end - fresh.panes()[0].rows[0].start, 50.0);
}
