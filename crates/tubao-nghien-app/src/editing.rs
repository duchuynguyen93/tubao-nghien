//! The draft of the cell being typed into, and every command that goes to the book.

use gpui_kit::{ClipboardItem, Context};
use gridcraft_core::{CellRef, RangeRef};
use gridcraft_engine::UiRequest;
use serde_json::{Value as Json, json};
use tubao_nghien_core::draft::Mode;
use tubao_nghien_core::geometry::SheetLines;
use tubao_nghien_core::{Book, Draft};

use crate::draft_view::Shift;
use crate::strings;
use crate::window::NghienWindow;

/// What a key that moves the selection does while a draft is open.
#[derive(Clone, Copy)]
pub(crate) enum InText {
    /// Writes the draft and moves.
    Never,
    /// Moves the caret when the draft was opened to edit, else writes and moves.
    Editing(fn(&mut Draft)),
    /// Moves the caret.
    Always(fn(&mut Draft)),
}

fn request_text(request: UiRequest) -> Option<String> {
    match request {
        UiRequest::Message(text) => Some(text),
        UiRequest::Dialog(name, _) | UiRequest::InsertName(name) | UiRequest::OpenUrl(name) => Some(strings::not_yet(&name)),
        UiRequest::EditCell(_) => None,
    }
}

/// Above this many cells the engine hands out only the first 2,000 rows and 1,000 columns as text
/// (its `clipboard_range`); pasting back into the same book still gets everything.
const FULL_TEXT_CELLS: u64 = 2_000_000;

fn copied(cut: bool, range: &str) -> String {
    let done = if cut { strings::CUT } else { strings::COPIED };
    let cropped = RangeRef::parse(range).is_some_and(|r| r.count() > FULL_TEXT_CELLS);
    if cropped { format!("{done} · {}", strings::CROPPED) } else { done.to_string() }
}

impl NghienWindow {
    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// Whether the caret is in the formula bar rather than in the cell.
    pub fn in_bar(&self) -> bool {
        self.draft.is_some() && self.in_bar
    }

    // ---- the draft

    /// Writes the draft, if there is one. On `false` it stays, with the reason shown, and
    /// whatever was about to be done must not be.
    pub(crate) fn finish_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.draft.as_mut() else { return true };
        draft.unmark();
        cx.notify();
        match self.book.commit(draft) {
            Ok(wrote) => {
                self.draft = None;
                if wrote {
                    self.written(cx);
                }
                true
            }
            Err(why) => {
                self.message = Some(why.into());
                false
            }
        }
    }

    /// Opens a draft on `cell` of the shown sheet; `typed` replaces what it holds.
    pub(crate) fn begin_draft(&mut self, cell: CellRef, typed: bool, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match self.book.begin(cell, typed) {
            Ok(draft) => {
                let at = draft.cell();
                self.draft = Some(draft);
                self.in_bar = false;
                self.shifts = (Shift::default(), Shift::default());
                self.reveal(at);
                true
            }
            Err(why) => {
                self.message = Some(why.into());
                false
            }
        }
    }

    /// Changes the draft. One that only ever held a composition since dropped is closed.
    pub(crate) fn type_into(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Draft)) {
        let Some(draft) = self.draft.as_mut() else { return };
        f(draft);
        if draft.is_void() {
            self.draft = None;
        }
        self.message = None;
        cx.notify();
    }

    /// F2.
    pub(crate) fn edit_cell(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        if self.draft.is_some() {
            self.type_into(cx, Draft::edit_in_place);
        } else {
            self.begin_draft(self.book.selection().active, false, cx);
        }
    }

    pub(crate) fn cancel(&mut self, cx: &mut Context<Self>) {
        self.draft = None;
        self.message = None;
        cx.notify();
    }

    // ---- moving

    pub(crate) fn arrow(&mut self, cx: &mut Context<Self>, in_text: InText, to: impl FnOnce(&mut Book, &SheetLines, i64) -> CellRef) {
        let editing = self.draft.as_ref().map(Draft::mode) == Some(Mode::Edit);
        match in_text {
            InText::Always(f) if self.draft.is_some() => self.type_into(cx, f),
            InText::Editing(f) if editing => self.type_into(cx, f),
            _ => self.navigate(cx, to),
        }
    }

    pub(crate) fn select_everything(&mut self, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            self.type_into(cx, Draft::select_all);
        } else {
            self.select_all(cx);
        }
    }

    // ---- what a command leaves behind

    /// The book was written to or asked for something.
    pub(crate) fn written(&mut self, cx: &mut Context<Self>) {
        let mut asked = Vec::new();
        for request in self.book.take_ui_requests() {
            match request {
                UiRequest::EditCell(text) => {
                    if self.begin_draft(self.book.selection().active, text.is_some(), cx) {
                        self.type_into(cx, |d| d.insert(text.as_deref().unwrap_or_default()));
                    }
                }
                other => asked.extend(request_text(other)),
            }
        }
        if !asked.is_empty() {
            self.message = Some(asked.join(" · ").into());
        }
        // Also drops the counts of the old values.
        self.selection_changed(cx);
    }

    /// Where every command ends up.
    pub(crate) fn after_command(&mut self, cx: &mut Context<Self>) {
        self.written(cx);
        self.reveal(self.book.selection().active);
        self.show_tab();
    }

    fn run(&mut self, id: &str, params: Json, cx: &mut Context<Self>) -> Option<Json> {
        let shown = self.book.sheet().uid.get();
        let done = self.book.run(id, params);
        let out = done.map_err(|why| self.message = Some(why.into())).ok();
        // A command that lands on another sheet leaves that one as it was last seen.
        if self.book.sheet().uid.get() == shown {
            self.after_command(cx);
        } else {
            self.written(cx);
            self.show_tab();
        }
        out
    }

    /// Anything but typing: the draft is written first.
    pub fn command(&mut self, id: &str, params: Json, cx: &mut Context<Self>) {
        self.message = None;
        if self.finish_draft(cx) {
            self.run(id, params, cx);
        }
    }

    /// Undo or redo: of the typing while there is a draft, else of the book.
    pub(crate) fn step_history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            self.type_into(cx, if redo { Draft::redo } else { Draft::undo });
            return;
        }
        let done = if redo { self.book.redo() } else { self.book.undo() };
        self.message = done.err().map(Into::into);
        self.after_command(cx);
    }

    pub(crate) fn can_step(&self, redo: bool) -> bool {
        match &self.draft {
            Some(draft) if redo => draft.can_redo(),
            Some(draft) => draft.can_undo(),
            None if redo => self.book.can_redo(),
            None => self.book.can_undo(),
        }
    }

    /// Backspace and Delete.
    pub(crate) fn erase(&mut self, in_text: fn(&mut Draft), cx: &mut Context<Self>) {
        if self.draft.is_some() {
            self.type_into(cx, in_text);
        } else {
            self.command("edit.clearContents", json!({}), cx);
        }
    }

    // ---- clipboard

    pub(crate) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        self.message = None;
        if let Some(draft) = &self.draft {
            let chosen = draft.text().get(draft.selection()).unwrap_or_default().to_string();
            if chosen.is_empty() {
                return;
            }
            cx.write_to_clipboard(ClipboardItem::new_string(chosen));
            if cut {
                self.type_into(cx, |d| d.insert(""));
            }
            return;
        }
        let id = if cut { "edit.cut" } else { "edit.copy" };
        let Some(done) = self.run(id, json!({"region": self.book.region().tag}), cx) else { return };
        let Some(text) = done.get("text").and_then(Json::as_str) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        let range = done.get("range").and_then(Json::as_str).unwrap_or_default();
        self.message = Some(copied(cut, range).into());
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        cx.notify();
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.message = Some(strings::NOTHING_TO_PASTE.into());
            return;
        };
        if self.draft.is_some() {
            // A copied line ends with a break that nobody means to type.
            let line = text.trim_end_matches(['\r', '\n']);
            self.type_into(cx, |d| d.insert(line));
        } else {
            self.run("edit.paste", json!({ "text": text, "region": self.book.region().tag }), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::copied;
    use crate::strings;

    #[test]
    fn says_when_other_programs_get_only_a_part() {
        assert_eq!(copied(false, "A1:T100000"), strings::COPIED);
        assert!(copied(false, "A1:T100001").ends_with(strings::CROPPED));
        assert!(copied(true, "A1:T200001").starts_with(strings::CUT));
    }
}
