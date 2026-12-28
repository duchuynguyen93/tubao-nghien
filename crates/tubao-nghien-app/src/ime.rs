//! What the system's input method sees: the draft, or an empty text when nothing is being typed.

use std::ops::Range;

use gpui_kit::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use tubao_nghien_core::Draft;
use tubao_nghien_core::offsets::utf16_to_byte;

use crate::window::NghienWindow;

/// Keys such as Escape arrive as control characters.
fn typable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

impl NghienWindow {
    /// The draft typing goes to, opened on the active cell if there is none.
    fn draft_for_typing(&mut self, cx: &mut Context<Self>) -> bool {
        if self.draft.is_some() {
            return true;
        }
        self.message = None;
        self.begin_draft(self.book.selection().active, true, cx)
    }
}

impl EntityInputHandler for NghienWindow {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let (text, actual) = self.draft.as_ref().map_or_else(|| (String::new(), 0..0), |d| d.ime_text_for_range(range));
        *adjusted = Some(actual);
        Some(text)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let draft = self.draft.as_ref();
        let range = draft.map_or(0..0, Draft::ime_selected);
        let reversed = draft.is_some_and(|d| d.caret() < d.selection().end);
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.draft.as_ref().and_then(Draft::ime_marked)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.draft.as_ref().is_some_and(|d| d.marked().is_some()) {
            self.type_into(cx, Draft::unmark);
        }
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let kept = typable(text);
        // A control character alone is not "insert nothing", which would delete the selection.
        if kept.is_empty() && (!text.is_empty() || self.draft.is_none()) {
            return;
        }
        if self.draft_for_typing(cx) {
            self.type_into(cx, |d| d.ime_replace(range, &kept));
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft.is_none() && new_text.is_empty() {
            return;
        }
        if self.draft_for_typing(cx) {
            self.type_into(cx, |d| d.ime_set_marked(range, new_text, selected));
        }
    }

    /// Where the input method puts its candidate window.
    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let Some(byte) = self.draft.as_ref().map(|d| utf16_to_byte(d.text(), range.start)) else {
            return self.active_cell_bounds();
        };
        self.caret_bounds(byte, window)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
