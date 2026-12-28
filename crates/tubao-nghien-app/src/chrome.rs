//! What surrounds the grid: the toolbar, the sheet tabs and the status line.

use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, px, rgb,
};
use gridcraft_core::region::EN_US;
use gridcraft_core::{CellRef, Value};
use gridcraft_engine::display::{edit_text_in, format_in, formula_hidden};
use serde_json::json;

use crate::borders::colour as colour_of;
use crate::strings;
use crate::window::NghienWindow;

/// Most characters of a cell shown beside the address.
const CONTENT_CHARS: usize = 300;
const LINE: u32 = 0xd0d0d5;
const QUIET: u32 = 0x55555d;

/// A toolbar button. The keyboard stays with the grid.
fn tool(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    cx: &mut Context<NghienWindow>,
    run: fn(&mut NghienWindow, &mut Window, &mut Context<NghienWindow>),
) -> Button {
    Button::new(id).ghost().flex_none().label(label).disabled(!enabled).on_click(cx.listener(move |this, _, window, cx| {
        window.focus(&this.focus, cx);
        run(this, window, cx);
    }))
}

/// `text` on one line, cut short.
fn one_line(text: &str) -> String {
    let mut out: String = text.chars().take(CONTENT_CHARS).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.chars().nth(CONTENT_CHARS).is_some() {
        out.push('…');
    }
    out
}

impl NghienWindow {
    /// `B3`, or the size of the current area as `3R x 2C`.
    pub fn address(&self) -> String {
        let selection = self.book.selection();
        if !self.several_selected() || selection.current().is_single() {
            return selection.active.a1();
        }
        let area = selection.current();
        format!("{}R x {}C", area.height(), area.width())
    }

    /// What the active cell holds, as it would be typed.
    pub fn content(&self) -> String {
        let (wb, sheet, at): (_, _, CellRef) = (self.book.workbook(), self.book.sheet(), self.book.selection().active);
        let formula = sheet.cell(at).is_some_and(|c| c.formula.is_some()) || sheet.spill.contains_key(&at);
        if formula && formula_hidden(wb, sheet, at) {
            return String::new();
        }
        one_line(&edit_text_in(wb, sheet, at, self.book.region()))
    }

    pub(crate) fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (saving, undo, redo) = (self.is_saving(), self.can_step(false), self.can_step(true));
        let buttons = [
            tool("open", strings::OPEN, true, cx, |this, window, cx| this.request_open(window, cx)),
            tool("save", strings::SAVE, !saving, cx, |this, window, cx| this.save(false, window, cx)),
            tool("undo", strings::UNDO, undo, cx, |this, _, cx| this.step_history(false, cx)),
            tool("redo", strings::REDO, redo, cx, |this, _, cx| this.step_history(true, cx)),
            tool("bold", strings::BOLD, true, cx, |this, _, cx| this.command("home.bold", json!({}), cx)),
            tool("italic", strings::ITALIC, true, cx, |this, _, cx| this.command("home.italic", json!({}), cx)),
            tool("underline", strings::UNDERLINE, true, cx, |this, _, cx| this.command("home.underline", json!({}), cx)),
        ];
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .h(px(38.))
            .border_b_1()
            .border_color(rgb(LINE))
            .children(buttons)
            .child(
                div()
                    .flex_none()
                    .w(px(120.))
                    .px(px(6.))
                    .py(px(2.))
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(LINE))
                    .text_size(px(13.))
                    .child(SharedString::from(self.address())),
            )
            .child(self.formula_bar(cx))
            .children(self.agent_controls(cx))
    }

    /// The offer of the copies left unsaved, one at a time.
    pub(crate) fn offer_bar(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let line = one_line(&self.offer_line()?);
        let restore = tool("restore-copy", strings::RESTORE, true, cx, |this, window, cx| this.restore_offer(window, cx));
        let dismiss = tool("drop-copy", strings::DROP, true, cx, |this, window, cx| this.drop_offer(window, cx));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .h(px(34.))
                .border_b_1()
                .border_color(rgb(LINE))
                .text_size(px(13.))
                .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(SharedString::from(line)))
                .child(restore.w(px(80.)))
                .child(dismiss.w(px(80.))),
        )
    }

    /// The switch that lets an agent in, and what takes it out again.
    fn agent_controls(&mut self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        let allowed = self.agent_allowed();
        let switch = Switch::new("agent").label(strings::AGENT_SWITCH).checked(allowed).on_click(cx.listener(|this, on: &bool, window, cx| {
            window.focus(&this.focus, cx);
            this.set_agent_allowed(*on, cx);
        }));
        let stop = tool("stop-agent", strings::STOP_AGENT, allowed, cx, |this, _, cx| this.set_agent_allowed(false, cx));
        let undo = tool("undo-agent", strings::UNDO_AGENT, self.can_undo_agent(), cx, |this, _, cx| this.undo_agent_turn(cx));
        [div().flex_none().text_size(px(13.)).child(switch).into_any_element(), stop.into_any_element(), undo.into_any_element()]
    }

    /// What the active cell holds, or the draft when there is one.
    fn formula_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.draft().is_some();
        let content = (!editing).then(|| SharedString::from(self.content()));
        let (place, paint): (Entity<Self>, Entity<Self>) = (cx.entity(), cx.entity());
        let drawn = canvas(
            move |bounds, _, cx| place.update(cx, |this, _| this.bar = bounds),
            move |_, (), window, cx| paint.update(cx, |this, cx| this.paint_bar_editor(window, cx)),
        );
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .flex()
            .items_center()
            .when(editing, |d| d.bg(rgb(0xffffff)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::formula_down))
            .child(drawn.absolute().top_0().left_0().size_full())
            .children(
                content.map(|text| {
                    div().flex_1().min_w_0().px(px(4.)).text_size(px(13.)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(text)
                }),
            )
    }

    pub(crate) fn tab_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let wb = self.book.workbook();
        let current = self.book.sheet_index();
        let tabs = self.visible_sheets().into_iter().filter_map(|index| {
            let sheet = wb.sheet(index)?;
            let colour = sheet.tab_color.and_then(|c| c.resolve(&wb.theme));
            let active = index == current;
            Some(
                div()
                    .id(("tab", index))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .px(px(12.))
                    .pt(px(3.))
                    .border_r_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(if active { 0xffffff } else { 0xf6f6f7 }))
                    .font_weight(if active { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .child(SharedString::from(sheet.name.clone()))
                    .child(div().mt(px(2.)).h(px(3.)).when_some(colour, |d, c| d.bg(colour_of(c))))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.activate_sheet(index, cx);
                    })),
            )
        });
        let tabs: Vec<_> = tabs.collect();
        div()
            .id("tabs")
            .flex()
            .flex_none()
            .h(px(28.))
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&self.tabs)
            .text_size(px(12.))
            .border_t_1()
            .border_color(rgb(LINE))
            .children(tabs)
    }

    /// Average, count and sum, when there is more than one cell or a number selected.
    pub fn stats_line(&self) -> Option<String> {
        if self.is_counting() {
            return Some(strings::COUNTING.into());
        }
        let stats = self.stats().filter(|s| s.count > 0 && (s.numeric > 0 || self.several_selected()))?;
        let number = |n: f64| format_in(&Value::Number(n), "General", self.book.workbook(), self.book.region()).text;
        let mut parts = Vec::new();
        parts.extend(stats.average.map(|a| format!("{}: {}", strings::AVERAGE, number(a))));
        parts.push(format!("{}: {}", strings::COUNT, stats.count));
        if stats.numeric > 0 {
            parts.push(format!("{}: {}", strings::SUM, number(stats.sum)));
        }
        Some(parts.join("    "))
    }

    /// The region in use; a click takes the other one. The keyboard stays with the grid.
    fn region_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.region().tag == EN_US.tag { strings::REGION_US } else { strings::REGION_VIETNAM };
        div()
            .id("region")
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .px(px(6.))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(0xe8e8ec)))
            .child(label)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.toggle_region(cx);
            }))
    }

    pub(crate) fn status_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let message = self.message().unwrap_or_default().to_string();
        let missing = self.missing_line();
        let copy = self.copy_problem().map(str::to_string);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .px(px(12.))
            .h(px(24.))
            .text_size(px(12.))
            .text_color(rgb(QUIET))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(SharedString::from(message)))
            .children(copy.map(|line| div().whitespace_nowrap().child(SharedString::from(line))))
            .children(missing.map(|line| div().whitespace_nowrap().child(line)))
            .children(self.stats_line().map(|line| div().flex_none().child(SharedString::from(line))))
            .child(self.region_button(cx))
    }
}
