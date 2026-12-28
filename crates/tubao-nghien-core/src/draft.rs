//! The text of the cell being edited. It is not in the workbook until [`crate::Book::commit`],
//! so a composition goes straight into the text and `marked` only says where it is.
//!
//! Positions are bytes and always on a character boundary. The input method's are UTF-16 code
//! units; whatever it passes is clamped.

use std::ops::Range;

use gridcraft_core::CellRef;
use gridcraft_core::region::{EN_US, Region};
use unicode_segmentation::UnicodeSegmentation;

use crate::offsets::{byte_to_utf16, utf16_to_byte};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Typing replaced the cell: arrows commit.
    Enter,
    /// F2, double click, formula bar: arrows move the caret.
    Edit,
}

#[derive(Clone, Debug)]
struct Step {
    text: String,
    anchor: usize,
    focus: usize,
}

#[derive(Clone, Debug)]
pub struct Draft {
    cell: CellRef,
    sheet: u64,
    original: String,
    text: String,
    anchor: usize,
    focus: usize,
    marked: Option<Range<usize>>,
    mode: Mode,
    /// Something other than a composition has changed the text.
    committed: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The next typing joins the last undo step.
    typing: bool,
    /// The region the draft was opened in, which its text is written in.
    region: &'static Region,
}

impl Draft {
    fn start(cell: CellRef, sheet: u64, original: String, text: String, mode: Mode) -> Draft {
        let end = text.len();
        let (undo, redo) = (Vec::new(), Vec::new());
        let region = &EN_US;
        Draft { cell, sheet, original, text, anchor: end, focus: end, marked: None, mode, committed: false, undo, redo, typing: false, region }
    }

    /// Typing over a cell. `sheet` is the sheet's uid, `original` what the cell holds.
    pub fn typed(cell: CellRef, sheet: u64, original: String) -> Draft {
        Draft::start(cell, sheet, original, String::new(), Mode::Enter)
    }

    /// Editing what the cell holds, caret at the end.
    pub fn editing(cell: CellRef, sheet: u64, original: String) -> Draft {
        let text = original.clone();
        Draft::start(cell, sheet, original, text, Mode::Edit)
    }

    pub(crate) fn in_region(mut self, region: &'static Region) -> Draft {
        self.region = region;
        self
    }

    /// The region the text is read in, whatever the book's has become since.
    pub fn region(&self) -> &'static Region {
        self.region
    }

    pub fn cell(&self) -> CellRef {
        self.cell
    }

    /// The uid of the cell's sheet.
    pub fn sheet(&self) -> u64 {
        self.sheet
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the cell held when the draft was opened.
    pub fn original(&self) -> &str {
        &self.original
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// F2 or a click in the text being typed: arrows move the caret from here on.
    pub fn edit_in_place(&mut self) {
        self.mode = Mode::Edit;
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus)
    }

    pub fn caret(&self) -> usize {
        self.focus
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Opened by a composition that the input method then dropped. Nothing was typed, so the
    /// cell must not be written. Deleting everything with keys is not this.
    pub fn is_void(&self) -> bool {
        self.mode == Mode::Enter && !self.committed && self.text.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    // ---- input method

    fn bytes(&self, range: &Range<usize>) -> Range<usize> {
        let start = utf16_to_byte(&self.text, range.start);
        start..utf16_to_byte(&self.text, range.end).max(start)
    }

    fn units(&self, range: &Range<usize>) -> Range<usize> {
        byte_to_utf16(&self.text, range.start)..byte_to_utf16(&self.text, range.end)
    }

    pub fn ime_text_for_range(&self, range: Range<usize>) -> (String, Range<usize>) {
        let bytes = self.bytes(&range);
        let units = self.units(&bytes);
        (self.text.get(bytes).unwrap_or_default().to_string(), units)
    }

    pub fn ime_selected(&self) -> Range<usize> {
        self.units(&self.selection())
    }

    pub fn ime_marked(&self) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| self.units(m))
    }

    /// Typed or committed text. `range` counts from the start of the text; without one the
    /// composition is replaced, else the selection.
    pub fn ime_replace(&mut self, range: Option<Range<usize>>, text: &str) {
        let target = match range {
            Some(range) => self.bytes(&range),
            None => self.marked.clone().unwrap_or_else(|| self.selection()),
        };
        let composing = self.marked.take().is_some();
        if target.is_empty() && text.is_empty() {
            return;
        }
        self.checkpoint(true);
        self.replace(target, text);
        // Emptying a composition is cancelling it, not an edit.
        self.committed |= !composing || !text.is_empty();
        self.forget_if_unchanged();
    }

    /// Starts or changes the composition. While composing, `range` counts from the start of the
    /// composition, otherwise from the start of the text. `selected` counts inside `text`.
    pub fn ime_set_marked(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>) {
        if self.marked.is_none() && text.is_empty() {
            return;
        }
        let (target, offset) = self.composition_target(range);
        let whole = self.marked.clone().unwrap_or_else(|| target.clone());
        let marked = whole.start..whole.end - target.len() + text.len();
        self.checkpoint(true);
        self.replace(target, text);
        if marked.is_empty() {
            self.marked = None;
            self.forget_if_unchanged();
            return;
        }
        let composed = self.text.get(marked.clone()).unwrap_or_default();
        let end = composed.encode_utf16().count();
        let selected = selected.map_or(end..end, |s| s.start.saturating_add(offset).min(end)..s.end.saturating_add(offset).min(end));
        self.anchor = marked.start + utf16_to_byte(composed, selected.start);
        self.focus = marked.start + utf16_to_byte(composed, selected.end);
        self.marked = Some(marked);
    }

    /// The bytes a new composition text replaces, and how far into the composition they start.
    fn composition_target(&self, range: Option<Range<usize>>) -> (Range<usize>, usize) {
        match (&self.marked, range) {
            (Some(marked), Some(range)) => {
                let composed = self.text.get(marked.clone()).unwrap_or_default();
                let start = utf16_to_byte(composed, range.start);
                let end = utf16_to_byte(composed, range.end).max(start);
                (marked.start + start..marked.start + end, byte_to_utf16(composed, start))
            }
            (None, Some(range)) => (self.bytes(&range), 0),
            (Some(marked), None) => (marked.clone(), 0),
            (None, None) => (self.selection(), 0),
        }
    }

    /// Accepts the composition as typed.
    pub fn unmark(&mut self) {
        if self.marked.take().is_some() {
            self.committed = true;
        }
    }

    // ---- editing

    /// Keeps the text as it is now to come back to. `typing` steps run together.
    fn checkpoint(&mut self, typing: bool) {
        self.redo.clear();
        if !(typing && self.typing) {
            self.undo.push(self.step());
        }
        self.typing = typing;
    }

    /// Drops a step that ended where it began, as a cancelled composition does.
    fn forget_if_unchanged(&mut self) {
        if self.undo.last().is_some_and(|step| step.text == self.text) {
            self.undo.pop();
            self.typing = false;
        }
    }

    fn step(&self) -> Step {
        Step { text: self.text.clone(), anchor: self.anchor, focus: self.focus }
    }

    fn restore(&mut self, step: Step) {
        self.text = step.text;
        self.anchor = step.anchor;
        self.focus = step.focus;
        self.typing = false;
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        let end = range.start + text.len();
        self.text.replace_range(range, text);
        self.anchor = end;
        self.focus = end;
    }

    /// Paste and Alt+Enter: a step of its own.
    pub fn insert(&mut self, text: &str) {
        self.unmark();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let selection = self.selection();
        if selection.is_empty() && text.is_empty() {
            return;
        }
        self.checkpoint(false);
        self.replace(selection, &text);
        self.committed = true;
    }

    /// Removes the selection, or what `reach` covers when there is none.
    fn remove(&mut self, reach: impl FnOnce(&Draft) -> Range<usize>, typing: bool) {
        self.unmark();
        let selection = self.selection();
        let range = if selection.is_empty() { reach(self) } else { selection };
        if range.is_empty() {
            return;
        }
        self.checkpoint(typing);
        self.replace(range, "");
        self.committed = true;
    }

    /// Joins the typing around it: EVKey and UniKey delete and retype.
    pub fn backspace(&mut self) {
        self.remove(|d| d.before(d.focus)..d.focus, true);
    }

    pub fn delete(&mut self) {
        self.remove(|d| d.focus..d.after(d.focus), false);
    }

    pub fn delete_word_back(&mut self) {
        self.remove(|d| d.word_before(d.focus)..d.focus, false);
    }

    pub fn undo(&mut self) {
        self.unmark();
        if let Some(step) = self.undo.pop() {
            self.redo.push(self.step());
            self.restore(step);
        }
    }

    pub fn redo(&mut self) {
        self.unmark();
        if let Some(step) = self.redo.pop() {
            self.undo.push(self.step());
            self.restore(step);
        }
    }

    // ---- moving

    fn go(&mut self, to: usize, extend: bool) {
        self.unmark();
        self.typing = false;
        self.focus = to;
        if !extend {
            self.anchor = to;
        }
    }

    /// The grapheme boundary before `at`.
    fn before(&self, at: usize) -> usize {
        self.text.grapheme_indices(true).map(|(i, _)| i).take_while(|&i| i < at).last().unwrap_or(0)
    }

    /// The grapheme boundary after `at`.
    fn after(&self, at: usize) -> usize {
        self.text.grapheme_indices(true).map(|(i, _)| i).find(|&i| i > at).unwrap_or(self.text.len())
    }

    /// The start of the last word before `at`.
    fn word_before(&self, at: usize) -> usize {
        let words = self.text.split_word_bound_indices().take_while(|&(i, _)| i < at);
        words.filter(|(_, w)| !w.trim().is_empty()).last().map_or(0, |(i, _)| i)
    }

    /// The end of the first word after `at`.
    fn word_after(&self, at: usize) -> usize {
        let mut words = self.text.split_word_bound_indices().filter(|(_, w)| !w.trim().is_empty());
        words.find(|(i, w)| i + w.len() > at).map_or(self.text.len(), |(i, w)| i + w.len())
    }

    fn line_start(&self, at: usize) -> usize {
        self.text.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |i| i + 1)
    }

    fn line_stop(&self, at: usize) -> usize {
        self.text.get(at..).and_then(|s| s.find('\n')).map_or(self.text.len(), |i| at + i)
    }

    /// As many characters into the line at `start` as the caret is into its own.
    fn same_column(&self, start: usize) -> usize {
        let column = self.text.get(self.line_start(self.focus)..self.focus).map_or(0, |s| s.graphemes(true).count());
        let line = self.text.get(start..self.line_stop(start)).unwrap_or_default();
        start + line.grapheme_indices(true).nth(column).map_or(line.len(), |(i, _)| i)
    }

    pub fn left(&mut self, extend: bool) {
        let selection = self.selection();
        let to = if extend || selection.is_empty() { self.before(self.focus) } else { selection.start };
        self.go(to, extend);
    }

    pub fn right(&mut self, extend: bool) {
        let selection = self.selection();
        let to = if extend || selection.is_empty() { self.after(self.focus) } else { selection.end };
        self.go(to, extend);
    }

    pub fn word_left(&mut self, extend: bool) {
        self.go(self.word_before(self.focus), extend);
    }

    pub fn word_right(&mut self, extend: bool) {
        self.go(self.word_after(self.focus), extend);
    }

    pub fn line_home(&mut self, extend: bool) {
        self.go(self.line_start(self.focus), extend);
    }

    pub fn line_end(&mut self, extend: bool) {
        self.go(self.line_stop(self.focus), extend);
    }

    /// Lines end at line breaks; wrapping on screen is not known here.
    pub fn up(&mut self, extend: bool) {
        let start = self.line_start(self.focus);
        let to = if start == 0 { 0 } else { self.same_column(self.line_start(start - 1)) };
        self.go(to, extend);
    }

    pub fn down(&mut self, extend: bool) {
        let stop = self.line_stop(self.focus);
        let to = if stop == self.text.len() { stop } else { self.same_column(stop + 1) };
        self.go(to, extend);
    }

    pub fn select_all(&mut self) {
        self.go(0, false);
        self.go(self.text.len(), true);
    }

    /// The pointer: `byte` is taken back to the grapheme it is in.
    pub fn place(&mut self, byte: usize, extend: bool) {
        let starts = self.text.grapheme_indices(true).map(|(i, _)| i).chain([self.text.len()]);
        let to = starts.take_while(|&i| i <= byte).last().unwrap_or(0);
        self.go(to, extend);
    }
}
