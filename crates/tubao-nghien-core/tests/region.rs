//! The person's region is beside the workbook: it changes what is typed and shown, never what is
//! stored, and nothing an agent does.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use gridcraft_core::date::{DateSystem, datetime_from_serial};
use gridcraft_core::parse::current_year;
use gridcraft_core::region::{EN_US, Region};
use gridcraft_core::{CellRef, Value};
use serde_json::{Value as Json, json};
use tubao_nghien_core::cells::{Looks, PaneCells, display};
use tubao_nghien_core::geometry::{SheetLines, Viewport};
use tubao_nghien_core::recovery::{Shelf, Slot};
use tubao_nghien_core::settings::vietnamese;
use tubao_nghien_core::{AgentReply, Book, gate};

fn at(a1: &str) -> CellRef {
    CellRef::parse(a1).unwrap()
}

fn book_in(region: &'static Region) -> Book {
    let mut book = Book::blank();
    book.set_region(region);
    book
}

/// Types `input` into `cell` as a person does.
fn enter(book: &mut Book, cell: &str, input: &str) -> bool {
    let mut draft = book.begin(at(cell), true).unwrap();
    draft.insert(input);
    book.commit(&draft).unwrap()
}

fn value(book: &Book, cell: &str) -> Value {
    book.sheet().value(at(cell))
}

fn date_of(book: &Book, cell: &str) -> (i64, u32, u32) {
    let Value::Number(n) = value(book, cell) else { panic!("{cell}: {:?}", value(book, cell)) };
    let date = datetime_from_serial(DateSystem::D1900, n).unwrap();
    (i64::from(date.year), date.month, date.day)
}

/// Everything the sheets hold: values, formulas, styles, rules and which rows show.
fn contents(book: &Book) -> String {
    let wb = book.workbook();
    let mut out = String::new();
    for sheet in &wb.sheets {
        writeln!(out, "# {}", sheet.name).unwrap();
        let Some(used) = sheet.used_range() else { continue };
        for (at, cell) in sheet.cells.iter_range(used) {
            let formula = cell.formula.as_ref().map(|f| &f.text);
            writeln!(out, "{} {:?} {formula:?} {:?}", at.a1(), cell.value, wb.styles.get(cell.style)).unwrap();
        }
        let hidden: Vec<u32> = (used.start.row..=used.end.row).filter(|r| sheet.is_row_hidden(*r)).collect();
        writeln!(out, "hidden {hidden:?} rules {:?}", sheet.cond_formats).unwrap();
    }
    out
}

fn agent(book: &mut Book, id: &str, params: Json) -> Result<Json, String> {
    let dir = std::env::temp_dir().join("nghien-agent-none");
    match book.agent_call("engine.execute", json!({"command": id, "params": params}), None, &dir) {
        AgentReply::Done(done) => done,
        AgentReply::Save(job) => job.run(),
    }
}

// ---- the agent

/// At least one command for every row of the plan's table, and whether it is to run.
fn agent_script() -> Vec<(&'static str, Json, bool)> {
    vec![
        ("cell.set", json!({"cell": "A1", "input": 1.5}), true),
        ("cell.set", json!({"cell": "A2", "input": "1.5"}), true),
        ("cell.set", json!({"cell": "A3", "input": "2026-12-23"}), true),
        ("cell.set", json!({"cell": "A4", "input": "=SUM(A1,A2)"}), true),
        ("cell.set", json!({"cell": "A5", "input": "1,5"}), false),
        ("cell.set", json!({"cell": "A6", "input": "=MAX(1;5)"}), false),
        ("range.setValues", json!({"range": "B1", "values": [[1234.5, "0.5"], ["2026-01-02", "chữ"], [3, "=B1*2"]]}), true),
        ("range.fill", json!({"range": "D1:D3", "input": "2.5"}), true),
        ("range.fill", json!({"range": "E1:E3", "input": "=D1*1.5"}), true),
        ("edit.autoFill", json!({"source": "D1:D3", "to": "D1:D6"}), true),
        ("edit.fillSeries", json!({"range": "F1:F4", "type": "linear", "step": 0.5}), true),
        ("cell.set", json!({"cell": "F1", "input": 1}), true),
        ("edit.fillSeries", json!({"range": "F1:F4", "type": "linear", "step": 0.5}), true),
        ("edit.replace", json!({"what": "2.5", "with": "3.25", "all": true}), true),
        ("edit.find", json!({"what": "1.5", "all": true}), true),
        ("sheet.read", json!({"range": "A1:F6", "formulas": true, "formatted": true}), true),
        ("cell.get", json!({"cell": "A3"}), true),
        ("formulas.evaluate", json!({"formula": "=ROUND(1.25,1)"}), true),
        ("home.conditionalFormat", json!({"range": "B1:B3", "rule": {"type": "cellIs", "operator": "greaterThan", "value": "1.5"}}), true),
        ("edit.copy", json!({"range": "A1:A4"}), true),
        ("edit.paste", json!({"at": "H1"}), true),
        ("edit.pasteSpecial", json!({"what": "values", "at": "I1"}), true),
        ("range.setValues", json!({"range": "K1", "values": [["tên", "số"], ["a", 2.5], ["b", 1.5], ["a", 2.5]]}), true),
        ("data.sort", json!({"range": "K1:L4", "header": true, "keys": [{"column": "L"}]}), true),
        ("data.removeDuplicates", json!({"range": "K1:L4", "header": true}), true),
        ("data.filter", json!({"range": "K1:L3"}), true),
        ("data.filterBy", json!({"column": "L", "values": ["1.5"]}), true),
        ("data.validation", json!({"range": "A1"}), false),
        ("data.goalSeek", json!({}), false),
    ]
}

#[test]
fn an_agent_gets_the_same_answers_and_leaves_the_same_book_in_both_regions() {
    let (mut vi, mut us) = (book_in(vietnamese()), book_in(&EN_US));
    for (id, params, runs) in agent_script() {
        let (a, b) = (agent(&mut vi, id, params.clone()), agent(&mut us, id, params.clone()));
        assert_eq!(a, b, "{id} {params}");
        assert_eq!(contents(&vi), contents(&us), "after {id} {params}");
        assert_eq!(a.is_ok(), runs, "{id} {params}: {a:?}");
    }

    assert_eq!((value(&vi, "A1"), value(&vi, "A2")), (Value::Number(1.5), Value::Number(1.5)));
    assert_eq!(date_of(&vi, "A3"), (2026, 12, 23));
    assert_eq!(value(&vi, "A4"), Value::Number(3.0));
    for cell in ["D1", "D2", "D3"] {
        assert_eq!(value(&vi, cell), Value::Number(3.25), "{cell}: filled, then replaced");
    }
    assert!(matches!(value(&vi, "D6"), Value::Number(_)), "filled on: {:?}", value(&vi, "D6"));
}

#[test]
fn no_command_of_an_agent_takes_a_region() {
    let mut book = book_in(vietnamese());
    let before = Arc::as_ptr(book.workbook());
    for (id, params) in gate::ALLOWED.iter().chain(gate::OWN) {
        assert!(!params.contains(&"region"), "{id}");
        let why = agent(&mut book, id, json!({"region": "vi-VN"})).unwrap_err();
        assert!(why.contains("không nhận tham số `region`"), "{id}: {why}");
    }
    assert!(std::ptr::eq(before, Arc::as_ptr(book.workbook())));
}

// ---- the person

#[test]
fn changing_the_region_leaves_the_workbook_alone() {
    let mut book = Book::blank();
    enter(&mut book, "A1", "1.5");
    let (wb, dirty, undo) = (book.workbook().clone(), book.dirty(), book.can_undo());
    book.set_region(vietnamese());
    assert_eq!(book.region().tag, "vi-VN");
    assert!(Arc::ptr_eq(&wb, book.workbook()));
    assert_eq!((book.dirty(), book.can_undo(), book.can_redo()), (dirty, undo, false));
    assert_eq!(book.begin(at("A1"), false).unwrap().text(), "1,5");
}

#[test]
fn editing_without_changing_writes_nothing() {
    let mut book = book_in(vietnamese());
    for (cell, typed) in [("A1", "1.234,5"), ("A2", "12,5%"), ("A3", "23/12/2026"), ("A4", "=SUM(1,5;2)"), ("A5", "'1,5"), ("A6", "1.000 ₫")] {
        assert!(enter(&mut book, cell, typed), "{typed}");
        let before = book.workbook().clone();
        let draft = book.begin(at(cell), false).unwrap();
        assert!(!book.commit(&draft).unwrap(), "{typed}: {}", draft.text());
        assert!(Arc::ptr_eq(&before, book.workbook()), "{typed}");
        // `commit` skips text left as it was, so read it back as well.
        let held = contents(&book);
        let input = book.edit_source(at(cell)).unwrap();
        book.run("cell.set", json!({"cell": cell, "input": input, "region": "vi-VN"})).unwrap();
        assert_eq!(contents(&book), held, "{typed} read back from {input}");
    }
    assert_eq!(value(&book, "A1"), Value::Number(1234.5));
    assert_eq!(value(&book, "A4"), Value::Number(3.5));
    assert_eq!(value(&book, "A5"), Value::text("1,5"));
}

#[test]
fn a_grouped_number_in_a_formula_says_how_to_write_it() {
    let mut book = book_in(vietnamese());
    let before = book.workbook().clone();
    for (typed, said) in [
        ("=B2+1.500", "Trong công thức, 1.500 không rõ là 1500 hay 1,5. Hãy viết 1500 hoặc 1,5."),
        ("=B2*1.500.000", "Trong công thức không viết dấu nhóm số như 1.500.000. Hãy viết 1500000."),
    ] {
        let mut draft = book.begin(at("A1"), true).unwrap();
        draft.insert(typed);
        assert_eq!(book.commit(&draft).unwrap_err(), said);
    }
    assert!(Arc::ptr_eq(&before, book.workbook()));
}

#[test]
fn a_draft_is_read_in_the_region_it_was_opened_in() {
    let mut book = book_in(vietnamese());
    let mut draft = book.begin(at("A1"), true).unwrap();
    draft.insert("1,5");
    book.set_region(&EN_US);
    assert_eq!(draft.region().tag, "vi-VN");
    assert!(book.commit(&draft).unwrap());
    assert_eq!(value(&book, "A1"), Value::Number(1.5));
}

#[test]
fn a_date_without_a_year_is_in_this_one() {
    let mut book = book_in(vietnamese());
    enter(&mut book, "A1", "5/12");
    assert_eq!(date_of(&book, "A1"), (current_year(), 12, 5));
}

/// The same entries, each region's way.
fn typed_in(region: &'static Region) -> Book {
    let mut book = book_in(region);
    let entries: [(&str, &str, &str); 7] = [
        ("A1", "1,234.5", "1.234,5"),
        ("A2", "12.5%", "12,5%"),
        ("A3", "12/23/2026", "23/12/2026"),
        ("A4", "=SUM(1.5,2)", "=SUM(1,5;2)"),
        ("A5", "=ROUND(A1,2)", "=ROUND(A1,2)"),
        ("A6", "12/23/2026 14:30", "23/12/2026 14:30"),
        ("A7", "1,000,000", "1.000.000"),
    ];
    for (cell, us, vi) in entries {
        enter(&mut book, cell, if region.tag == EN_US.tag { us } else { vi });
    }
    book
}

fn saved_and_reopened(book: &Book, path: &Path) -> Book {
    book.save_job(path).run().unwrap();
    Book::open(path).unwrap()
}

fn copied_aside_and_reopened(book: &Book, data: &Path) -> Book {
    let shelf = Shelf::of(data);
    Slot::new(&shelf).unwrap().write(book.recovery_job(), 1).unwrap();
    shelf.offers().first().expect("a copy").open().unwrap()
}

#[test]
fn files_and_copies_from_either_region_read_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let (vi, us) = (typed_in(vietnamese()), typed_in(&EN_US));
    assert_eq!(contents(&vi), contents(&us));

    let a = saved_and_reopened(&vi, &dir.path().join("vi.xlsx"));
    let b = saved_and_reopened(&us, &dir.path().join("us.xlsx"));
    assert_eq!(contents(&a), contents(&b));
    assert_eq!(value(&a, "A7"), Value::Number(1_000_000.0));

    let a = copied_aside_and_reopened(&vi, &dir.path().join("vi"));
    let b = copied_aside_and_reopened(&us, &dir.path().join("us"));
    assert_eq!(contents(&a), contents(&b));
    assert_eq!(a.region().tag, "en-US", "the window sets it, not the file");
}

/// The text of `cell` as the grid of `book` would draw it.
fn shown(book: &Book, cell: &str) -> String {
    let lines = Arc::new(SheetLines::of(book.sheet()));
    let view = Viewport::new(book.sheet(), lines, 800.0, 600.0, (0.0, 0.0));
    let mut looks = Looks::default();
    let cells = view.panes().iter().flat_map(|p| PaneCells::read(book.workbook(), 0, p, view.lines(), &mut looks).cells);
    let found = cells.into_iter().find(|c| c.cell == at(cell)).expect("in view");
    display(book.workbook(), &found, 200.0, 7.0, book.region()).text
}

#[test]
fn the_grid_writes_in_the_book_s_region() {
    let mut book = typed_in(vietnamese());
    let written = |book: &Book| ["A1", "A2", "A3", "A4"].map(|c| shown(book, c));
    assert_eq!(written(&book), ["1.234,50", "12,50%", "23/12/2026", "3,5"]);
    book.set_region(&EN_US);
    assert_eq!(written(&book), ["1,234.50", "12.50%", "12/23/2026", "3.5"]);
    book.run("formulas.showFormulas", json!({})).unwrap();
    assert_eq!(shown(&book, "A4"), "=SUM(1.5,2)");
    book.set_region(vietnamese());
    assert_eq!(shown(&book, "A4"), "=SUM(1,5;2)");
}
