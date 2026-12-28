mod common;

use common::at;
use gridcraft_core::{RangeRef, Value};
use gridcraft_engine::Selection;
use serde_json::{Value as Json, json};
use tubao_nghien_core::draft::Mode;
use tubao_nghien_core::{Book, Draft};

fn exec(book: &mut Book, id: &str, params: Json) {
    book.session_mut().execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn set(book: &mut Book, a1: &str, input: &str) {
    exec(book, "cell.set", json!({"cell": a1, "input": input}));
}

fn value(book: &Book, a1: &str) -> Value {
    book.sheet().value(at(a1))
}

fn number(book: &Book, a1: &str) -> f64 {
    value(book, a1).as_f64().unwrap_or_else(|| panic!("{a1}: {:?}", value(book, a1)))
}

fn text(book: &Book, a1: &str) -> String {
    value(book, a1).display()
}

fn source(book: &Book, a1: &str) -> String {
    book.edit_source(at(a1)).unwrap()
}

fn select(book: &mut Book, a1: &str) {
    let range = RangeRef::parse(a1).unwrap();
    book.set_selection(Selection { active: range.start, anchor: range.start, ranges: vec![range] });
}

fn typing(book: &Book, a1: &str, input: &str) -> Draft {
    let mut draft = book.begin(at(a1), true).unwrap();
    draft.ime_replace(None, input);
    draft
}

fn enter(book: &mut Book, a1: &str, input: &str) -> Result<bool, String> {
    let draft = typing(book, a1, input);
    book.commit(&draft)
}

/// The workbook is the very same version with the same history.
fn untouched(book: &mut Book, f: impl FnOnce(&mut Book)) {
    let (wb, depth, dirty) = (book.workbook().clone(), book.session().doc().unwrap().undo.len(), book.dirty());
    f(book);
    assert!(std::sync::Arc::ptr_eq(&wb, book.workbook()));
    assert_eq!((book.session().doc().unwrap().undo.len(), book.dirty()), (depth, dirty));
}

/// As if everything so far were on disk.
fn clean(book: &mut Book) {
    let doc = book.session_mut().active_mut().unwrap();
    doc.saved = doc.wb.clone();
}

#[test]
fn writes_what_was_typed() {
    let mut book = Book::blank();
    assert!(!book.can_undo() && !book.can_redo());
    assert!(enter(&mut book, "A1", "12").unwrap());
    assert!(enter(&mut book, "A2", "=A1*2").unwrap());
    assert_eq!(number(&book, "A2"), 24.0);
    assert!(book.dirty() && book.can_undo());
    assert_eq!(source(&book, "A2"), "=A1*2");
    book.run("edit.undo", json!({})).unwrap();
    assert!(value(&book, "A2").is_empty() && book.can_redo());
    book.run("edit.redo", json!({})).unwrap();
    assert_eq!(number(&book, "A2"), 24.0);
}

#[test]
fn an_edit_left_as_it_was_writes_nothing() {
    let mut book = Book::blank();
    set(&mut book, "A1", "12/23/2026");
    set(&mut book, "A2", "50%");
    set(&mut book, "A3", "'123");
    set(&mut book, "A4", "=1/3");
    clean(&mut book);
    assert_eq!(source(&book, "A3"), "'123");
    for a1 in ["A1", "A2", "A3", "A4", "B9"] {
        let draft = book.begin(at(a1), false).unwrap();
        untouched(&mut book, |b| assert_eq!(b.commit(&draft), Ok(false), "{a1}"));
    }
    assert_eq!(text(&book, "A3"), "123");
    assert!(matches!(value(&book, "A3"), Value::Text(_)));
}

#[test]
fn clearing_a_draft_empties_the_cell_but_a_dropped_composition_does_not() {
    let mut book = Book::blank();
    set(&mut book, "A1", "giữ");
    clean(&mut book);
    let mut draft = book.begin(at("A1"), true).unwrap();
    draft.ime_set_marked(None, "x", None);
    draft.ime_set_marked(None, "", None);
    untouched(&mut book, |b| assert_eq!(b.commit(&draft), Ok(false)));
    assert_eq!(text(&book, "A1"), "giữ");

    let mut draft = book.begin(at("A1"), false).unwrap();
    draft.select_all();
    draft.backspace();
    assert_eq!(book.commit(&draft), Ok(true));
    assert!(value(&book, "A1").is_empty());
}

#[test]
fn a_bad_formula_keeps_the_workbook_and_the_draft() {
    let mut book = Book::blank();
    set(&mut book, "A1", "1");
    clean(&mut book);
    for (input, says) in
        [("=1+*", "Công thức sai cú pháp"), ("=ABS()", "Hàm trong công thức thiếu tham số"), ("=ABS(1,2)", "Hàm trong công thức thừa tham số")]
    {
        let draft = typing(&book, "A1", input);
        untouched(&mut book, |b| {
            let why = b.commit(&draft).unwrap_err();
            assert!(why.starts_with(says), "{input}: {why}");
        });
        assert_eq!(draft.text(), input);
    }
    let why = enter(&mut book, "A1", "=PY(1)").unwrap_err();
    assert!(why.starts_with("Nghiên không nhận công thức Python"), "{why}");
}

#[test]
fn explains_other_refusals() {
    let mut book = Book::blank();
    assert!(book.run("edit.undo", json!({})).unwrap_err().starts_with("Không còn gì để hoàn tác"));
    assert!(book.run("edit.redo", json!({})).unwrap_err().starts_with("Không còn gì để làm lại"));
    assert!(book.run("edit.paste", json!({})).unwrap_err().starts_with("Không có gì để dán"));
    assert!(book.run("no.such", json!({})).unwrap_err().starts_with("Không làm được:"));

    exec(&mut book, "insert.table", json!({"range": "D1:E3"}));
    select(&mut book, "D2:E3");
    let why = book.run("cell.set", json!({"cell": "D2", "input": "=1", "array": true})).unwrap_err();
    assert!(why.starts_with("Bảng không chứa được công thức mảng"), "{why}");
}

#[test]
fn a_one_cell_array_stays_one_and_keeps_its_neighbours() {
    let mut book = Book::blank();
    set(&mut book, "A1", "1");
    set(&mut book, "A2", "2");
    select(&mut book, "B3");
    exec(&mut book, "cell.set", json!({"cell": "B3", "input": "=SUM(A1:A2*2)", "array": true}));
    for (a1, input) in [("C3", "c3"), ("B4", "b4"), ("C4", "c4")] {
        set(&mut book, a1, input);
    }
    select(&mut book, "B3:C4");
    let mut draft = book.begin(at("B3"), false).unwrap();
    assert_eq!(draft.text(), "=SUM(A1:A2*2)");
    draft.insert("+1");
    assert_eq!(book.commit(&draft), Ok(true));
    assert_eq!(number(&book, "B3"), 7.0);
    let array = book.sheet().cell(at("B3")).unwrap().formula.as_ref().unwrap().array;
    assert_eq!(array, RangeRef::parse("B3"));
    for (a1, want) in [("C3", "c3"), ("B4", "b4"), ("C4", "c4")] {
        assert_eq!(text(&book, a1), want);
    }
    assert_eq!(book.selection().ranges, vec![RangeRef::parse("B3:C4").unwrap()]);
    book.run("edit.undo", json!({})).unwrap();
    assert_eq!(book.selection().ranges, vec![RangeRef::parse("B3:C4").unwrap()], "undo leads back to what was selected");

    // A refused formula leaves the selection as well.
    let mut draft = book.begin(at("B3"), false).unwrap();
    draft.insert("+*");
    select(&mut book, "B3:C4");
    untouched(&mut book, |b| assert!(b.commit(&draft).is_err()));
    assert_eq!(book.selection().ranges, vec![RangeRef::parse("B3:C4").unwrap()]);
}

#[test]
fn cells_of_a_larger_array_are_not_edited() {
    let mut book = Book::blank();
    select(&mut book, "A1:B2");
    exec(&mut book, "cell.set", json!({"cell": "A1", "input": "={1,2;3,4}", "array": true}));
    for a1 in ["A1", "B1", "B2"] {
        assert!(book.begin(at(a1), true).unwrap_err().contains("công thức mảng"), "{a1}");
    }
    let why = book.run("edit.paste", json!({"text": "9", "at": "B2"})).unwrap_err();
    assert!(why.starts_with("Không sửa được một phần của công thức mảng"), "{why}");
}

#[test]
fn a_spilled_cell_starts_empty() {
    let mut book = Book::blank();
    set(&mut book, "A1", "=SEQUENCE(3)");
    assert_eq!(number(&book, "A2"), 2.0);
    assert_eq!(source(&book, "A2"), "");
    let draft = book.begin(at("A2"), false).unwrap();
    untouched(&mut book, |b| assert_eq!(b.commit(&draft), Ok(false)));
}

#[test]
fn python_and_hidden_formulas_are_not_edited() {
    let mut book = Book::blank();
    exec(&mut book, "python.set", json!({"cell": "A1", "code": "1+1"}));
    assert!(book.edit_source(at("A1")).unwrap_err().contains("Python"));

    set(&mut book, "B1", "=1+1");
    exec(&mut book, "home.formatCells", json!({"range": "B1", "style": {"protection": {"hidden": true, "locked": false}}}));
    assert_eq!(source(&book, "B1"), "=1+1");
    exec(&mut book, "review.protectSheet", json!({}));
    assert!(book.edit_source(at("B1")).unwrap_err().contains("bị ẩn"));
}

#[test]
fn locked_cells_of_a_protected_sheet() {
    let mut book = Book::blank();
    set(&mut book, "A1", "1");
    let draft = typing(&book, "A1", "2");
    exec(&mut book, "home.lockCell", json!({"range": "B1", "on": false}));
    exec(&mut book, "review.protectSheet", json!({}));
    clean(&mut book);
    assert!(book.begin(at("A1"), true).unwrap_err().starts_with("Ô đang bị khoá"));
    // Protected after the draft was opened.
    untouched(&mut book, |b| {
        let why = b.commit(&draft).unwrap_err();
        assert!(why.starts_with("Ô đang bị khoá trên sheet được bảo vệ"), "{why}");
    });
    assert!(enter(&mut book, "B1", "ok").unwrap());
    let why = book.set_column_width(0..=0, 100.0).unwrap_err();
    assert!(why.starts_with("Sheet được bảo vệ không cho"), "{why}");

    exec(&mut book, "review.unprotectSheet", json!({}));
    exec(&mut book, "review.allowEditRanges", json!({"action": "add", "title": "R", "range": "A1", "password": "p"}));
    exec(&mut book, "review.protectSheet", json!({}));
    let why = book.run("cell.set", json!({"cell": "A1", "input": "3"})).unwrap_err();
    assert!(why.starts_with("Vùng này cần mật khẩu"), "{why}");
}

#[test]
fn a_covered_cell_of_a_merge_edits_the_merged_area() {
    let mut book = Book::blank();
    exec(&mut book, "home.mergeCells", json!({"range": "A1:B2"}));
    assert_eq!(book.begin(at("B2"), true).unwrap().cell(), at("A1"));
}

#[test]
fn finds_the_sheet_again_after_it_moved() {
    let mut book = Book::blank();
    let draft = typing(&book, "A1", "đây");
    exec(&mut book, "home.insertSheet", json!({}));
    exec(&mut book, "sheet.move", json!({"sheet": "Sheet1", "to": 2}));
    assert_eq!(book.commit(&draft), Ok(true));
    let wb = book.workbook();
    let sheet = wb.sheets.iter().find(|s| s.uid.get() == draft.sheet()).unwrap();
    assert_eq!((sheet.name.as_str(), sheet.value(at("A1")).display()), ("Sheet1", "đây".to_string()));
    assert!(wb.sheets.iter().filter(|s| s.uid.get() != draft.sheet()).all(|s| s.value(at("A1")).is_empty()));

    let draft = typing(&book, "B1", "mất");
    let index = book.workbook().sheets.iter().position(|s| s.uid.get() == draft.sheet()).unwrap();
    exec(&mut book, "home.deleteSheet", json!({"sheet": index}));
    untouched(&mut book, |b| assert!(b.commit(&draft).unwrap_err().contains("không còn")));
}

#[test]
fn a_sheet_keeps_its_uid_and_a_copy_gets_another() {
    let mut book = Book::blank();
    let uid = book.sheet().uid.get();
    set(&mut book, "A1", "1");
    exec(&mut book, "sheet.rename", json!({"name": "Mới"}));
    book.run("edit.undo", json!({})).unwrap();
    book.run("edit.redo", json!({})).unwrap();
    assert_eq!(book.sheet().uid.get(), uid);
    exec(&mut book, "sheet.move", json!({"sheet": 0, "to": 1, "copy": true}));
    let uids: Vec<u64> = book.workbook().sheets.iter().map(|s| s.uid.get()).collect();
    assert_eq!(uids.len(), 2);
    assert_eq!(uids.iter().filter(|&&u| u == uid).count(), 1, "{uids:?}");
    exec(&mut book, "sheet.move", json!({"sheet": 0, "to": 2}));
    assert!(book.workbook().sheets.iter().any(|s| s.uid.get() == uid));
}

#[test]
fn copies_cuts_and_pastes_tab_separated_text() {
    let mut book = Book::blank();
    set(&mut book, "A1", "hai\ndòng");
    set(&mut book, "B1", "2");
    select(&mut book, "A1:B1");
    let copied = book.run("edit.copy", json!({})).unwrap();
    let copied = copied["text"].as_str().unwrap();
    assert_eq!(copied, "\"hai\ndòng\"\t2\n");

    // Another workbook only has the text.
    let mut other = Book::blank();
    other.run("edit.paste", json!({"text": copied})).unwrap();
    assert_eq!((text(&other, "A1"), number(&other, "B1")), ("hai\ndòng".to_string(), 2.0));

    let cut = book.run("edit.cut", json!({})).unwrap();
    assert_eq!(cut["text"].as_str(), Some(copied));
    select(&mut book, "A3");
    book.run("edit.paste", json!({"text": copied})).unwrap();
    assert!(value(&book, "A1").is_empty() && value(&book, "B1").is_empty());
    assert_eq!(text(&book, "A3"), "hai\ndòng");
}

/// What the engine does, recorded: Undo goes back to the sheet that was shown when the edit was
/// written. Redo goes to the sheet that was shown when Undo was pressed, with the selection of
/// the edit, so it can be another sheet than the one that changes.
#[test]
fn undo_after_changing_sheet() {
    let mut book = Book::blank();
    exec(&mut book, "home.insertSheet", json!({}));
    book.activate_sheet(0).unwrap();
    select(&mut book, "C3");
    assert!(enter(&mut book, "C3", "1").unwrap());
    let edited = |b: &Book| b.workbook().sheets[0].value(at("C3")).as_f64();
    let shown = |b: &Book| (b.sheet_index(), b.selection().active);
    book.activate_sheet(1).unwrap();
    select(&mut book, "E5");
    book.run("edit.undo", json!({})).unwrap();
    assert_eq!((shown(&book), edited(&book)), ((0, at("C3")), None));
    book.run("edit.redo", json!({})).unwrap();
    assert_eq!((shown(&book), edited(&book)), ((1, at("C3")), Some(1.0)));
}

#[test]
fn sets_the_width_of_columns() {
    let mut book = Book::blank();
    book.set_column_width(1..=3, 150.0).unwrap();
    for col in 1..=3 {
        assert_eq!(book.sheet().col_width(col), 150.0);
    }
    assert_ne!(book.sheet().col_width(0), 150.0);
    book.set_column_width(0..=0, -5.0).unwrap();
    assert_eq!(book.sheet().col_width(0), 0.0, "narrower than nothing hides it");
    book.set_column_width(0..=0, 1e9).unwrap();
    assert_eq!(book.sheet().col_width(0), 1800.0);
}

/// The engine reads numbers and dates the American way: all three stay text. Recorded, not
/// fixed.
#[test]
fn vietnamese_number_forms_in_a_general_cell() {
    let mut book = Book::blank();
    for (row, input) in ["1,5", "1.000.000", "23/12/2026"].into_iter().enumerate() {
        let a1 = format!("A{}", row + 1);
        enter(&mut book, &a1, input).unwrap();
        let cell = book.sheet().cell(at(&a1)).unwrap();
        assert_eq!(cell.value, Value::Text(input.into()));
        assert_eq!(book.workbook().styles.get(cell.style).num_fmt.as_str(), "General");
    }
}

#[test]
fn undo_shows_the_sheet_it_changed() {
    let mut book = Book::blank();
    exec(&mut book, "home.insertSheet", json!({}));
    let second = book.sheet().uid.get();
    set(&mut book, "B2", "7");
    let first_index = 1 - book.sheet_index();
    book.activate_sheet(first_index).unwrap();
    select(&mut book, "D4");
    let first = book.sheet().uid.get();
    assert_ne!(first, second);

    book.undo().unwrap();
    assert_eq!(book.sheet().uid.get(), second, "the undone edit is shown");
    assert!(value(&book, "B2").is_empty());
    book.activate_sheet(first_index).unwrap();
    assert_eq!(book.selection().active, at("D4"), "the other sheet keeps its selection");
    book.redo().unwrap();
    assert_eq!(book.sheet().uid.get(), second);
    assert_eq!(number(&book, "B2"), 7.0);
}

#[test]
fn undo_stays_when_the_shown_sheet_changes() {
    let mut book = Book::blank();
    set(&mut book, "A1", "1");
    let here = book.sheet().uid.get();
    book.undo().unwrap();
    assert_eq!(book.sheet().uid.get(), here);
    assert!(value(&book, "A1").is_empty());
    assert!(book.undo().unwrap_err().contains("Không còn gì để hoàn tác"));
}

#[test]
fn commands_that_open_or_close_a_book_are_refused() {
    let mut book = Book::blank();
    for id in ["file.close", "file.new", "file.open", "window.close"] {
        untouched(&mut book, |book| {
            let why = book.run(id, json!({})).unwrap_err();
            assert!(why.starts_with("Không làm được"), "{why}");
        });
    }
}

#[test]
fn editing_in_place_stops_arrows_committing() {
    let book = Book::blank();
    let mut draft = book.begin(at("A1"), true).unwrap();
    draft.ime_replace(None, "ab");
    assert_eq!(draft.mode(), Mode::Enter);
    draft.edit_in_place();
    assert_eq!((draft.mode(), draft.text(), draft.is_void()), (Mode::Edit, "ab", false));
}
