//! An agent working in the open workbook beside the person. Each has a sheet, selections and a
//! clipboard of its own: before an agent's command the person's are put aside and the agent's put
//! in, and after it they are swapped back, by sheet uid.
//!
//! Every command is one undo step or, when it fails or is refused, nothing at all, and no file can
//! be read or written while it runs.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use gridcraft_core::parse::starts_formula_in;
use gridcraft_core::{RangeRef, split_sheet};
use gridcraft_engine::formula::adjust::Edit;
use gridcraft_engine::{Clipboard, DocState, EngineError, Selection, Session, io};
use gridcraft_model::{Sheet, Visibility, Workbook};
use serde_json::{Map, Value as Json, json};

use crate::book::Book;
use crate::copy::CopyJob;
use crate::draft::Draft;
use crate::errors::explain;
use crate::gate::{self, Call};
use crate::{edit, external, shift, values};

mod folder;

pub(crate) use folder::HIDDEN;
use folder::{folders, hidden_refusal, hide, scrub, without};

/// The label every undo step of an agent starts with.
pub(crate) const STEP: &str = "AI: ";
/// Cells one `sheet.read` returns at most.
const MAX_READ_CELLS: u64 = 20_000;
/// Bytes of one answer to a command that changed nothing.
const MAX_ANSWER: usize = 1 << 20;
/// Commands after which the agent is on the sheet the engine shows.
const SWITCHES: [&str; 5] = ["sheet.activate", "selection.set", "selection.currentRegion", "home.insertSheet", "edit.find"];
/// Commands after which the engine's selection isn't the one of the sheet it shows.
const STRAY: [&str; 2] = ["home.deleteSheet", "sheet.move"];
/// Commands that move sheets or cells, so a pending cut would take the wrong ones.
const STRUCTURE: [&str; 9] = [
    "home.insertRows",
    "home.insertColumns",
    "home.deleteRows",
    "home.deleteColumns",
    "home.insertCells",
    "home.deleteCells",
    "home.insertSheet",
    "home.deleteSheet",
    "sheet.move",
];

/// With the inserts and deletes of rows, columns and cells: what makes a reference point
/// elsewhere or rewrites it.
const REPOINTS: [&str; 6] = ["range.move", "sheet.rename", "home.deleteSheet", "table.rename", "table.resize", "table.convertToRange"];

/// Commands that reorder rows, rewriting the references of what they move.
const REORDERS: [&str; 5] = ["data.sort", "data.sortAscending", "data.sortDescending", "data.removeDuplicates", "table.removeDuplicates"];

pub enum AgentReply {
    Done(Result<Json, String>),
    /// Run it off the UI thread and answer with what it returns.
    Save(CopyJob),
}

type Selections = HashMap<u64, Selection>;

pub(crate) struct AgentSide {
    /// The uid of the sheet the agent is on. It may be gone: the agent then has to pick another.
    sheet: u64,
    selections: Selections,
    clipboard: Option<Clipboard>,
    last_find: Option<Json>,
}

/// The agent's commands since the person last changed something.
pub(crate) struct Turn {
    pub(crate) start: Arc<Workbook>,
    pub(crate) after: Arc<Workbook>,
}

/// The structural part of a command.
struct Moves {
    sheet: u64,
    edits: Vec<Edit>,
}

/// One command made ready.
struct Order {
    /// The command asked for, which names the undo step.
    asked: &'static str,
    id: &'static str,
    params: Json,
    moves: Moves,
}

/// What the person was looking at.
struct View {
    sheet: u64,
    index: usize,
    selections: Selections,
}

fn index_of(wb: &Workbook, uid: u64) -> Option<usize> {
    wb.sheets.iter().position(|s| s.uid.get() == uid)
}

fn sheet_of(wb: &Workbook, uid: u64) -> Option<&Arc<Sheet>> {
    index_of(wb, uid).and_then(|i| wb.sheets.get(i))
}

fn first_selection(sheet: &Sheet) -> Selection {
    let mut s = Selection::default();
    s.expand_merges(sheet);
    s
}

fn view(doc: &DocState) -> View {
    let index = doc.wb.active_sheet();
    let mut selections = Selections::new();
    let mut sheet = 0;
    for (i, s) in doc.wb.sheets.iter().enumerate() {
        if i == index {
            sheet = s.uid.get();
            selections.insert(sheet, doc.selection.clone());
        } else if let Some(sel) = doc.sheet_selections.get(i) {
            selections.insert(s.uid.get(), sel.clone());
        }
    }
    View { sheet, index, selections }
}

/// The sheet with a tab closest to place `at`; a hidden one would show a grid no tab stands for.
fn nearest_visible(wb: &Workbook, at: usize) -> usize {
    let visible = wb.sheets.iter().enumerate().filter(|(_, s)| s.visibility == Visibility::Visible).map(|(i, _)| i);
    visible.min_by_key(|i| (i.abs_diff(at), *i < at)).unwrap_or(0)
}

/// Shows sheet `uid` (or, when it is gone, the visible one nearest `fallback`) with these selections.
fn show(doc: &mut DocState, selections: &Selections, uid: u64, fallback: usize) {
    let index = index_of(&doc.wb, uid).unwrap_or_else(|| nearest_visible(&doc.wb, fallback));
    doc.sheet_selections = doc.wb.sheets.iter().map(|s| selections.get(&s.uid.get()).cloned().unwrap_or_else(|| first_selection(s))).collect();
    doc.selection = doc.sheet_selections.get(index).cloned().unwrap_or_default();
    // View state, set in place: the workbook is neither copied nor made dirty.
    doc.wb.set_active_sheet(index);
}

/// What a draft would overwrite.
fn content(wb: &Workbook, sheet: &Sheet, at: gridcraft_core::CellRef) -> impl PartialEq {
    let cell = sheet.cell(at);
    let formula = cell.and_then(|c| c.formula.as_ref()).map(|f| (f.text.clone(), f.array));
    // A formula is compared as written: its result may be recalculated.
    let value = if formula.is_none() { cell.map(|c| c.value.clone()) } else { None };
    let python = cell.and_then(|c| c.py.clone());
    (formula, value, python, wb.styles.get(sheet.style_id(at)).clone(), sheet.merge_at(at))
}

/// The person is typing into a cell: the command may not change what their entry would replace.
fn draft_kept(before: &Workbook, after: &Workbook, draft: &Draft, moves: &Moves) -> Result<(), String> {
    let at = draft.cell();
    let Some(old) = sheet_of(before, draft.sheet()) else { return Ok(()) };
    let kept = sheet_of(after, draft.sheet()).is_some_and(|new| {
        (moves.sheet != draft.sheet() || shift::shift_cell(at, &moves.edits) == Some(at))
            && content(before, old, at) == content(after, new, at)
            && (edit::refusal(after, new, at).is_none() || edit::refusal(before, old, at).is_some())
    });
    if kept {
        Ok(())
    } else {
        Err(format!("Người dùng đang soạn ô {} nên lệnh bị từ chối. Thử lại sau, hoặc làm chỗ khác.", at.a1()))
    }
}

/// Puts the sides in place around `f`, which runs as one undo step with no file access, and puts
/// the person's back whatever happens.
fn isolated(
    session: &mut Session,
    side: &mut AgentSide,
    order: &Order,
    f: impl FnOnce(&mut Session, &Arc<Workbook>) -> Result<Json, String>,
) -> Result<Json, String> {
    let gone = || "Không còn sổ".to_string();
    let doc = session.active_mut().ok_or_else(gone)?;
    let person = view(doc);
    let before = doc.wb.clone();
    let doc_uid = doc.uid;
    show(doc, &side.selections, side.sheet, person.index);
    let clipboard = std::mem::replace(&mut session.clipboard, side.clipboard.clone());
    let last_find = std::mem::replace(&mut session.last_find, side.last_find.clone());
    let painter = session.format_painter.take();
    let requests = std::mem::take(&mut session.ui_requests);

    let label = format!("{STEP}{}", order.asked);
    let mut why = None;
    let done = catch_unwind(AssertUnwindSafe(|| {
        let _no_files = io::ScriptSandbox::enter();
        session.grouped(&label, |s| {
            f(s, &before).map_err(|e| {
                why = Some(e);
                EngineError::Other(String::new())
            })
        })
    }));
    let done = match done {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(why.unwrap_or_else(|| explain(&e))),
        Err(_) => Err("Lệnh gặp lỗi trong engine, sổ giữ nguyên.".to_string()),
    };

    let ok = done.is_ok();
    let used = std::mem::replace(&mut session.clipboard, clipboard);
    let found = std::mem::replace(&mut session.last_find, last_find);
    session.format_painter = painter;
    session.ui_requests = requests;
    let doc = session.active_mut().ok_or_else(gone)?;
    let changed = !Arc::ptr_eq(&doc.wb, &before);
    if ok {
        side.last_find = found;
        // `range.move` borrows the clipboard for itself.
        if order.asked != "range.move" {
            side.clipboard = used;
        }
        if STRUCTURE.contains(&order.asked) {
            side.clipboard = side.clipboard.take().filter(|c| !c.cut);
        }
        follow(side, doc, order);
    }
    let mut theirs = person.selections.clone();
    if ok && let Some(s) = theirs.get_mut(&order.moves.sheet) {
        *s = shift::shift_selection(s, &order.moves.edits);
    }
    show(doc, &theirs, person.sheet, person.index);
    if ok && changed {
        // As the engine cancels copy mode: a pending cut may no longer be where it was.
        session.clipboard = session.clipboard.take().filter(|c| !(c.cut && c.doc_uid == doc_uid));
        // The step remembers what the person was looking at.
        before.set_active_sheet(person.index);
        let step = session.active_mut().and_then(|d| d.undo.last_mut()).filter(|s| s.label == label);
        if let (Some(step), Some(sel)) = (step, person.selections.get(&person.sheet)) {
            step.selection = sel.clone();
        }
    }
    done
}

/// Where the agent is after a command that worked.
fn follow(side: &mut AgentSide, doc: &DocState, order: &Order) {
    let now = view(doc);
    if let Some(s) = side.selections.get_mut(&order.moves.sheet).filter(|_| !order.moves.edits.is_empty()) {
        *s = shift::shift_selection(s, &order.moves.edits);
    } else if order.moves.edits.is_empty() {
        if SWITCHES.contains(&order.asked) {
            side.sheet = now.sheet;
        }
        if now.sheet == side.sheet && !STRAY.contains(&order.asked) {
            side.selections.insert(now.sheet, doc.selection.clone());
        }
    }
    side.selections.retain(|uid, _| index_of(&doc.wb, *uid).is_some());
}

// ---- making a command ready

/// The sheet a call names, by `sheet` or a `Sheet!` prefix, else the agent's.
fn named_sheet(wb: &Workbook, params: &Map<String, Json>, own: u64) -> Option<usize> {
    match params.get("sheet") {
        Some(Json::String(name)) => wb.sheet_index(name),
        Some(v) if v.is_u64() => v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < wb.sheets.len()),
        _ => match params.get("range").or_else(|| params.get("cell")).and_then(Json::as_str).and_then(|r| split_sheet(r).0) {
            Some(name) => wb.sheet_index(&name),
            None => index_of(wb, own),
        },
    }
}

fn check_read_size(wb: &Workbook, params: &Map<String, Json>, own: u64) -> Result<(), String> {
    let Some(sheet) = named_sheet(wb, params, own).and_then(|i| wb.sheets.get(i)) else { return Ok(()) };
    let used = sheet.used_range();
    // A size that can't be told beforehand is not read.
    let asked = match params.get("range") {
        None | Some(Json::Null) => used,
        Some(t) => Some(
            t.as_str()
                .and_then(|t| RangeRef::parse(split_sheet(t).1.split(',').next().unwrap_or_default()))
                .ok_or("`range` phải là địa chỉ như \"A1:C10\" hay \"Sheet2!B:B\", không dùng tên đã đặt hay tên bảng.")?,
        ),
    };
    let Some(mut r) = asked else { return Ok(()) };
    if r.is_full_cols() || r.is_full_rows() {
        r = used.and_then(|u| r.intersection(&u)).unwrap_or(RangeRef::cell(r.start));
    }
    if u64::from(r.width()) * u64::from(r.height()) <= MAX_READ_CELLS {
        return Ok(());
    }
    let used = used.map_or_else(|| "A1".to_string(), |u| u.a1());
    Err(format!("Vùng {} quá {MAX_READ_CELLS} ô (vùng có dữ liệu: {used}). Đọc từng phần bằng `range`.", r.a1()))
}

/// An evaluated array is held to the cap on reads too.
fn check_result_size(out: &Json) -> Result<(), String> {
    let cells: usize = out.as_array().map_or(0, |rows| rows.iter().map(|r| r.as_array().map_or(1, Vec::len)).sum());
    if u64::try_from(cells).is_ok_and(|n| n <= MAX_READ_CELLS) {
        return Ok(());
    }
    Err(format!("Kết quả quá {MAX_READ_CELLS} ô. Tính trên vùng nhỏ hơn, hay đọc từng phần bằng sheet.read."))
}

/// Canonical values, for the four places an agent writes them. May turn `cell.set` of a number
/// into `range.setValues`, which writes it as a number without reading any text.
fn canonical(wb: &Workbook, id: &mut &'static str, params: &mut Map<String, Json>, active: &str) -> Result<(), String> {
    let dates = wb.date_system;
    match *id {
        "cell.set" => {
            let input = params.get("input").cloned().ok_or("Thiếu `input`.")?;
            let value = values::convert(&input, dates)?;
            if value.is_string() {
                params.insert("input".into(), value);
                return Ok(());
            }
            let cell = params.remove("cell").unwrap_or_else(|| json!(active));
            if cell.as_str().is_some_and(|c| c.contains([':', ','])) {
                return Err("`cell` là một ô; nhiều ô thì dùng range.setValues.".into());
            }
            params.remove("input");
            params.insert("range".into(), cell);
            params.insert("values".into(), json!([[value]]));
            *id = "range.setValues";
        }
        "range.setValues" => {
            let parse = match params.get("parse") {
                None => true,
                Some(Json::Bool(b)) => *b,
                Some(_) => return Err("`parse` là true hoặc false.".into()),
            };
            let rows = params.get_mut("values").and_then(Json::as_array_mut).ok_or("`values` là mảng các dòng.")?;
            if parse {
                for row in rows {
                    let cells: &mut [Json] = match row {
                        Json::Array(cells) => cells,
                        one => std::slice::from_mut(one),
                    };
                    for v in cells {
                        *v = values::convert(v, dates)?;
                    }
                }
            }
        }
        "range.fill" => {
            // Without a string the engine would clear the range.
            let input = values::convert_to_text(params.get("input").ok_or("Thiếu `input`.")?, dates)?;
            params.insert("input".into(), json!(input));
        }
        "edit.replace" => {
            let with = params.get("with").ok_or("Thiếu `with`.")?;
            let read = values::convert_to_text(with, dates)?;
            // Part of a cell is replaced by the text as given; a whole cell, as it would be typed.
            let with = match with.as_str() {
                Some(given) if params.get("wholeCell") != Some(&Json::Bool(true)) => given.to_string(),
                _ => read,
            };
            params.insert("with".into(), json!(with));
        }
        _ => {}
    }
    Ok(())
}

fn prepare(wb: &Workbook, side: &AgentSide, asked: &'static str, mut params: Map<String, Json>) -> Result<Order, String> {
    let mut id = asked;
    let active = side.selections.get(&side.sheet).map(|s| s.active.a1()).unwrap_or_default();
    canonical(wb, &mut id, &mut params, &active)?;
    match asked {
        "sheet.read" => check_read_size(wb, &params, side.sheet)?,
        "formulas.evaluate" => {
            let formula = params.get("formula").and_then(Json::as_str).ok_or("Thiếu `formula`.")?;
            if let Some(why) = external::formula_refusal(wb, formula) {
                return Err(why);
            }
        }
        // The engine calls it `target`.
        "edit.autoFill" => {
            if let Some(to) = params.remove("to") {
                params.insert("target".into(), to);
            }
        }
        _ => {}
    }
    let edits = shift::edits(asked, &params)?;
    let sheet = named_sheet(wb, &params, side.sheet).and_then(|i| wb.sheets.get(i)).map_or(0, |s| s.uid.get());
    Ok(Order { asked, id, params: Json::Object(params), moves: Moves { sheet, edits } })
}

fn answer(order: &Order, session: &Session, mut out: Json) -> Json {
    match order.asked {
        "document.inspect" => {
            let file = session.active().and_then(|d| d.path.as_deref()).and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy());
            if let Some(o) = out.as_object_mut() {
                o.remove("path");
                o.insert("file".into(), json!(file));
            }
            out
        }
        "edit.copy" => json!({ "range": out.get("range") }),
        _ => out,
    }
}

fn command_list(session: &Session, search: Option<&str>) -> Json {
    let search = search.unwrap_or_default().to_lowercase();
    let labels: HashMap<&str, &str> = session.commands().iter().map(|c| (c.id, c.label)).collect();
    let list = gate::ALLOWED.iter().chain(gate::OWN).filter_map(|(id, params)| {
        let label = labels.get(id).copied().unwrap_or(match *id {
            gate::SAVE_COPY => "Save a copy under a new name",
            gate::TAKE_SELECTION => "Move to the person's sheet and selection",
            _ => "",
        });
        let found = id.to_lowercase().contains(&search) || label.to_lowercase().contains(&search);
        found.then(|| json!({"id": id, "label": label, "params": params.join(", ")}))
    });
    Json::Array(list.collect())
}

impl Book {
    /// One call of an agent: `method` and `params` as they arrived. `draft` is the cell the person
    /// is editing, `agent_dir` where copies may be written.
    pub fn agent_call(&mut self, method: &str, params: Json, draft: Option<&Draft>, agent_dir: &Path) -> AgentReply {
        let checked = if folder::has_hidden(&params) { Err(hidden_refusal()) } else { gate::check(method, params) };
        // The command that ran and the uid of its sheet, which tell the cells in its answer.
        let mut ran = None;
        let done = match checked {
            Err(e) => Err(e),
            Ok(Call::Ping) => Ok(json!("pong")),
            Ok(Call::Commands(search)) => Ok(command_list(&self.session, search.as_deref())),
            Ok(Call::SaveCopy(name)) => match self.copy_job(agent_dir, name) {
                Ok(job) => return AgentReply::Save(job),
                Err(e) => Err(e),
            },
            Ok(Call::TakeSelection) => self.take_user_selection(),
            Ok(Call::Run { id, params }) => self.agent_run(id, params, draft).map(|(out, sheet)| {
                ran = Some((id, sheet));
                out
            }),
        };
        let folders = folders(&self.session, agent_dir);
        AgentReply::Done(match done {
            Ok(out) => Ok(match ran {
                Some((id, sheet)) => hide(id, out, self.workbook(), sheet, &folders),
                None => scrub(out, &folders),
            }),
            Err(e) => Err(without(&e, &folders)),
        })
    }

    fn agent_side(&mut self) -> AgentSide {
        self.agent.take().unwrap_or_else(|| {
            let sheet = self.sheet();
            let selections = Selections::from([(sheet.uid.get(), first_selection(sheet))]);
            AgentSide { sheet: sheet.uid.get(), selections, clipboard: None, last_find: None }
        })
    }

    fn agent_run(&mut self, id: &'static str, params: Map<String, Json>, draft: Option<&Draft>) -> Result<(Json, u64), String> {
        let new = self.agent.is_none();
        let mut side = self.agent_side();
        let done = self.run_as(&mut side, id, params, draft);
        // A first command that was refused leaves no trace of the agent either.
        self.agent = (!new || done.is_ok()).then_some(side);
        done
    }

    fn run_as(&mut self, side: &mut AgentSide, id: &'static str, params: Map<String, Json>, draft: Option<&Draft>) -> Result<(Json, u64), String> {
        let wb = self.workbook().clone();
        if id != "sheet.activate" && index_of(&wb, side.sheet).is_none() {
            let names: Vec<&str> = wb.sheets.iter().map(|s| s.name.as_str()).collect();
            return Err(format!("Sheet bạn đang đứng không còn nữa. Chạy sheet.activate {{sheet}} trước. Các sheet: {}.", names.join(", ")));
        }
        let order = prepare(&wb, side, id, params)?;
        let moving = !order.moves.edits.is_empty() || REPOINTS.contains(&order.asked);
        // A formula being typed isn't in the workbook yet, so its references would not follow.
        if moving && let Some(draft) = draft.filter(|d| starts_formula_in(d.text().trim_start(), d.region())) {
            return Err(format!(
                "Người dùng đang soạn công thức ở ô {} nên không được chèn, xoá, chuyển hay đổi tên lúc này. Thử lại sau.",
                draft.cell().a1()
            ));
        }
        let rewrites = moving || REORDERS.contains(&order.asked);
        let out = isolated(&mut self.session, side, &order, |s, before| {
            let out = s.execute_headless(order.id, order.params.clone()).map_err(|e| explain(&e))?;
            let after = s.active().map(|d| d.wb.clone()).ok_or("Không còn sổ")?;
            if let Some(why) = external::refusal(before, &after, rewrites) {
                return Err(why);
            }
            if let Some(draft) = draft.filter(|_| !Arc::ptr_eq(before, &after)) {
                draft_kept(before, &after, draft, &order.moves)?;
            }
            if order.asked == "formulas.evaluate" {
                check_result_size(&out)?;
            }
            Ok(answer(&order, s, out))
        })?;
        let after = self.workbook().clone();
        if !Arc::ptr_eq(&wb, &after) {
            let start = self.turn.take().filter(|t| Arc::ptr_eq(&t.after, &wb)).map_or(wb, |t| t.start);
            self.turn = Some(Turn { start, after });
        } else if out.to_string().len() > MAX_ANSWER {
            return Err("Câu trả lời quá 1 MB: đọc hay tìm trong vùng nhỏ hơn.".into());
        }
        Ok((out, order.moves.sheet))
    }

    fn take_user_selection(&mut self) -> Result<Json, String> {
        let mut side = self.agent_side();
        let (sheet, selection) = (self.sheet(), self.selection());
        side.sheet = sheet.uid.get();
        side.selections.insert(side.sheet, selection.clone());
        let out = json!({"sheet": sheet.name, "selection": selection.a1(), "active": selection.active.a1()});
        self.agent = Some(side);
        Ok(out)
    }

    fn copy_job(&mut self, agent_dir: &Path, name: String) -> Result<CopyJob, String> {
        // The copy opens on the agent's sheet; a workbook of its own, so the shown one isn't touched.
        let wb = (**self.workbook()).clone();
        if let Some(i) = self.agent.as_ref().and_then(|a| index_of(&wb, a.sheet)) {
            wb.set_active_sheet(i);
        }
        CopyJob::new(self.save_job(agent_dir).detached(wb), agent_dir, name)
    }

    /// The sheet the agent is on (by uid) and its selection there.
    pub fn agent_selection(&self) -> Option<(u64, &Selection)> {
        let side = self.agent.as_ref()?;
        index_of(self.workbook(), side.sheet)?;
        side.selections.get(&side.sheet).map(|s| (side.sheet, s))
    }

    /// Forgets the agent's sheet, selections and clipboard.
    pub fn clear_agent(&mut self) {
        self.agent = None;
    }

    /// How many undo steps take back the agent's turn, when nothing came after it.
    fn turn_steps(&self) -> Option<usize> {
        let (turn, doc) = (self.turn.as_ref()?, self.session.active()?);
        if !Arc::ptr_eq(&doc.wb, &turn.after) {
            return None;
        }
        let mine = doc.undo.iter().rev().take_while(|s| s.label.starts_with(STEP));
        mine.zip(1..).find(|(s, _)| Arc::ptr_eq(&s.wb, &turn.start)).map(|(_, n)| n)
    }

    pub fn can_undo_agent_turn(&self) -> bool {
        self.turn_steps().is_some()
    }

    /// Takes back every command of the agent's turn, leaving the person where they are.
    pub fn undo_agent_turn(&mut self) -> Result<(), String> {
        let steps = self.turn_steps().ok_or("Không hoàn tác được lượt AI: sổ đã đổi sau đó, hoặc lịch sử đã bị cắt.")?;
        self.in_place("edit.undo", json!({ "steps": steps }))
    }

    /// Runs undo or redo of the agent's steps without moving the person.
    pub(crate) fn in_place(&mut self, id: &str, params: Json) -> Result<(), String> {
        let person = self.session.active().map(view).ok_or("Không còn sổ")?;
        let done = self.run(id, params);
        if let Some(doc) = self.session.active_mut() {
            show(doc, &person.selections, person.sheet, person.index);
        }
        done.map(|_| ())
    }

    /// A save under a new name made `written` out of `given`.
    pub(crate) fn follow_saved(&mut self, given: &Arc<Workbook>, written: &Arc<Workbook>) {
        if let Some(turn) = self.turn.as_mut() {
            for version in [&mut turn.start, &mut turn.after] {
                if Arc::ptr_eq(version, given) {
                    *version = written.clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
