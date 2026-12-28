mod common;

use std::sync::Arc;

use common::{at, hide_cols, hide_rows, put, text, workbook};
use gridcraft_core::{MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_model::Sheet;
use tubao_nghien_core::Book;
use tubao_nghien_core::geometry::SheetLines;
use tubao_nghien_core::navigate::{self, Pick};

fn book(edit: impl FnOnce(&mut Sheet)) -> (Book, SheetLines) {
    let mut book = Book::blank();
    book.session_mut().active_mut().unwrap().wb = workbook(edit);
    let lines = SheetLines::of(book.sheet());
    (book, lines)
}

fn selected(book: &Book) -> String {
    book.selection().a1()
}

#[test]
fn arrows_pass_hidden_lines_and_stop_at_the_edges() {
    let (mut b, l) = book(|s| {
        hide_rows(s, 1..4);
        hide_cols(s, 1..2);
    });
    assert_eq!(navigate::move_by(&mut b, &l, -1, 0, false), at("A1"));
    assert_eq!(navigate::move_by(&mut b, &l, 0, -1, false), at("A1"));
    assert_eq!(navigate::move_by(&mut b, &l, 1, 0, false), at("A5"));
    assert_eq!(navigate::move_by(&mut b, &l, 0, 1, false), at("C5"));
    assert_eq!(navigate::page(&mut b, &l, -10, false), at("C1"));
    assert_eq!(navigate::page(&mut b, &l, 3, false), at("C7"));
    navigate::select_cell(&mut b, &l, at("XFD1048576"));
    assert_eq!(navigate::move_by(&mut b, &l, 1, 1, false), at("XFD1048576"));
}

#[test]
fn a_merged_area_moves_as_one_cell() {
    let (mut b, l) = book(|s| s.merges.push(RangeRef::parse("B2:C4").unwrap()));
    navigate::select_cell(&mut b, &l, at("C3"));
    assert_eq!((b.selection().active, selected(&b)), (at("B2"), "B2:C4".into()));
    assert_eq!(navigate::move_by(&mut b, &l, 1, 0, false), at("B5"));
    assert_eq!(navigate::move_by(&mut b, &l, -1, 0, false), at("B2"));
    assert_eq!(navigate::move_by(&mut b, &l, 0, 1, false), at("D2"));
    navigate::select_cell(&mut b, &l, at("B2"));
    navigate::move_by(&mut b, &l, 0, 1, true);
    assert_eq!(selected(&b), "B2:D4");
    navigate::select_cell(&mut b, &l, at("A1"));
    navigate::drag_to(&mut b, &l, at("B2"));
    assert_eq!(selected(&b), "A1:C4", "dragging onto a merge takes all of it");
}

#[test]
fn shift_arrows_cross_a_very_long_hidden_run() {
    let (mut b, l) = book(|s| hide_rows(s, 1..150_000));
    assert_eq!(navigate::move_by(&mut b, &l, 1, 0, true), at("A150001"));
    assert_eq!(selected(&b), "A1:A150001");
    assert_eq!(navigate::move_by(&mut b, &l, -1, 0, true), at("A1"), "and back");
    assert_eq!(selected(&b), "A1");
    navigate::select_cell(&mut b, &l, at("A150001"));
    assert_eq!(navigate::move_by(&mut b, &l, -1, 0, true), at("A1"), "upwards");
    assert_eq!(selected(&b), "A1:A150001");
}

#[test]
fn jumping_lands_on_shown_data() {
    let (mut b, l) = book(|s| {
        for a1 in ["A1", "A2", "A3", "A4", "A5", "A9"] {
            put(s, a1, text("x"));
        }
        hide_rows(s, 3..6);
    });
    assert_eq!(navigate::jump(&mut b, &l, 1, 0, false), at("A3"), "the run's end is hidden");
    assert_eq!(navigate::jump(&mut b, &l, 1, 0, false), at("A9"));
    assert_eq!(navigate::jump(&mut b, &l, 1, 0, false), at("A1048576"));
    assert_eq!(navigate::jump(&mut b, &l, -1, 0, false), at("A9"));
    navigate::select_cell(&mut b, &l, at("A1"));
    navigate::jump(&mut b, &l, 1, 0, true);
    assert_eq!(selected(&b), "A1:A3");
    navigate::jump(&mut b, &l, 1, 0, true);
    assert_eq!(selected(&b), "A1:A9");
    let (mut b, l) = book(|s| hide_rows(s, MAX_ROWS - 3..MAX_ROWS));
    assert_eq!(navigate::jump(&mut b, &l, 1, 0, false).row, MAX_ROWS - 4);
    assert_eq!(navigate::jump(&mut b, &l, 0, 1, false).col, MAX_COLS - 1);
}

#[test]
fn home_and_end() {
    let (mut b, l) = book(|s| {
        put(s, "F20", text("x"));
        s.freeze = Some((2, 1));
        hide_cols(s, 0..1);
        hide_rows(s, 2..3);
    });
    navigate::select_cell(&mut b, &l, at("D7"));
    assert_eq!(navigate::home(&mut b, &l, false), at("B7"));
    assert_eq!(navigate::ctrl_end(&mut b, &l, false), at("F20"));
    assert_eq!(navigate::ctrl_home(&mut b, &l, false), at("B4"));
    navigate::ctrl_end(&mut b, &l, true);
    assert_eq!(selected(&b), "B4:F20");
    navigate::home(&mut b, &l, true);
    assert_eq!(selected(&b), "B4:B20");
}

#[test]
fn headers_select_whole_lines() {
    let (mut b, l) = book(|s| s.merges.push(RangeRef::parse("A1:C1").unwrap()));
    navigate::select_col(&mut b, &l, 1, Pick::New);
    assert_eq!(b.selection().current(), RangeRef::cols(1, 1), "a merge doesn't widen a column");
    navigate::select_col(&mut b, &l, 3, Pick::Extend);
    assert_eq!(b.selection().current(), RangeRef::cols(1, 3));
    navigate::select_row(&mut b, &l, 4, Pick::Add);
    assert_eq!(b.selection().ranges, [RangeRef::cols(1, 3), RangeRef::rows(4, 4)]);
    navigate::select_row(&mut b, &l, 2, Pick::Extend);
    assert_eq!(b.selection().current(), RangeRef::rows(2, 4));
    assert_eq!(b.selection().ranges.len(), 2);
    navigate::add_cell(&mut b, &l, at("H8"));
    assert_eq!(b.selection().ranges.len(), 3);
    assert_eq!(b.selection().active, at("H8"));
    navigate::select_all(&mut b);
    assert_eq!(b.selection().ranges, [RangeRef::all()]);
    assert_eq!(b.selection().active, at("H8"));
    let _ = Arc::clone(b.workbook());
}

#[test]
fn enter_and_tab_go_round_a_selection() {
    let (mut b, l) = book(|s| {
        hide_rows(s, 1..2);
        s.merges.push(RangeRef::parse("A3:B3").unwrap());
    });
    // One cell, merged or not, is a plain step.
    assert_eq!(navigate::cycle(&mut b, &l, true, false), at("A3"));
    assert_eq!(selected(&b), "A3:B3");
    assert_eq!(navigate::cycle(&mut b, &l, true, true), at("C3"));

    navigate::select_cell(&mut b, &l, at("A1"));
    navigate::drag_to(&mut b, &l, at("B3"));
    let seen: Vec<_> = (0..4).map(|_| navigate::cycle(&mut b, &l, true, false)).collect();
    assert_eq!(seen, [at("A3"), at("B1"), at("A1"), at("A3")], "hidden rows and the inside of a merge are passed over");
    assert_eq!(navigate::cycle(&mut b, &l, false, false), at("A1"));
    assert_eq!(selected(&b), "A1:B3");
}
