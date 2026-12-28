//! What each key action does.

use gpui_kit::{Context, Div, InteractiveElement as _};
use serde_json::json;
use tubao_nghien_core::{Draft, navigate};

use crate::editing::InText;
use crate::keys;
use crate::window::NghienWindow;

/// Keys that move the selection and then bring the cell it returns into view, or move the caret.
macro_rules! moves {
    ($el:ident, $cx:ident, $($action:ident => $text:expr, |$book:ident, $lines:ident, $page:ident| $body:expr),* $(,)?) => {
        $el$(.on_action($cx.listener(|this: &mut NghienWindow, _: &keys::$action, _, cx| {
            this.arrow(cx, $text, |$book, $lines, $page| $body)
        })))*
    };
}

/// Keys that only act on the text being typed.
macro_rules! in_text {
    ($el:ident, $cx:ident, $($action:ident => $f:expr),* $(,)?) => {
        $el$(.on_action($cx.listener(|this: &mut NghienWindow, _: &keys::$action, _, cx| this.type_into(cx, $f))))*
    };
}

fn text_start(d: &mut Draft) {
    d.place(0, false);
}

fn text_end(d: &mut Draft) {
    d.place(d.text().len(), false);
}

fn select_to_start(d: &mut Draft) {
    d.place(0, true);
}

fn select_to_end(d: &mut Draft) {
    d.place(d.text().len(), true);
}

fn jump_left(d: &mut Draft, extend: bool) {
    if keys::TEXT_JUMP_IS_LINE { d.line_home(extend) } else { d.word_left(extend) }
}

fn jump_right(d: &mut Draft, extend: bool) {
    if keys::TEXT_JUMP_IS_LINE { d.line_end(extend) } else { d.word_right(extend) }
}

fn arrows(el: Div, cx: &mut Context<NghienWindow>) -> Div {
    moves!(el, cx,
        Up => InText::Editing(|d| d.up(false)), |b, l, _page| navigate::move_by(b, l, -1, 0, false),
        Down => InText::Editing(|d| d.down(false)), |b, l, _page| navigate::move_by(b, l, 1, 0, false),
        Left => InText::Editing(|d| d.left(false)), |b, l, _page| navigate::move_by(b, l, 0, -1, false),
        Right => InText::Editing(|d| d.right(false)), |b, l, _page| navigate::move_by(b, l, 0, 1, false),
        SelectUp => InText::Editing(|d| d.up(true)), |b, l, _page| navigate::move_by(b, l, -1, 0, true),
        SelectDown => InText::Editing(|d| d.down(true)), |b, l, _page| navigate::move_by(b, l, 1, 0, true),
        SelectLeft => InText::Editing(|d| d.left(true)), |b, l, _page| navigate::move_by(b, l, 0, -1, true),
        SelectRight => InText::Editing(|d| d.right(true)), |b, l, _page| navigate::move_by(b, l, 0, 1, true),
        JumpUp => InText::Editing(text_start), |b, l, _page| navigate::jump(b, l, -1, 0, false),
        JumpDown => InText::Editing(text_end), |b, l, _page| navigate::jump(b, l, 1, 0, false),
        JumpLeft => InText::Editing(|d| jump_left(d, false)), |b, l, _page| navigate::jump(b, l, 0, -1, false),
        JumpRight => InText::Editing(|d| jump_right(d, false)), |b, l, _page| navigate::jump(b, l, 0, 1, false),
        SelectJumpUp => InText::Editing(select_to_start), |b, l, _page| navigate::jump(b, l, -1, 0, true),
        SelectJumpDown => InText::Editing(select_to_end), |b, l, _page| navigate::jump(b, l, 1, 0, true),
        SelectJumpLeft => InText::Editing(|d| jump_left(d, true)), |b, l, _page| navigate::jump(b, l, 0, -1, true),
        SelectJumpRight => InText::Editing(|d| jump_right(d, true)), |b, l, _page| navigate::jump(b, l, 0, 1, true),
    )
}

fn jumps(el: Div, cx: &mut Context<NghienWindow>) -> Div {
    moves!(el, cx,
        Home => InText::Always(|d| d.line_home(false)), |b, l, _page| navigate::home(b, l, false),
        SelectHome => InText::Always(|d| d.line_home(true)), |b, l, _page| navigate::home(b, l, true),
        SheetStart => InText::Editing(text_start), |b, l, _page| navigate::ctrl_home(b, l, false),
        SelectSheetStart => InText::Editing(select_to_start), |b, l, _page| navigate::ctrl_home(b, l, true),
        SheetEnd => InText::Editing(text_end), |b, l, _page| navigate::ctrl_end(b, l, false),
        SelectSheetEnd => InText::Editing(select_to_end), |b, l, _page| navigate::ctrl_end(b, l, true),
        PageUp => InText::Editing(|_| {}), |b, l, page| navigate::page(b, l, -page, false),
        PageDown => InText::Editing(|_| {}), |b, l, page| navigate::page(b, l, page, false),
        SelectPageUp => InText::Editing(|_| {}), |b, l, page| navigate::page(b, l, -page, true),
        SelectPageDown => InText::Editing(|_| {}), |b, l, page| navigate::page(b, l, page, true),
        Tab => InText::Never, |b, l, _page| navigate::cycle(b, l, true, true),
        BackTab => InText::Never, |b, l, _page| navigate::cycle(b, l, false, true),
        Enter => InText::Never, |b, l, _page| navigate::cycle(b, l, true, false),
        BackEnter => InText::Never, |b, l, _page| navigate::cycle(b, l, false, false),
    )
}

fn text_keys(el: Div, cx: &mut Context<NghienWindow>) -> Div {
    in_text!(el, cx,
        LineEnd => |d| d.line_end(false),
        SelectLineEnd => |d| d.line_end(true),
        WordLeft => |d| d.word_left(false),
        WordRight => |d| d.word_right(false),
        SelectWordLeft => |d| d.word_left(true),
        SelectWordRight => |d| d.word_right(true),
        DeleteWord => Draft::delete_word_back,
        LineBreak => |d| d.insert("\n"),
    )
}

fn editing_keys(el: Div, cx: &mut Context<NghienWindow>) -> Div {
    el.on_action(cx.listener(|this, _: &keys::EditCell, _, cx| this.edit_cell(cx)))
        .on_action(cx.listener(|this, _: &keys::Cancel, _, cx| this.cancel(cx)))
        .on_action(cx.listener(|this, _: &keys::Backspace, _, cx| this.erase(Draft::backspace, cx)))
        .on_action(cx.listener(|this, _: &keys::Delete, _, cx| this.erase(Draft::delete, cx)))
        .on_action(cx.listener(|this, _: &keys::Undo, _, cx| this.step_history(false, cx)))
        .on_action(cx.listener(|this, _: &keys::Redo, _, cx| this.step_history(true, cx)))
        .on_action(cx.listener(|this, _: &keys::Bold, _, cx| this.command("home.bold", json!({}), cx)))
        .on_action(cx.listener(|this, _: &keys::Italic, _, cx| this.command("home.italic", json!({}), cx)))
        .on_action(cx.listener(|this, _: &keys::Underline, _, cx| this.command("home.underline", json!({}), cx)))
        .on_action(cx.listener(|this, _: &keys::CopyCells, _, cx| this.copy(false, cx)))
        .on_action(cx.listener(|this, _: &keys::CutCells, _, cx| this.copy(true, cx)))
        .on_action(cx.listener(|this, _: &keys::PasteCells, _, cx| this.paste(cx)))
}

pub(crate) fn register(el: Div, cx: &mut Context<NghienWindow>) -> Div {
    let el = jumps(arrows(el, cx), cx);
    let el = editing_keys(text_keys(el, cx), cx);
    el.on_action(cx.listener(|this, _: &keys::SelectAll, _, cx| this.select_everything(cx)))
        .on_action(cx.listener(|this, _: &keys::NextSheet, _, cx| this.step_sheet(1, cx)))
        .on_action(cx.listener(|this, _: &keys::PreviousSheet, _, cx| this.step_sheet(-1, cx)))
        .on_action(cx.listener(|this, _: &keys::Open, window, cx| this.request_open(window, cx)))
        .on_action(cx.listener(|this, _: &keys::Save, window, cx| this.save(false, window, cx)))
        .on_action(cx.listener(|this, _: &keys::SaveAs, window, cx| this.save(true, window, cx)))
        .on_action(cx.listener(|this, _: &keys::CloseWindow, window, cx| this.close(window, cx)))
        .on_action(cx.listener(|this, _: &keys::Quit, window, cx| this.quit(window, cx)))
}
