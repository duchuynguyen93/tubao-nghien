//! What an agent can and cannot do to the open workbook.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_engine::Selection;
use gridcraft_mcp::{Backend, Server};
use serde_json::{Value as Json, json};
use tubao_nghien_core::bridge::{AgentRequest, Bridge, STOPPED, brand};
use tubao_nghien_core::{AgentReply, Book, Draft, gate};

fn at(a1: &str) -> CellRef {
    CellRef::parse(a1).unwrap()
}

fn sel(a1: &str) -> Selection {
    Selection::range(RangeRef::parse(a1).unwrap())
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("nghien-agent-none")
}

fn reply(r: AgentReply) -> Result<Json, String> {
    match r {
        AgentReply::Done(r) => r,
        AgentReply::Save(job) => job.run(),
    }
}

fn call_with(book: &mut Book, id: &str, params: Json, draft: Option<&Draft>, dir: &Path) -> Result<Json, String> {
    reply(book.agent_call("engine.execute", json!({"command": id, "params": params}), draft, dir))
}

fn call(book: &mut Book, id: &str, params: Json) -> Result<Json, String> {
    call_with(book, id, params, None, &folder())
}

fn ok(book: &mut Book, id: &str, params: Json) -> Json {
    call(book, id, params.clone()).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn user(book: &mut Book, id: &str, params: Json) {
    book.run(id, params).unwrap();
}

fn type_in(book: &mut Book, cell: &str, input: &str) {
    user(book, "cell.set", json!({"cell": cell, "input": input}));
}

fn value(book: &Book, sheet: &str, cell: &str) -> Value {
    let wb = book.workbook();
    wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap().value(at(cell))
}

fn formula(book: &Book, sheet: &str, cell: &str) -> Option<String> {
    let wb = book.workbook();
    wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap().cell(at(cell)).and_then(|c| c.formula.as_ref()).map(|f| f.text.clone())
}

fn uid(book: &Book, sheet: &str) -> u64 {
    let wb = book.workbook();
    wb.sheets[wb.sheet_index(sheet).unwrap()].uid.get()
}

fn agent_at(book: &Book) -> (u64, String) {
    let (sheet, s) = book.agent_selection().unwrap();
    (sheet, s.a1())
}

/// Everything a refused command must leave alone.
#[derive(Debug, PartialEq)]
struct State {
    wb: *const gridcraft_model::Workbook,
    undo: Vec<String>,
    redo: Vec<String>,
    dirty: bool,
    sheet: u64,
    selection: Selection,
    agent: Option<(u64, String)>,
}

fn state(book: &Book) -> State {
    let doc = book.session().active().unwrap();
    State {
        wb: Arc::as_ptr(&doc.wb),
        undo: doc.undo.iter().map(|s| s.label.clone()).collect(),
        redo: doc.redo.iter().map(|s| s.label.clone()).collect(),
        dirty: book.dirty(),
        sheet: book.sheet().uid.get(),
        selection: book.selection().clone(),
        agent: book.agent_selection().map(|(u, s)| (u, s.a1())),
    }
}

/// Sheet1 with a small table of numbers, and Sheet2.
fn two_sheets() -> Book {
    let mut book = Book::blank();
    user(&mut book, "range.setValues", json!({"range": "A1", "values": [["b", 2], ["a", 1], ["c", 3]]}));
    user(&mut book, "home.insertSheet", json!({"name": "Sheet2"}));
    user(&mut book, "sheet.move", json!({"sheet": "Sheet2", "to": 1}));
    user(&mut book, "sheet.activate", json!({"sheet": "Sheet1"}));
    book.set_selection(sel("A1:A1"));
    book
}

// ---- the gate

#[test]
fn the_tables_cover_every_command_exactly_once() {
    let engine: HashSet<&str> = Book::blank().session().commands().iter().map(|c| c.id).collect();
    let mut listed = HashSet::new();
    for id in gate::ALLOWED.iter().map(|(id, _)| *id).chain(gate::DENIED.iter().map(|(id, _)| *id)) {
        assert!(listed.insert(id), "{id} is listed twice");
        assert!(engine.contains(id), "{id} is not an engine command");
    }
    let missing: Vec<_> = engine.difference(&listed).collect();
    assert!(missing.is_empty(), "neither allowed nor denied: {missing:?}");
    for (id, params) in gate::ALLOWED.iter().chain(gate::OWN) {
        for p in *params {
            assert!(!["path", "base64", "command", "params", "macro", "password", "url", "html", "target"].contains(p), "{id} allows `{p}`");
        }
    }
}

#[test]
fn every_denied_command_is_refused_and_changes_nothing() {
    let mut book = two_sheets();
    let before = state(&book);
    for (id, _) in gate::DENIED {
        let e = call(&mut book, id, json!({})).unwrap_err();
        assert!(e.contains("Không cho chạy"), "{id}: {e}");
    }
    assert_eq!(state(&book), before);
}

#[test]
fn what_the_gate_does_not_know_it_refuses() {
    let mut book = two_sheets();
    let before = state(&book);
    let mut refused = |method: &str, params: Json| reply(book.agent_call(method, params, None, &folder())).expect_err(method);
    refused("engine.journal", json!({}));
    refused("ui.screenshot", json!({"path": "/tmp/x.png"}));
    refused("cell.set", json!({"cell": "A1", "input": "x"}));
    refused("engine.execute", json!({"command": "cell.set", "params": {"cell": "A1", "input": 1}, "window": 1}));
    refused("engine.execute", json!({"command": "cell.set", "params": {"cell": "A1", "input": 1, "doc": 1}}));
    refused("sheet.read", json!({"window": 1}));
    refused("document.inspect", json!({"doc": 1}));
    refused("engine.execute", json!({"command": "nope"}));
    for (id, params) in [
        ("cell.set", json!({"cell": "A1", "value": 1})),
        ("cell.set", json!({"cell": "A1", "input": 1, "array": true})),
        ("edit.copy", json!({"html": true})),
        ("edit.paste", json!({"text": "x"})),
        ("edit.paste", json!({"html": "<table></table>"})),
        ("home.formatCells", json!({"range": "A1", "style": {"protection": {"locked": false}}})),
        ("home.insertRows", json!({})),
        ("home.insertRows", json!({"rows": 3})),
        ("home.insertRows", json!({"range": "3:4"})),
        ("home.insertRows", json!({"rows": "Sheet2!3:4"})),
        ("home.insertCells", json!({"range": "A1", "shift": "row"})),
        ("home.insertCells", json!({"range": "A1"})),
        ("home.deleteCells", json!({"range": "Sheet2!A1", "shift": "up"})),
        ("home.bold", json!({"range": 5})),
        ("home.formatCells", json!({"range": "A1"})),
        ("home.formatCells", json!({"range": "A1", "style": {"dxf_stated": {}}})),
        ("home.conditionalFormat", json!({"range": "A1"})),
        ("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "errors", "path": "x"}})),
        ("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "errors", "style": {"protection": {"hidden": true}}}})),
        ("data.sort", json!({"range": "A1:B3"})),
    ] {
        refused("engine.execute", json!({"command": id, "params": params}));
    }
    assert_eq!(state(&book), before);
    assert_eq!(reply(book.agent_call("ping", json!({}), None, &folder())).unwrap(), json!("pong"));
    let list = reply(book.agent_call("engine.commands", json!({"search": "insertRows"}), None, &folder())).unwrap();
    assert_eq!(list, json!([{"id": "home.insertRows", "label": "Insert Sheet Rows", "params": "rows, count, sheet"}]));
}

// ---- two sides

#[test]
fn reads_and_selections_add_no_step_and_do_not_move_the_person() {
    let mut book = two_sheets();
    book.set_selection(sel("B2:B3"));
    let before = state(&book);
    ok(&mut book, "selection.set", json!({"range": "Sheet2!C3:D4"}));
    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet1"}));
    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    ok(&mut book, "cell.get", json!({"cell": "A1"}));
    let after = state(&book);
    assert_eq!(State { agent: before.agent.clone(), ..after }, before);
    assert_eq!(agent_at(&book), (uid(&book, "Sheet2"), "C3:D4".into()));
}

#[test]
fn each_command_is_one_step_and_keeps_both_selections() {
    let mut book = two_sheets();
    book.set_selection(sel("B2:B3"));
    let steps = state(&book).undo.len();
    ok(&mut book, "selection.set", json!({"range": "D5"}));
    ok(&mut book, "cell.set", json!({"input": "x"}));
    assert_eq!(value(&book, "Sheet1", "D5"), Value::text("x"));
    ok(&mut book, "range.setValues", json!({"range": "Sheet2!A1", "values": [[1, 2]]}));
    assert_eq!(state(&book).undo[steps..], ["AI: cell.set", "AI: range.setValues"]);
    assert_eq!(book.selection(), &sel("B2:B3"));
    assert_eq!(book.sheet().name, "Sheet1");
    assert_eq!(agent_at(&book), (uid(&book, "Sheet1"), "D5".into()));
    assert!(book.take_ui_requests().is_empty());
}

/// The person on Sheet1 at C5:D6, the agent on Sheet1 at B5.
fn placed() -> Book {
    let mut book = two_sheets();
    book.set_selection(sel("C5:D6"));
    ok(&mut book, "selection.set", json!({"range": "B5"}));
    book
}

#[test]
fn inserting_and_deleting_moves_both_selections() {
    for (id, params, person, agent) in [
        ("home.insertRows", json!({"rows": "2:3"}), "C7:D8", "B7"),
        ("home.insertRows", json!({"rows": "2", "count": 3}), "C8:D9", "B8"),
        ("home.insertRows", json!({"rows": "6"}), "C5:D7", "B5"),
        ("home.deleteRows", json!({"rows": "1:2"}), "C3:D4", "B3"),
        ("home.deleteRows", json!({"rows": "1,3"}), "C3:D4", "B3"),
        ("home.deleteRows", json!({"rows": "5"}), "C5:D5", "B5"),
        ("home.insertColumns", json!({"cols": "A"}), "D5:E6", "C5"),
        ("home.deleteColumns", json!({"cols": "A"}), "B5:C6", "A5"),
        ("home.insertCells", json!({"range": "B1:B2", "shift": "down"}), "C5:D6", "B7"),
        ("home.insertCells", json!({"range": "A5:A6", "shift": "right"}), "D5:E6", "C5"),
        ("home.deleteCells", json!({"range": "B1", "shift": "up"}), "C5:D6", "B4"),
        ("home.deleteCells", json!({"range": "A5:A6", "shift": "left"}), "B5:C6", "A5"),
    ] {
        let mut book = placed();
        ok(&mut book, id, params.clone());
        assert_eq!((book.selection().a1(), agent_at(&book).1), (person.to_string(), agent.to_string()), "{id} {params}");
    }
    // Another sheet's rows move neither.
    let mut book = placed();
    ok(&mut book, "home.insertRows", json!({"rows": "1", "sheet": "Sheet2"}));
    assert_eq!((book.selection().a1(), agent_at(&book).1), ("C5:D6".into(), "B5".into()));
}

#[test]
fn the_selections_move_as_formula_references_do() {
    for (id, params) in [
        ("home.insertRows", json!({"rows": "3:4"})),
        ("home.deleteRows", json!({"rows": "2:3,6"})),
        ("home.insertColumns", json!({"cols": "B:C"})),
        ("home.deleteColumns", json!({"cols": "A,C"})),
        ("home.insertCells", json!({"range": "B2:D3", "shift": "down"})),
        ("home.insertCells", json!({"range": "B2:C9", "shift": "right"})),
        ("home.deleteCells", json!({"range": "B2:D3", "shift": "up"})),
        ("home.deleteCells", json!({"range": "B2:C9", "shift": "left"})),
        // Written backwards.
        ("home.insertRows", json!({"rows": "4:3"})),
        ("home.deleteRows", json!({"rows": "3:2"})),
        ("home.insertColumns", json!({"cols": "C:B"})),
        ("home.deleteColumns", json!({"cols": "C:B"})),
    ] {
        for range in ["C5:D8", "B2:B2", "A1:F9"] {
            let mut book = two_sheets();
            book.set_selection(sel(range));
            user(&mut book, "cell.set", json!({"cell": "Sheet2!A1", "input": format!("=SUM(Sheet1!{range})")}));
            ok(&mut book, id, params.clone());
            let engine = formula(&book, "Sheet2", "A1").unwrap();
            if !engine.contains("#REF") {
                let moved = engine.trim_end_matches(')').rsplit(['!', '(']).next().unwrap().to_string();
                assert_eq!(RangeRef::parse(&moved), Some(book.selection().current()), "{id} {params} {range}: {engine}");
            }
        }
    }
}

#[test]
fn sheets_come_and_go_around_both_sides() {
    let mut book = two_sheets();
    book.set_selection(sel("C5"));
    ok(&mut book, "selection.set", json!({"range": "Sheet2!B2"}));
    let (first, second) = (uid(&book, "Sheet1"), uid(&book, "Sheet2"));

    ok(&mut book, "sheet.rename", json!({"sheet": "Sheet1", "name": "Số"}));
    ok(&mut book, "sheet.move", json!({"sheet": "Số", "to": 1}));
    assert_eq!((book.sheet().uid.get(), book.selection().a1()), (first, "C5".into()));
    assert_eq!(agent_at(&book).1, "B2");

    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    ok(&mut book, "home.insertSheet", json!({"name": "New", "before": 0}));
    assert_eq!((book.sheet().uid.get(), book.selection().a1()), (first, "C5".into()));
    assert_eq!(agent_at(&book).0, uid(&book, "New"));

    // Deleting another sheet leaves the agent where it is.
    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    ok(&mut book, "home.deleteSheet", json!({"sheet": "New"}));
    assert_eq!(agent_at(&book), (second, "B2".into()));

    // Its own sheet gone: it has to pick one, and nothing else runs.
    user(&mut book, "home.deleteSheet", json!({"sheet": "Sheet2"}));
    assert_eq!(book.agent_selection(), None);
    let before = state(&book);
    let e = call(&mut book, "cell.set", json!({"cell": "A1", "input": 1})).unwrap_err();
    assert!(e.contains("sheet.activate") && e.contains("Số"), "{e}");
    assert_eq!(state(&book), before);
    ok(&mut book, "sheet.activate", json!({"sheet": "Số"}));
    ok(&mut book, "cell.set", json!({"cell": "A9", "input": 1}));

    // The person's own sheet deleted by the agent: they see a neighbour.
    user(&mut book, "home.insertSheet", json!({"name": "Mine"}));
    ok(&mut book, "home.deleteSheet", json!({"sheet": "Mine"}));
    assert_eq!(book.sheet().name, "Số");

    // Never a hidden one, which no tab stands for; and the last visible sheet stays.
    for name in ["Mine", "Hidden", "Last"] {
        let end = book.workbook().sheets.len();
        user(&mut book, "home.insertSheet", json!({"name": name, "before": end}));
    }
    user(&mut book, "sheet.hide", json!({"sheet": "Hidden"}));
    user(&mut book, "sheet.activate", json!({"sheet": "Mine"}));
    ok(&mut book, "home.deleteSheet", json!({"sheet": "Mine"}));
    assert_eq!(book.sheet().name, "Last");
    ok(&mut book, "home.deleteSheet", json!({"sheet": "Last"}));
    assert_eq!(book.sheet().name, "Số");
    let before = state(&book);
    call(&mut book, "home.deleteSheet", json!({"sheet": "Số"})).unwrap_err();
    assert_eq!(state(&book), before);
}

#[test]
fn takes_the_persons_selection_when_asked() {
    let mut book = two_sheets();
    user(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    book.set_selection(sel("B3:C4"));
    let out = ok(&mut book, "nghien.takeUserSelection", json!({}));
    assert_eq!(out, json!({"sheet": "Sheet2", "selection": "B3:C4", "active": "B3"}));
    assert_eq!(agent_at(&book), (uid(&book, "Sheet2"), "B3:C4".into()));
    book.clear_agent();
    assert_eq!(book.agent_selection(), None);
}

#[test]
fn each_side_has_its_own_clipboard() {
    let mut book = two_sheets();
    user(&mut book, "edit.copy", json!({"range": "B1"}));
    // The agent has copied nothing, whatever the person has.
    assert!(call(&mut book, "edit.paste", json!({"at": "D1"})).is_err());
    let copied = ok(&mut book, "edit.copy", json!({"range": "B2"}));
    assert_eq!(copied, json!({"range": "B2"}));
    user(&mut book, "edit.paste", json!({"at": "E1"}));
    assert_eq!(value(&book, "Sheet1", "E1"), Value::Number(2.0));
    ok(&mut book, "edit.paste", json!({"at": "F1"}));
    assert_eq!(value(&book, "Sheet1", "F1"), Value::Number(1.0));

    // A pending cut of the person's is dropped once the agent has changed the workbook.
    user(&mut book, "edit.cut", json!({"range": "A1"}));
    ok(&mut book, "cell.get", json!({"cell": "A1"}));
    assert!(book.session().clipboard.is_some());
    ok(&mut book, "home.insertRows", json!({"rows": "1"}));
    assert!(book.session().clipboard.is_none());
    // Moving a range does not lose what the agent copied (inserting rows did, as for the person).
    assert!(call(&mut book, "edit.paste", json!({"at": "G1"})).is_err());
    ok(&mut book, "edit.copy", json!({"range": "B3"}));
    ok(&mut book, "range.move", json!({"range": "A2", "to": "H9"}));
    ok(&mut book, "edit.paste", json!({"at": "G1"}));
    assert_eq!(value(&book, "Sheet1", "G1"), Value::Number(1.0));
}

// ---- undo

#[test]
fn undoing_an_agents_step_does_not_move_the_person() {
    let mut book = two_sheets();
    ok(&mut book, "cell.set", json!({"cell": "Sheet2!D4", "input": 7}));
    ok(&mut book, "home.insertRows", json!({"rows": "1", "sheet": "Sheet1"}));
    book.activate_sheet(1).unwrap();
    book.activate_sheet(0).unwrap();
    book.set_selection(sel("C9"));
    let mine = (book.sheet().uid.get(), sel("C9"));
    for _ in 0..2 {
        book.undo().unwrap();
        assert_eq!((book.sheet().uid.get(), book.selection().clone()), mine);
    }
    assert_eq!(value(&book, "Sheet2", "D4"), Value::Empty);
    for _ in 0..2 {
        book.redo().unwrap();
        assert_eq!((book.sheet().uid.get(), book.selection().clone()), mine);
    }
    assert_eq!(value(&book, "Sheet2", "D4"), Value::Number(7.0));
}

#[test]
fn the_agents_turn_is_undone_as_one() {
    let mut book = two_sheets();
    assert!(!book.can_undo_agent_turn());
    type_in(&mut book, "D1", "mine");
    ok(&mut book, "cell.set", json!({"cell": "E1", "input": 1}));
    ok(&mut book, "cell.get", json!({"cell": "E1"}));
    ok(&mut book, "home.bold", json!({"range": "E1"}));
    ok(&mut book, "home.insertRows", json!({"rows": "1"}));
    assert!(book.can_undo_agent_turn());
    book.set_selection(sel("C9"));
    book.undo_agent_turn().unwrap();
    assert_eq!(value(&book, "Sheet1", "E1"), Value::Empty);
    assert_eq!(value(&book, "Sheet1", "D1"), Value::text("mine"));
    assert_eq!(book.selection(), &sel("C9"));
    assert!(!book.can_undo_agent_turn());
}

#[test]
fn the_persons_edit_ends_the_turn() {
    let mut book = two_sheets();
    ok(&mut book, "cell.set", json!({"cell": "E1", "input": 1}));
    type_in(&mut book, "D1", "mine");
    assert!(!book.can_undo_agent_turn());
    assert!(book.undo_agent_turn().is_err());
    ok(&mut book, "cell.set", json!({"cell": "E2", "input": 2}));
    book.undo_agent_turn().unwrap();
    // Only what came after the person's edit.
    assert_eq!(value(&book, "Sheet1", "E2"), Value::Empty);
    assert_eq!(value(&book, "Sheet1", "E1"), Value::Number(1.0));
    assert_eq!(value(&book, "Sheet1", "D1"), Value::text("mine"));
}

#[test]
fn the_turn_follows_a_save_under_a_new_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = two_sheets();
    ok(&mut book, "cell.set", json!({"cell": "E1", "input": 1}));
    ok(&mut book, "cell.set", json!({"cell": "E2", "input": 2}));
    let saved = book.save_job(&dir.path().join("new.xlsx")).run().unwrap();
    book.saved(saved);
    assert!(!book.dirty() && book.can_undo_agent_turn());
    ok(&mut book, "cell.set", json!({"cell": "E3", "input": 3}));
    book.undo_agent_turn().unwrap();
    for cell in ["E1", "E2", "E3"] {
        assert_eq!(value(&book, "Sheet1", cell), Value::Empty, "{cell}");
    }
}

#[test]
fn a_turn_longer_than_the_history_cannot_be_undone() {
    let mut book = Book::blank();
    for i in 0..100 {
        ok(&mut book, "cell.set", json!({"cell": "A1", "input": i}));
    }
    assert!(book.can_undo_agent_turn());
    ok(&mut book, "cell.set", json!({"cell": "A1", "input": 100}));
    assert!(!book.can_undo_agent_turn());
    assert!(book.undo_agent_turn().is_err());
}

// ---- the cell being edited

#[test]
fn what_the_person_is_typing_over_is_left_alone() {
    let mut book = two_sheets();
    ok(&mut book, "selection.set", json!({"range": "D1"}));
    user(&mut book, "cell.set", json!({"cell": "C9", "input": "for redo"}));
    book.undo().unwrap();
    book.set_selection(sel("B2"));
    let draft = book.begin(at("B2"), false).unwrap();
    for (id, params) in [
        ("cell.set", json!({"cell": "B2", "input": 9})),
        ("home.bold", json!({"range": "B2"})),
        ("edit.clearAll", json!({"range": "A1:C3"})),
        ("home.insertRows", json!({"rows": "1"})),
        ("home.deleteColumns", json!({"cols": "A"})),
        ("home.insertCells", json!({"range": "B1", "shift": "down"})),
        ("data.sort", json!({"range": "A1:B3", "keys": [{"column": "A"}], "header": false})),
        ("home.mergeCells", json!({"range": "B2:C2"})),
        ("home.deleteSheet", json!({"sheet": "Sheet1"})),
        ("range.move", json!({"range": "B2", "to": "H1"})),
    ] {
        let before = state(&book);
        let e = call_with(&mut book, id, params.clone(), Some(&draft), &folder()).expect_err(id);
        assert!(e.contains("đang soạn ô B2"), "{id}: {e}");
        assert_eq!(state(&book), before, "{id} {params}");
    }
    // Elsewhere is fine, and so is a row below.
    call_with(&mut book, "cell.set", json!({"cell": "D1", "input": 1}), Some(&draft), &folder()).unwrap();
    call_with(&mut book, "home.insertRows", json!({"rows": "3"}), Some(&draft), &folder()).unwrap();
    call_with(&mut book, "home.insertRows", json!({"rows": "1", "sheet": "Sheet2"}), Some(&draft), &folder()).unwrap();
}

#[test]
fn an_empty_cell_being_typed_into_cannot_be_moved() {
    let mut book = two_sheets();
    let draft = book.begin(at("F5"), true).unwrap();
    assert!(call_with(&mut book, "home.insertRows", json!({"rows": "1"}), Some(&draft), &folder()).is_err());
    assert!(call_with(&mut book, "home.insertColumns", json!({"cols": "A"}), Some(&draft), &folder()).is_err());
}

#[test]
fn a_formula_is_compared_as_written() {
    let mut book = two_sheets();
    type_in(&mut book, "C1", "=B1*2");
    let draft = book.begin(at("C1"), false).unwrap();
    call_with(&mut book, "cell.set", json!({"cell": "B1", "input": 5}), Some(&draft), &folder()).unwrap();
    assert_eq!(value(&book, "Sheet1", "C1"), Value::Number(10.0));
}

// ---- values

#[test]
fn values_read_the_same_in_every_region() {
    // The engine does not read `Workbook.region` when text is typed: the person's own "1,5" stays
    // text in de-DE too. If this starts to fail, the comparison below starts to mean something.
    let mut person = Book::blank();
    type_in(&mut person, "Z1", "1");
    Arc::make_mut(&mut person.session_mut().active_mut().unwrap().wb).region = gridcraft_core::region::find("de-DE").unwrap();
    type_in(&mut person, "A1", "1,5");
    assert_eq!(value(&person, "Sheet1", "A1"), Value::text("1,5"));

    let mut outcomes = Vec::new();
    for region in ["de-DE", "en-US"] {
        let mut book = Book::blank();
        let region = gridcraft_core::region::find(region).unwrap();
        user(&mut book, "cell.set", json!({"cell": "Z1", "input": "1"}));
        let doc = book.session_mut().active_mut().unwrap();
        Arc::make_mut(&mut doc.wb).region = region;
        ok(
            &mut book,
            "range.setValues",
            json!({"range": "A1", "values": [[-1234.5, "-1234.5", "1e6", "2026-12-05", "2026-12-05T08:30", "=A1*2", "00123", "'5/12/2026", "Hà Nội", true, null]]}),
        );
        ok(&mut book, "cell.set", json!({"cell": "A2", "input": "1.5"}));
        ok(&mut book, "selection.set", json!({"range": "M1"}));
        ok(&mut book, "cell.set", json!({"input": 2.25}));
        ok(&mut book, "range.fill", json!({"range": "A3:B3", "input": 1234.5}));
        ok(&mut book, "range.fill", json!({"range": "C3", "input": "00123"}));
        ok(&mut book, "cell.set", json!({"cell": "D3", "input": "x"}));
        ok(&mut book, "edit.replace", json!({"what": "x", "with": "00123", "wholeCell": true}));
        ok(&mut book, "range.setValues", json!({"range": "A4", "values": [["1,5", "=1"]], "parse": false}));
        let wb = book.workbook().clone();
        let sheet = wb.sheet(0).unwrap();
        let cells: Vec<(Value, String)> =
            ["A1", "B1", "C1", "D1", "E1", "F1", "G1", "H1", "I1", "J1", "K1", "A2", "A3", "B3", "C3", "D3", "A4", "B4", "M1"]
                .iter()
                .map(|c| (sheet.value(at(c)), wb.styles.get(sheet.style_id(at(c))).num_fmt.as_str().to_string()))
                .collect();
        outcomes.push(cells);
    }
    assert_eq!(outcomes[0], outcomes[1]);
    let v: Vec<Value> = outcomes[0].iter().map(|(v, _)| v.clone()).collect();
    assert_eq!(v[..3], [Value::Number(-1234.5), Value::Number(-1234.5), Value::Number(1e6)]);
    assert_eq!(v[3], Value::Number(46361.0));
    assert_eq!(v[4], Value::Number(46361.0 + 8.5 / 24.0));
    assert_eq!(v[5..10], [Value::Number(-2469.0), Value::text("00123"), Value::text("5/12/2026"), Value::text("Hà Nội"), Value::Bool(true)]);
    assert_eq!(v[12..16], [Value::Number(1234.5), Value::Number(1234.5), Value::text("00123"), Value::text("00123")]);
    assert_eq!(v[16..], [Value::text("1,5"), Value::Number(1.0), Value::Number(2.25)]);
    assert_ne!(outcomes[0][3].1, "General", "a date gets a date format");
}

#[test]
fn what_a_region_could_read_two_ways_is_refused() {
    let mut book = Book::blank();
    let before = state(&book);
    for text in
        ["5/12/2026", "1,5", "1.000.000", "1,234.5", "12%", "$5", "08:30", "1/2", "+84912345678", "(5)", "0912 345 678", "2026-02-30", "Jan 5, 2026"]
    {
        let e = call(&mut book, "cell.set", json!({"cell": "A1", "input": text})).expect_err(text);
        assert!(e.contains('\'') || e.contains("2026-12-05"), "{text}: {e}");
        assert!(call(&mut book, "range.setValues", json!({"range": "A1", "values": [["ok", text]]})).is_err(), "{text}");
        assert!(call(&mut book, "range.fill", json!({"range": "A1", "input": text})).is_err(), "{text}");
        assert!(call(&mut book, "edit.replace", json!({"what": "a", "with": text})).is_err(), "{text}");
    }
    assert_eq!(state(&book).undo, before.undo);
    assert!(!book.dirty());
}

// ---- references out of the workbook

const OUT: [&str; 6] = ["='[x.xlsx]S'!A1", "='/Users/ai/[x.xlsx]S'!A1", "=x.xlsx!Name", "=SUM(Nope!A1:B2)", "=Sheet1:Nope!A1", "+Nope!A1"];

#[test]
fn no_command_may_add_a_reference_out_of_the_workbook() {
    let mut book = two_sheets();
    for f in OUT {
        for (id, params) in [
            ("cell.set", json!({"cell": "D1", "input": f})),
            ("range.setValues", json!({"range": "D1", "values": [["a", f]]})),
            ("range.fill", json!({"range": "D1:D3", "input": f})),
            ("formulas.evaluate", json!({"formula": f})),
            ("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "expression", "formula": f}})),
        ] {
            let before = state(&book);
            call(&mut book, id, params.clone()).expect_err(&format!("{id} {params}"));
            assert_eq!(state(&book), before, "{id} {params}");
        }
    }
    for f in ["=cmd|'/c calc'!A0", "=[1]Sheet1!A1", "=MSEXCEL|'x'!A0"] {
        assert!(call(&mut book, "cell.set", json!({"cell": "D1", "input": f})).is_err(), "{f}");
        assert_eq!(value(&book, "Sheet1", "D1"), Value::Empty, "{f}");
        assert!(call(&mut book, "formulas.evaluate", json!({"formula": f})).is_err(), "{f}");
    }
    // Text made into a formula, or two formulas' parts put together.
    ok(&mut book, "cell.set", json!({"cell": "D1", "input": "'#Nope!A1"}));
    assert!(call(&mut book, "edit.replace", json!({"what": "#", "with": "="})).is_err());
    ok(&mut book, "cell.set", json!({"cell": "D2", "input": "=Sheet2!A1"}));
    assert!(call(&mut book, "edit.replace", json!({"what": "Sheet2", "with": "Nope"})).is_err());
    ok(&mut book, "insert.table", json!({"range": "A1:B3", "header": false, "name": "T"}));
    ok(&mut book, "table.totalRow", json!({"table": "T", "on": true}));
    // Takes the name of a function only: anything else is a sum, never a formula of the caller's.
    ok(&mut book, "table.totalFunction", json!({"table": "T", "column": "Column2", "function": "=Nope!A1"}));
    assert!(formula(&book, "Sheet1", "B5").unwrap().starts_with("SUBTOTAL("));
}

#[test]
fn a_reference_the_file_had_stays_but_is_not_copied() {
    let mut book = two_sheets();
    type_in(&mut book, "D1", "='[x.xlsx]S'!A1");
    user(&mut book, "home.conditionalFormat", json!({"range": "B1", "rule": {"type": "expression", "formula": "=Nope!A1>0"}}));
    // Editing elsewhere, and moving the reference, are fine.
    ok(&mut book, "cell.set", json!({"cell": "E1", "input": 1}));
    ok(&mut book, "home.insertRows", json!({"rows": "1"}));
    ok(&mut book, "range.move", json!({"range": "D2", "to": "D9"}));
    ok(&mut book, "home.clearRules", json!({"range": "H1"}));
    ok(&mut book, "data.sort", json!({"range": "A2:B4", "keys": [{"column": "A"}], "header": false}));
    ok(&mut book, "edit.copy", json!({"range": "D9"}));
    for (id, params) in [
        ("edit.paste", json!({"at": "F12"})),
        ("edit.pasteSpecial", json!({"at": "F12", "what": "formulas"})),
        ("range.fill", json!({"range": "F1", "input": "='[x.xlsx]S'!$A$1"})),
        ("edit.fillDown", json!({"range": "D9:D10"})),
        ("edit.fillRight", json!({"range": "D9:E9"})),
        ("edit.autoFill", json!({"source": "D9", "to": "D9:D12"})),
        ("sheet.move", json!({"sheet": "Sheet1", "to": 2, "copy": true})),
    ] {
        let before = state(&book);
        let e = call(&mut book, id, params.clone()).expect_err(id);
        assert!(e.contains("trỏ ra ngoài"), "{id}: {e}");
        assert_eq!(state(&book), before, "{id}");
    }
}

#[test]
fn text_that_only_looks_like_a_link_stays_text_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    for (cell, text) in [("A1", "+cmd|'/c calc'!A0"), ("A2", "-2+3+cmd|'/c calc'!A0"), ("A3", "'=cmd|'/c calc'!A0"), ("A4", "@cmd|x!A0")] {
        ok(&mut book, "cell.set", json!({"cell": cell, "input": text}));
    }
    let path = dir.path().join("t.xlsx");
    let saved = book.save_job(&path).run().unwrap();
    book.saved(saved);
    let back = Book::open(&path).unwrap();
    for cell in ["A1", "A2", "A3", "A4"] {
        let sheet = back.sheet();
        assert!(sheet.cell(at(cell)).unwrap().formula.is_none(), "{cell}");
        assert!(sheet.value(at(cell)).is_text(), "{cell}");
    }
}

// ---- functions that reach outside

/// Formulas that call out, or call something unknown, and the function each is refused for.
const CALLS: [(&str, &str); 16] = [
    ("=WEBSERVICE(\"http://x\")", "WEBSERVICE"),
    ("+webservice(A1)", "WEBSERVICE"),
    ("=_xlfn.WEBSERVICE(A1)", "WEBSERVICE"),
    ("=_xlfn._xlws.WebService(A1)", "WEBSERVICE"),
    ("=_xldudf_WEBSERVICE(A1)", "WEBSERVICE"),
    ("=MAP(A1:A2,WEBSERVICE)", "WEBSERVICE"),
    ("=MAP(A1:A2,_xlfn.WEBSERVICE)", "WEBSERVICE"),
    ("=LET(image,1,image)", "IMAGE"),
    ("=SUM(1,HYPERLINK(\"http://x\",\"x\"))", "HYPERLINK"),
    ("=CUBEVALUE(\"c\",\"m\")", "CUBEVALUE"),
    ("=REGISTER.ID(\"a\",\"b\")", "REGISTER.ID"),
    ("=EVIL(1)", "EVIL"),
    ("=LET(EVIL,1,0)+EVIL(1)", "EVIL"),
    ("=LAMBDA(f,f(1))(2)+f(1)", "F"),
    ("=(EVIL)(1)", "EVIL"),
    ("=_xludf.SUM(A1)", "_xludf.SUM"),
];

#[test]
fn no_command_may_add_a_function_that_reaches_outside() {
    let mut book = two_sheets();
    for (f, name) in CALLS {
        for (id, params) in [
            ("cell.set", json!({"cell": "D1", "input": f})),
            ("range.setValues", json!({"range": "D1", "values": [["a", f]]})),
            ("range.fill", json!({"range": "D1:D3", "input": f})),
            ("formulas.evaluate", json!({"formula": f})),
            ("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "expression", "formula": f}})),
        ] {
            let before = state(&book);
            let e = call(&mut book, id, params.clone()).expect_err(&format!("{id} {params}"));
            assert!(e.contains(&format!("Hàm {name} bị từ chối")), "{id} {f}: {e}");
            assert_eq!(state(&book), before, "{id} {params}");
        }
    }
    // An unknown name handed on to be called.
    for f in ["=LET(f,EVIL,f(1))", "=MAP(A1:A2,EVIL)", "=Sheet1!EVIL"] {
        for (id, params) in [("cell.set", json!({"cell": "D1", "input": f})), ("formulas.evaluate", json!({"formula": f}))] {
            let e = call(&mut book, id, params).expect_err(f);
            assert!(e.contains("EVIL"), "{id} {f}: {e}");
        }
        assert_eq!(value(&book, "Sheet1", "D1"), Value::Empty, "{f}");
    }
    user(&mut book, "formulas.defineName", json!({"name": "Rate", "refersTo": "=Sheet1!$B$1"}));
    user(&mut book, "insert.table", json!({"range": "H1:I3", "header": false, "name": "Sales"}));
    for f in ["=Rate*2", "=Sheet1!Rate", "=ROWS(Sales)", "=MAP(A1:A2,LAMBDA(v,v))", "=REDUCE(0,B1:B3,SUM)"] {
        ok(&mut book, "cell.set", json!({"cell": "E2", "input": f}));
    }
    for f in ["=LET(f,LAMBDA(x,x+1),f(1))", "=LAMBDA(x,[y],x)(1)", "=LET(_xlpm.a,2,_xlfn.XLOOKUP(_xlpm.a,A1:A3,B1:B3,0))"] {
        ok(&mut book, "cell.set", json!({"cell": "E1", "input": f}));
    }
}

#[test]
fn every_function_the_engine_has_may_be_used_unless_it_reaches_outside() {
    let reaching = ["HYPERLINK", "WEBSERVICE", "IMAGE", "RTD", "CALL", "REGISTER", "REGISTER.ID", "STOCKHISTORY", "TRANSLATE", "DETECTLANGUAGE"];
    let mut book = Book::blank();
    let names = gridcraft_engine::calc::SPECIAL_FUNCTIONS.iter().copied();
    let listed = ok(&mut book, "formulas.functions", json!({}));
    let listed: Vec<String> = listed.to_string().split('"').filter(|w| gridcraft_engine::calc::is_known_function(w)).map(Into::into).collect();
    assert!(listed.len() > 300, "{}", listed.len());
    for name in names.chain(listed.iter().map(String::as_str)).filter(|n| !reaching.contains(n) && !n.starts_with("CUBE")) {
        let done = call(&mut book, "formulas.evaluate", json!({"formula": format!("={name}(1)")}));
        assert!(!done.is_err_and(|e| e.contains("bị từ chối")), "{name}");
    }
}

#[test]
fn text_put_together_into_a_call_out_is_refused() {
    let mut book = two_sheets();
    ok(&mut book, "cell.set", json!({"cell": "D1", "input": "'=WEB#(1)"}));
    assert!(call(&mut book, "edit.replace", json!({"what": "#", "with": "SERVICE"})).is_err());
    ok(&mut book, "cell.set", json!({"cell": "D1", "input": "'=WEBSERVICX(1)"}));
    let before = state(&book);
    let e = call(&mut book, "edit.replace", json!({"what": "X(", "with": "E("})).unwrap_err();
    assert!(e.contains("Hàm WEBSERVICE"), "{e}");
    assert_eq!(state(&book), before);
}

#[test]
fn a_call_out_the_file_had_stays_but_is_not_copied_or_changed() {
    let mut book = two_sheets();
    type_in(&mut book, "D1", "=WEBSERVICE(A1)");
    // Editing elsewhere, and moving the call or what it reads, are fine.
    ok(&mut book, "cell.set", json!({"cell": "E5", "input": 1}));
    ok(&mut book, "home.insertRows", json!({"rows": "1"}));
    ok(&mut book, "home.insertColumns", json!({"cols": "A"}));
    ok(&mut book, "range.move", json!({"range": "B2", "to": "H9"}));
    ok(&mut book, "sheet.rename", json!({"sheet": "Sheet1", "name": "Data"}));
    assert_eq!(formula(&book, "Data", "E2").unwrap(), "WEBSERVICE(H9)");
    ok(&mut book, "edit.copy", json!({"range": "E2"}));
    for (id, params) in [
        ("edit.paste", json!({"at": "F12"})),
        ("edit.pasteSpecial", json!({"at": "F12", "what": "formulas"})),
        ("edit.fillDown", json!({"range": "E2:E3"})),
        ("edit.autoFill", json!({"source": "E2", "to": "E2:E4"})),
        ("cell.set", json!({"cell": "E2", "input": "=WEBSERVICE(A1)"})),
        ("edit.replace", json!({"what": "H9", "with": "A1"})),
        ("sheet.move", json!({"sheet": "Data", "to": 2, "copy": true})),
    ] {
        let before = state(&book);
        let e = call(&mut book, id, params.clone()).expect_err(id);
        assert!(e.contains("Hàm WEBSERVICE"), "{id}: {e}");
        assert_eq!(state(&book), before, "{id}");
    }
}

#[test]
fn a_defined_name_that_calls_out_may_not_be_used_anew() {
    let mut book = two_sheets();
    user(&mut book, "formulas.defineName", json!({"name": "Fetch", "refersTo": "=LAMBDA(u,WEBSERVICE(u))"}));
    user(&mut book, "formulas.defineName", json!({"name": "Twice", "refersTo": "=LAMBDA(u,u*2)"}));
    for f in ["=Fetch(\"x\")", "=fetch(\"x\")", "=MAP(A1:A2,Fetch)", "=Sheet1!Fetch"] {
        assert!(call(&mut book, "cell.set", json!({"cell": "D1", "input": f})).is_err(), "{f}");
        assert!(call(&mut book, "formulas.evaluate", json!({"formula": f})).is_err(), "{f}");
    }
    ok(&mut book, "cell.set", json!({"cell": "D1", "input": "=Twice(2)"}));
}

#[test]
fn a_name_that_calls_itself_is_judged_by_what_it_holds() {
    let mut book = two_sheets();
    for (name, body) in [
        ("Fib", "=LAMBDA(n,IF(n<2,n,Fib(n-1)+Fib(n-2)))"),
        ("Out", "=LAMBDA(n,IF(n<1,WEBSERVICE(\"u\"),Out(n-1)))"),
        ("Ping", "=LAMBDA(n,IF(n<1,WEBSERVICE(\"u\"),Pong(n-1)))"),
        ("Pong", "=LAMBDA(n,Ping(n))"),
    ] {
        user(&mut book, "formulas.defineName", json!({"name": name, "refersTo": body}));
    }
    for f in ["=Fib(5)", "=MAP(B1:B2,Fib)"] {
        ok(&mut book, "cell.set", json!({"cell": "D1", "input": f}));
        ok(&mut book, "formulas.evaluate", json!({"formula": f}));
    }
    ok(&mut book, "edit.fillDown", json!({"range": "D1:D3"}));
    // The second formula asks again after the first has resolved the cycle.
    for f in ["=Out(1)", "=Ping(1)+Pong(1)", "=Pong(1)"] {
        assert!(call(&mut book, "cell.set", json!({"cell": "E1", "input": f})).is_err(), "{f}");
    }
}

#[test]
fn reordering_rows_keeps_what_the_file_had() {
    // The keys of the three rows; the last one, which holds the calls, has to move.
    for (id, keys, params) in [
        ("data.sort", ["b", "b", "a"], json!({"range": "F1:I3", "keys": [{"column": "F"}], "header": false})),
        ("data.sortAscending", ["b", "b", "a"], json!({"range": "F1:I3", "column": "F"})),
        ("data.sortDescending", ["a", "a", "b"], json!({"range": "F1:I3", "column": "F"})),
        ("data.removeDuplicates", ["b", "b", "a"], json!({"range": "F1:I3", "columns": ["F"], "header": false})),
    ] {
        let mut book = two_sheets();
        user(&mut book, "range.setValues", json!({"range": "F1", "values": keys.map(|k| [k])}));
        type_in(&mut book, "G3", "=WEBSERVICE(A3)");
        type_in(&mut book, "H3", "=ADDIN(A3)");
        user(&mut book, "python.set", json!({"cell": "I3", "code": "xl(\"A3\")"}));
        ok(&mut book, id, params);
        assert!(formula(&book, "Sheet1", "G3").is_none(), "{id} did not move the call");
    }
}

#[test]
fn literal_words_in_rules_are_not_names() {
    let mut book = two_sheets();
    for rule in [
        json!({"type": "cellIs", "operator": "equal", "value": "Closed"}),
        json!({"type": "cellIs", "operator": "between", "value": "low", "value2": "high"}),
        json!({"type": "containsText", "text": "Closed"}),
    ] {
        ok(&mut book, "home.conditionalFormat", json!({"range": "A1:A3", "rule": rule}));
    }
    user(&mut book, "data.validation", json!({"range": "B1", "type": "list", "formula1": "yes,no,maybe"}));
    ok(&mut book, "edit.copy", json!({"range": "B1"}));
    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    ok(&mut book, "edit.paste", json!({"at": "B1"}));
}

// ---- a formula being typed

#[test]
fn nothing_moves_under_a_formula_being_typed() {
    let mut book = two_sheets();
    ok(&mut book, "insert.table", json!({"range": "H1:I3", "header": false, "name": "T"}));
    for text in ["=A5", "  =A5", "+A5", "-A5"] {
        let mut draft = book.begin(at("B1"), true).unwrap();
        draft.ime_replace(None, text);
        for (id, params) in [
            ("home.insertRows", json!({"rows": "3"})),
            ("home.deleteRows", json!({"rows": "9"})),
            ("home.insertColumns", json!({"cols": "Z"})),
            ("home.deleteColumns", json!({"cols": "Z"})),
            ("home.insertCells", json!({"range": "A9", "shift": "down"})),
            ("home.deleteCells", json!({"range": "A9", "shift": "up"})),
            ("home.insertRows", json!({"rows": "1", "sheet": "Sheet2"})),
            ("range.move", json!({"range": "A2", "to": "F9"})),
            ("sheet.rename", json!({"sheet": "Sheet2", "name": "Other"})),
            ("home.deleteSheet", json!({"sheet": "Sheet2"})),
            ("table.rename", json!({"table": "T", "name": "U"})),
            ("table.resize", json!({"table": "T", "range": "H1:I4"})),
            ("table.convertToRange", json!({"table": "T"})),
        ] {
            let before = state(&book);
            let e = call_with(&mut book, id, params.clone(), Some(&draft), &folder()).expect_err(id);
            assert!(e.contains("đang soạn công thức ở ô B1"), "{text} {id}: {e}");
            assert_eq!(state(&book), before, "{text} {id}");
        }
        call_with(&mut book, "cell.set", json!({"cell": "D1", "input": 1}), Some(&draft), &folder()).unwrap();
    }
    // Plain words keep the old rule.
    let mut draft = book.begin(at("B1"), true).unwrap();
    draft.ime_replace(None, "a = b");
    call_with(&mut book, "home.insertRows", json!({"rows": "3"}), Some(&draft), &folder()).unwrap();
}

// ---- Python the file had

#[test]
fn python_the_file_had_may_move_but_not_be_copied_or_changed() {
    let mut book = two_sheets();
    user(&mut book, "python.set", json!({"cell": "D2", "code": "xl(\"A2\") + 1"}));
    ok(&mut book, "cell.set", json!({"cell": "E9", "input": 1}));
    ok(&mut book, "home.insertRows", json!({"rows": "1"}));
    ok(&mut book, "home.insertColumns", json!({"cols": "A"}));
    ok(&mut book, "sheet.rename", json!({"sheet": "Sheet1", "name": "Data"}));
    let code = |book: &Book, cell: &str| book.sheet().cell(at(cell)).and_then(|c| c.py.as_ref()).map(|p| p.code.clone());
    assert_eq!(code(&book, "E3").unwrap(), "xl(\"B3\") + 1");
    ok(&mut book, "edit.copy", json!({"range": "E3"}));
    for (id, params) in
        [("edit.paste", json!({"at": "G12"})), ("edit.fillDown", json!({"range": "E3:E4"})), ("edit.replace", json!({"what": "1", "with": "2"}))]
    {
        let before = state(&book);
        let e = call(&mut book, id, params.clone()).expect_err(id);
        assert!(e.contains("Python"), "{id}: {e}");
        assert_eq!(state(&book), before, "{id}");
    }
}

// ---- reads and leaks

#[test]
fn reads_are_capped() {
    let mut book = Book::blank();
    type_in(&mut book, "A1", "1");
    type_in(&mut book, "CV201", "1");
    let e = call(&mut book, "sheet.read", json!({})).unwrap_err();
    assert!(e.contains("A1:CV201"), "{e}");
    assert!(call(&mut book, "sheet.read", json!({"range": "A1:CV201"})).is_err());
    ok(&mut book, "sheet.read", json!({"range": "A1:CV200"}));
    ok(&mut book, "sheet.read", json!({"range": "A:A"}));
    assert!(reply(book.agent_call("sheet.read", json!({"range": "A1:CV201"}), None, &folder())).is_err());
    let long = "x".repeat(30_000);
    for r in 1..=40 {
        type_in(&mut book, &format!("B{r}"), &long);
    }
    let e = call(&mut book, "sheet.read", json!({"range": "B1:B40"})).unwrap_err();
    assert!(e.contains("1 MB"), "{e}");
}

#[test]
fn a_read_by_name_cannot_get_past_the_cap() {
    let mut book = Book::blank();
    type_in(&mut book, "A1", "1");
    type_in(&mut book, "CV300", "1");
    user(&mut book, "formulas.defineName", json!({"name": "Big", "refersTo": "=Sheet1!$A$1:$CV$300"}));
    user(&mut book, "insert.table", json!({"range": "A1:CV300", "header": false, "name": "Wide"}));
    for range in ["Big", "Wide", "Wide[#All]", "Sheet1!Big"] {
        let e = call(&mut book, "sheet.read", json!({"range": range})).unwrap_err();
        assert!(e.contains("không dùng tên"), "{range}: {e}");
        assert!(reply(book.agent_call("sheet.read", json!({"range": range}), None, &folder())).is_err(), "{range}");
    }
}

#[test]
fn an_evaluated_array_is_capped_like_a_read() {
    let mut book = Book::blank();
    ok(&mut book, "formulas.evaluate", json!({"formula": "=SEQUENCE(200,100)"}));
    let before = state(&book);
    let e = call(&mut book, "formulas.evaluate", json!({"formula": "=SEQUENCE(201,100)"})).unwrap_err();
    assert!(e.contains("20000"), "{e}");
    assert_eq!(state(&book), before);
}

/// A workbook saved in a folder with a name to look for.
fn filed() -> (tempfile::TempDir, Book) {
    let dir = tempfile::Builder::new().prefix("secretfolder").tempdir().unwrap();
    let mut book = two_sheets();
    type_in(&mut book, "C1", "=CELL(\"filename\",A1)");
    let path = dir.path().join("budget.xlsx");
    let saved = book.save_job(&path).run().unwrap();
    book.saved(saved);
    let book = Book::open(&path).unwrap();
    (dir, book)
}

#[test]
fn no_answer_names_the_folder() {
    let mut blank = Book::blank();
    type_in(&mut blank, "A1", "=CELL(\"filename\",A1)");
    assert_eq!(value(&blank, "Sheet1", "A1"), Value::text(""));
    let (dir, mut book) = filed();
    ok(&mut book, "formulas.evaluate", json!({"formula": "=1"}));
    user(&mut book, "formulas.calculateNow", json!({}));
    assert_eq!(value(&book, "Sheet1", "C1"), Value::text("[budget.xlsx]Sheet1"));
    ok(&mut book, "cell.set", json!({"cell": "B9", "input": "=MID(CELL(\"filename\",A1),FIND(\"]\",CELL(\"filename\",A1))+1,31)"}));
    assert_eq!(value(&book, "Sheet1", "B9"), Value::text("Sheet1"));
    let agent = dir.path().join("agent-files");
    let clean = |what: &str, out: &str| assert!(!out.contains("secretfolder"), "{what}: {out}");
    for (id, params) in [
        ("document.inspect", json!({})),
        ("sheet.read", json!({"formulas": true})),
        ("cell.get", json!({"cell": "C1"})),
        ("selection.stats", json!({})),
        ("edit.find", json!({"what": "budget", "all": true, "lookIn": "values"})),
        ("formulas.functions", json!({})),
        ("formulas.evaluate", json!({"formula": "=CELL(\"filename\",A1)"})),
        ("formulas.nameManager", json!({})),
        ("formulas.errorChecking", json!({})),
        ("formulas.tracePrecedents", json!({"cell": "C1"})),
        ("formulas.traceDependents", json!({"cell": "A1"})),
    ] {
        let out = call_with(&mut book, id, params, None, &agent).unwrap_or_else(|e| panic!("{id}: {e}"));
        clean(id, &out.to_string());
    }
    let inspect = ok(&mut book, "document.inspect", json!({}));
    assert_eq!((inspect.get("path"), &inspect["file"]), (None, &json!("budget.xlsx")));
    // What the person typed is theirs, and comes back as typed; an error names nothing.
    let secret = dir.path().join("budget.xlsx").to_string_lossy().into_owned();
    type_in(&mut book, "D1", &secret);
    assert_eq!(ok(&mut book, "cell.get", json!({"cell": "D1"}))["value"], json!(secret));
    let e = call(&mut book, "sheet.activate", json!({"sheet": secret})).unwrap_err();
    clean("an error", &e);
}

#[test]
fn the_three_resources_name_no_folder() {
    let (dir, book) = filed();
    let mut server = Server::branded(Box::new(Direct { book, dir: dir.path().join("agent-files") }), brand());
    for uri in ["gridcraft://workbook", "gridcraft://commands", "gridcraft://functions"] {
        let out = rpc(&mut server, "resources/read", json!({"uri": uri}));
        assert!(out["result"]["contents"][0]["text"].is_string(), "{out}");
        assert!(!out.to_string().contains("secretfolder"), "{uri}: {out}");
    }
}

// ---- the folder, hidden without spoiling the cells

const HIDDEN: &str = "[đã giấu thư mục]";

/// `filed`, with the folder of the workbook and where its agent's copies go.
fn hidden() -> (tempfile::TempDir, Book, String, PathBuf) {
    let (dir, book) = filed();
    let folder = dir.path().to_string_lossy().into_owned();
    let agent = dir.path().join("agent-files");
    (dir, book, folder, agent)
}

#[test]
fn a_constant_is_read_as_written() {
    let (_dir, mut book, folder, agent) = hidden();
    let path = format!("{folder}/x/a.txt");
    type_in(&mut book, "D1", &path);
    let mut get = |id: &str, params: Json| call_with(&mut book, id, params, None, &agent).unwrap();
    for params in [json!({"range": "D1"}), json!({"range": "D1", "formulas": true}), json!({"range": "D1", "formatted": true})] {
        assert_eq!(get("sheet.read", params.clone())["values"], json!([[path]]), "{params}");
    }
    let cell = get("cell.get", json!({"cell": "D1"}));
    for key in ["value", "text", "input"] {
        assert_eq!(cell[key], json!(path), "{key}");
    }
    for look in ["values", "formulas"] {
        let one = get("edit.find", json!({"what": "a.txt", "lookIn": look}));
        assert_eq!(one["value"], json!(path), "{look}");
        let all = get("edit.find", json!({"what": "a.txt", "lookIn": look, "all": true}));
        assert_eq!(all["results"][0]["value"], json!(path), "{look}");
    }
    assert_eq!(get("cell.set", json!({"cell": "D1", "input": cell["input"]}))["value"], json!(path));
    assert_eq!(value(&book, "Sheet1", "D1"), Value::text(path.as_str()));
}

#[test]
fn a_formula_keeps_its_words_and_hides_its_results() {
    let (_dir, mut book, folder, agent) = hidden();
    let written = format!("=\"{folder}/\"&D3");
    type_in(&mut book, "D2", &written);
    type_in(&mut book, "D3", "a.txt");
    // E2 gets its value by spilling.
    type_in(&mut book, "E1", "=IF(SEQUENCE(2),$D$2)");
    assert_eq!(value(&book, "Sheet1", "E2"), Value::text(format!("{folder}/a.txt").as_str()));
    let shown = format!("{HIDDEN}/a.txt");
    let mut get = |id: &str, params: Json| call_with(&mut book, id, params, None, &agent).unwrap();
    assert_eq!(get("sheet.read", json!({"range": "D2", "formulas": true}))["values"], json!([[written]]));
    for formatted in [false, true] {
        let out = get("sheet.read", json!({"range": "D2:E2", "formatted": formatted}));
        assert_eq!(out["values"], json!([[shown, shown]]), "{formatted}");
    }
    assert_eq!(get("sheet.read", json!({"range": "E2", "formulas": true}))["values"], json!([[shown]]));
    let cell = get("cell.get", json!({"cell": "D2"}));
    assert_eq!((&cell["value"], &cell["text"]), (&json!(shown), &json!(shown)));
    assert_eq!((&cell["input"], &cell["formula"]), (&json!(written), &json!(written)));
    let spilled = get("cell.get", json!({"cell": "E2"}));
    assert_eq!((&spilled["value"], &spilled["text"]), (&json!(shown), &json!(shown)));
    let results = get("edit.find", json!({"what": "a.txt", "lookIn": "values", "all": true}));
    assert!(results["results"].as_array().unwrap().iter().any(|r| r["cell"] == "D2" && r["value"] == shown.as_str()), "{results}");
    let words = get("edit.find", json!({"what": "&D3", "all": true}));
    assert_eq!(words["results"][0]["value"], json!(written));
    assert_eq!(get("formulas.evaluate", json!({"formula": "=D2"})), json!(shown));
    assert_eq!(get("formulas.evaluate", json!({"formula": "=D2:E2"})), json!([[shown, shown]]));
    assert_eq!(get("cell.set", json!({"cell": "F1", "input": "=D2"}))["value"], json!(shown));
    // An error's formula is cell content too.
    let failing = format!("=NA()&\"{folder}/y\"");
    type_in(&mut book, "F2", &failing);
    let errors = call_with(&mut book, "formulas.errorChecking", json!({}), None, &agent).unwrap();
    assert!(errors["errors"].as_array().unwrap().iter().any(|e| e["formula"] == failing.as_str()), "{errors}");
}

#[test]
fn a_reference_to_another_book_is_hidden_and_not_written_back() {
    let (_dir, mut book, folder, agent) = hidden();
    let written = format!("='{folder}/[x.xlsx]S'!A1");
    type_in(&mut book, "D4", &written);
    assert!(formula(&book, "Sheet1", "D4").is_some());
    let shown = format!("='{HIDDEN}/[x.xlsx]S'!A1");
    let mut get = |id: &str, params: Json| call_with(&mut book, id, params, None, &agent).unwrap();
    assert_eq!(get("sheet.read", json!({"range": "D4", "formulas": true}))["values"], json!([[shown]]));
    let cell = get("cell.get", json!({"cell": "D4"}));
    assert_eq!((&cell["input"], &cell["formula"]), (&json!(shown), &json!(shown)));
    assert_eq!(get("edit.find", json!({"what": "x.xlsx", "all": true}))["results"][0]["value"], json!(shown));
    let before = state(&book);
    for (id, params) in [
        ("cell.set", json!({"cell": "D4", "input": shown})),
        ("range.setValues", json!({"range": "D4", "values": [[1, shown]]})),
        ("range.fill", json!({"range": "D4:D5", "input": shown})),
        ("edit.replace", json!({"what": "x", "with": HIDDEN})),
        ("edit.find", json!({"what": HIDDEN})),
        ("formulas.evaluate", json!({"formula": shown})),
        ("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "expression", "formula": shown}})),
    ] {
        let e = call_with(&mut book, id, params, None, &agent).expect_err(id);
        assert!(e.contains("app đã giấu") && !e.contains("secretfolder"), "{id}: {e}");
    }
    let e = reply(book.agent_call("sheet.read", json!({"range": HIDDEN}), None, &agent)).unwrap_err();
    assert!(e.contains("app đã giấu"), "{e}");
    assert_eq!(state(&book), before);
    assert_eq!(formula(&book, "Sheet1", "D4"), Some(written.trim_start_matches('=').to_string()));
    let e = call(&mut book, "sheet.activate", json!({"sheet": format!("{folder}/budget.xlsx")})).unwrap_err();
    assert!(!e.contains("secretfolder"), "{e}");
    assert!(brand().instructions.contains(HIDDEN));
}

#[test]
fn a_result_held_in_a_neighbour_is_hidden_before_and_after_reopening() {
    let (dir, mut book, folder, agent) = hidden();
    type_in(&mut book, "E1", &format!("=IF(SEQUENCE(2),\"{folder}/s\")"));
    book.set_selection(sel("G1:G2"));
    user(&mut book, "cell.set", json!({"cell": "G1", "input": format!("=\"{folder}/g\"&A1:A2"), "array": true}));
    let path = dir.path().join("again.xlsx");
    let saved = book.save_job(&path).run().unwrap();
    book.saved(saved);
    let reopened = Book::open(&path).unwrap();
    for mut book in [book, reopened] {
        for cell in ["E2", "G2"] {
            assert!(value(&book, "Sheet1", cell).display().contains("secretfolder"), "{cell}");
            let read = call_with(&mut book, "sheet.read", json!({"range": cell}), None, &agent).unwrap();
            let got = call_with(&mut book, "cell.get", json!({"cell": cell}), None, &agent).unwrap();
            for out in [&read["values"][0][0], &got["value"], &got["text"]] {
                assert!(out.as_str().unwrap().starts_with(HIDDEN), "{cell}: {out}");
            }
        }
    }
}

#[test]
fn the_cell_judged_is_the_one_on_the_sheet_asked_for() {
    let (_dir, mut book, folder, agent) = hidden();
    // A constant where the agent is, a formula at the same place on the other sheet.
    type_in(&mut book, "D1", &format!("{folder}/own"));
    user(&mut book, "cell.set", json!({"cell": "Sheet2!D1", "input": format!("=\"{folder}/far\"")}));
    let shown = json!(format!("{HIDDEN}/far"));
    let mut get = |id: &str, params: Json| call_with(&mut book, id, params, None, &agent).unwrap();
    for params in [json!({"cell": "Sheet2!D1"}), json!({"cell": "D1", "sheet": 1}), json!({"cell": "D1", "sheet": "Sheet2"})] {
        assert_eq!(get("cell.get", params.clone())["value"], shown, "{params}");
    }
    assert_eq!(get("sheet.read", json!({"range": "Sheet2!D1"}))["values"], json!([[shown]]));
    let found = get("edit.find", json!({"what": "far", "lookIn": "values", "within": "workbook"}));
    assert_eq!((&found["sheet"], &found["value"]), (&json!(1), &shown));
}

// ---- copies

#[test]
fn a_copy_is_one_new_file_in_the_agents_folder() {
    let (dir, mut book) = filed();
    let agent = dir.path().join("agent-files");
    ok(&mut book, "cell.set", json!({"cell": "A9", "input": 5}));
    ok(&mut book, "sheet.activate", json!({"sheet": "Sheet2"}));
    ok(&mut book, "cell.set", json!({"cell": "A1", "input": "on two"}));
    let before = (state(&book), book.path());
    for name in ["copy.xlsx", "copy.csv", "Bản sao.PDF"] {
        let out = call_with(&mut book, "nghien.saveCopy", json!({"name": name}), None, &agent).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(out, json!({"saved": name}));
    }
    assert_eq!((state(&book), book.path()), before);
    assert!(std::fs::read_to_string(agent.join("copy.csv")).unwrap().contains("on two"), "the agent's sheet");
    assert_eq!(value(&Book::open(&agent.join("copy.xlsx")).unwrap(), "Sheet1", "A9"), Value::Number(5.0));
    assert_eq!(std::fs::read_dir(&agent).unwrap().count(), 3, "nothing left aside");

    for name in [
        "../x.xlsx",
        "/tmp/x.xlsx",
        "a\\b.xlsx",
        "c:x.xlsx",
        "a..xlsx",
        "CON.xlsx",
        "con.tar.csv",
        "LPT1.pdf",
        "COM¹.csv",
        ".hidden.xlsx",
        "x.xlsx.",
        "x.xlsx ",
        "a\nb.xlsx",
        "a?.csv",
        "x.xlsm",
        "x",
        "",
        &format!("{}.xlsx", "a".repeat(200)),
    ] {
        assert!(call_with(&mut book, "nghien.saveCopy", json!({"name": name}), None, &agent).is_err(), "{name:?}");
    }
    let e = call_with(&mut book, "nghien.saveCopy", json!({"name": "copy.csv"}), None, &agent).unwrap_err();
    assert!(e.contains("không ghi đè") && !e.contains("secretfolder"), "{e}");
    assert_eq!(std::fs::read_dir(&agent).unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let mut book = two_sheets();
    let linked = dir.path().join("linked");
    symlink(&elsewhere, &linked).unwrap();
    assert!(call_with(&mut book, "nghien.saveCopy", json!({"name": "a.csv"}), None, &linked).is_err());
    let agent = dir.path().join("agent-files");
    std::fs::create_dir(&agent).unwrap();
    symlink(elsewhere.join("out.csv"), agent.join("a.csv")).unwrap();
    assert!(call_with(&mut book, "nghien.saveCopy", json!({"name": "a.csv"}), None, &agent).is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

// ---- the server and the bridge

struct Direct {
    book: Book,
    dir: PathBuf,
}

impl Backend for Direct {
    fn call(&mut self, method: &str, params: Json) -> Result<Json, String> {
        reply(self.book.agent_call(method, params, None, &self.dir))
    }
    fn has_ui(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        "test".into()
    }
}

fn rpc(server: &mut Server, method: &str, params: Json) -> Json {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    serde_json::from_str(&server.handle_line(&line).unwrap()).unwrap()
}

#[test]
fn reading_writing_and_refusal_through_the_server() {
    let mut server = Server::branded(Box::new(Direct { book: two_sheets(), dir: folder() }), brand());
    let mut tool = |name: &str, arguments: Json| rpc(&mut server, "tools/call", json!({"name": name, "arguments": arguments}));
    let text = |v: &Json| v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();

    let wrote = tool("write_range", json!({"range": "D1", "values": [["total", "=SUM(B1:B3)"]]}));
    assert_eq!(wrote["result"]["isError"], false, "{wrote}");
    let read = tool("read_range", json!({"range": "D1:E1"}));
    assert!(text(&read).contains("total") && text(&read).contains('6'), "{read}");
    let refused = tool("execute_command", json!({"command": "file.saveAs", "params": {"path": "/tmp/x.xlsx"}}));
    assert_eq!(refused["result"]["isError"], true);
    assert!(text(&refused).contains("Không cho chạy"), "{refused}");
    for hidden in ["open_workbook", "new_workbook", "save_workbook", "undo", "redo", "screenshot", "list_windows", "insert_chart"] {
        let out = tool(hidden, json!({}));
        assert!(out.to_string().contains("unknown tool"), "{out}");
    }
    assert!(tool("set_cell", json!({"cell": "A1", "input": 1, "window": 1})).to_string().contains("unknown argument"));
    for (name, args) in [
        ("set_cell", json!({"cell": "F1", "input": 3})),
        ("get_cell", json!({"cell": "F1"})),
        ("format_range", json!({"range": "F1", "bold": true, "numberFormat": "0.00"})),
        ("sort_range", json!({"range": "A1:B3", "keys": ["A"], "header": false})),
        ("filter", json!({"range": "A1:B3", "column": "A", "values": ["a"]})),
        ("create_table", json!({"range": "H1:I3"})),
        ("select", json!({"range": "B2"})),
        ("evaluate_formula", json!({"formula": "F1*2"})),
        ("inspect_workbook", json!({})),
        ("list_commands", json!({})),
        ("list_functions", json!({"search": "SUM"})),
    ] {
        let out = tool(name, args);
        assert_eq!(out["result"]["isError"], false, "{name}: {out}");
    }
    let listed = rpc(&mut server, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "save_copy"));
    assert!(tools.iter().all(|t| t["inputSchema"]["properties"].get("window").is_none()));
    let hello =
        rpc(&mut server, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}));
    assert_eq!(hello["result"]["serverInfo"]["name"], "tubao-nghien", "{hello}");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("DỮ LIỆU"));
}

mod socket {
    use tubao_nghien_mcp::platform::UnixStream;

    use super::*;

    /// A data folder for one test. A unix socket path has a short limit, shorter than where macOS
    /// keeps temporary files.
    fn data_dir() -> tempfile::TempDir {
        if cfg!(unix) { tempfile::Builder::new().prefix("ng").tempdir_in("/tmp") } else { tempfile::tempdir() }.unwrap()
    }

    fn ask(stream: &UnixStream, cell: &str) {
        let line =
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "set_cell", "arguments": {"cell": cell, "input": 1}}});
        writeln!(&mut &*stream, "{line}").unwrap();
    }

    fn answer(stream: &UnixStream) -> String {
        // As in `ping`: macOS refuses once the other end has closed, and then the read can't hang.
        if let Err(e) = stream.set_read_timeout(Some(Duration::from_secs(10))) {
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{e}");
        }
        let mut line = String::new();
        match BufReader::new(stream).read_line(&mut line) {
            // How Windows may report that the other end has closed.
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::ConnectionReset => String::new(),
            read => {
                read.unwrap();
                line
            }
        }
    }

    fn next(calls: &async_channel::Receiver<AgentRequest>) -> AgentRequest {
        calls.recv_blocking().unwrap()
    }

    #[test]
    fn open_only_while_on_and_stop_cuts_what_waits() {
        let dir = data_dir();
        let socket = tubao_nghien_mcp::socket_path(dir.path());
        let agent = tubao_nghien_mcp::agent_dir(dir.path());
        assert!(UnixStream::connect(&socket).is_err());
        let (send, calls) = async_channel::unbounded();
        let bridge = Bridge::start(dir.path(), send.clone()).unwrap();
        assert!(Bridge::start(dir.path(), send.clone()).is_err());
        let mut book = Book::blank();
        let stream = UnixStream::connect(&socket).unwrap();
        let open = Some(bridge.generation());

        ask(&stream, "A1");
        assert!(next(&calls).serve(&mut book, open, None, &agent).is_none());
        assert!(answer(&stream).contains("\"isError\":false"));
        assert_eq!(value(&book, "Sheet1", "A1"), Value::Number(1.0));

        // A copy is answered when it has been written.
        let line = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "save_copy", "arguments": {"name": "c.csv"}}});
        writeln!(&mut &stream, "{line}").unwrap();
        let copy = next(&calls).serve(&mut book, open, None, &agent).unwrap();
        std::thread::spawn(move || copy.run()).join().unwrap();
        assert!(answer(&stream).contains("c.csv") && agent.join("c.csv").is_file());

        // Queued before the stop, served after it.
        ask(&stream, "B1");
        let queued = next(&calls);
        drop(bridge);
        assert!(queued.serve(&mut book, None, None, &agent).is_none());
        assert_eq!(value(&book, "Sheet1", "B1"), Value::Empty);
        let rest = answer(&stream);
        assert!(rest.is_empty() || rest.contains(STOPPED), "{rest}");
        assert!(UnixStream::connect(&socket).is_err());

        // A request of an earlier opening does not run in a later one, whatever is passed.
        let bridge = Bridge::start(dir.path(), send).unwrap();
        let stream = UnixStream::connect(&socket).unwrap();
        ask(&stream, "C1");
        let old = next(&calls);
        assert!(old.serve(&mut book, Some(bridge.generation() + 1), None, &agent).is_none());
        assert!(answer(&stream).contains(STOPPED));
        assert_eq!(value(&book, "Sheet1", "C1"), Value::Empty);
    }

    fn ping(stream: &UnixStream) -> bool {
        // A connection turned away is closed, so the write may fail too.
        writeln!(&mut &*stream, "{}", json!({"jsonrpc": "2.0", "id": 9, "method": "ping"})).ok();
        // Refused by macOS once the other end has closed.
        if stream.set_read_timeout(Some(Duration::from_secs(10))).is_err() {
            return false;
        }
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).is_ok() && line.contains("\"id\":9")
    }

    #[test]
    fn eight_connections_at_a_time_and_a_closed_one_frees_its_place() {
        let dir = data_dir();
        let socket = tubao_nghien_mcp::socket_path(dir.path());
        let (send, _calls) = async_channel::unbounded();
        let _bridge = Bridge::start(dir.path(), send).unwrap();
        let connect = || UnixStream::connect(&socket).unwrap();
        let mut open: Vec<UnixStream> = (0..8).map(|_| connect()).collect();
        assert!(open.iter().all(ping));
        assert!(!ping(&connect()));
        drop(open.pop());
        let freed = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            ping(&connect())
        });
        assert!(freed);
        assert!(open.iter().all(ping));
    }

    /// RUSTSEC-2026-0650: this line, within the length allowed, used to bring the whole app down.
    #[test]
    fn a_line_nested_past_the_parsers_limit_is_only_refused() {
        let mut line = "1".to_string();
        loop {
            let text = format!("{}{line}{}", "[".repeat(120), "]".repeat(120)).replace('\\', "\\u005c").replace('"', "\\u0022");
            let next = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
            if next.len() >= 1 << 20 {
                break;
            }
            line = next;
        }
        let dir = data_dir();
        let (send, _calls) = async_channel::unbounded();
        let _bridge = Bridge::start(dir.path(), send).unwrap();
        let stream = UnixStream::connect(tubao_nghien_mcp::socket_path(dir.path())).unwrap();
        writeln!(&mut &stream, "{line}").unwrap();
        let refused = answer(&stream);
        assert!(refused.contains("-32700"), "{refused}");
        assert!(ping(&stream));
    }
}

/// The agent can read its copies, so what isn't in an answer may not be in them either.
#[test]
fn a_copy_does_not_say_where_the_book_is() {
    let made = |name: &str, theirs: bool| {
        let dir = tempfile::Builder::new().prefix(name).tempdir().unwrap();
        let mut book = two_sheets();
        type_in(&mut book, "C1", "=CELL(\"filename\",A1)");
        user(&mut book, "pageLayout.headerFooter", json!({"header": "&L&Z&F"}));
        let path = dir.path().join("budget.xlsx");
        let saved = book.save_job(&path).run().unwrap();
        book.saved(saved);
        let mut book = Book::open(&path).unwrap();
        let agent = dir.path().join("agent-files");
        let files = ["out.xlsx", "out.csv", "out.pdf"].map(|file| {
            if theirs {
                std::fs::create_dir_all(&agent).unwrap();
                book.save_job(&agent.join(file)).run().unwrap();
            } else {
                call_with(&mut book, "nghien.saveCopy", json!({"name": file}), None, &agent).unwrap();
            }
            std::fs::read(agent.join(file)).unwrap()
        });
        (dir, files)
    };
    let (_a, [xlsx, csv, pdf]) = made("secretfolder", false);
    assert!(xlsx.starts_with(b"PK") && pdf.starts_with(b"%PDF"));
    assert!(String::from_utf8(csv).unwrap().contains("[budget.xlsx]Sheet1"));
    // The text of a pdf is packed: compare with the same book from another folder instead.
    let (_b, [_, _, other]) = made("elsewhere", false);
    assert!(pdf == other, "the folder shows in the pdf");
    let (_c, [_, _, own]) = made("secretfolder", true);
    assert!(own != pdf, "the person's own pdf does print the folder, or this test sees nothing");

    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).unwrap();
    for i in 0..zip.len() {
        let mut part = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_index(i).unwrap(), &mut part).unwrap();
        assert!(!String::from_utf8_lossy(&part).contains("secretfolder"));
    }
}

#[test]
fn a_sheet_name_cannot_pass_for_a_link() {
    let mut book = two_sheets();
    for name in ["cmd|x", "[x.xlsx]S", "a!b", "'S"] {
        let before = state(&book);
        assert!(call(&mut book, "home.insertSheet", json!({"name": name})).is_err(), "{name}");
        assert!(call(&mut book, "sheet.rename", json!({"sheet": "Sheet1", "name": name})).is_err(), "{name}");
        assert_eq!(state(&book), before);
    }
}
