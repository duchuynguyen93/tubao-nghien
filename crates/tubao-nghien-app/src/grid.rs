//! The grid: the canvas it is painted on, the mouse, the wheel and the scrollbars.

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, ContentMask, Context, DispatchPhase, ElementInputHandler, Entity, InteractiveElement as _, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, ScrollEvent, Styled as _, Window, canvas, div, px,
};
use gridcraft_core::CellRef;
use tubao_nghien_core::cells::PaneCells;
use tubao_nghien_core::geometry::{Hit, Rect, Viewport};
use tubao_nghien_core::navigate::{self, Pick};

use crate::paint::{self, Frame};
use crate::window::NghienWindow;

/// Thickness of the scrollbars.
pub const BAR: f32 = 12.0;
const MIN_THUMB: f32 = 24.0;
/// How often dragging past an edge scrolls on.
const TICK: Duration = Duration::from_millis(30);

/// What the held mouse button is doing.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Drag {
    /// Selecting from a cell or a header. `scrolled`: it began past the frozen columns and rows.
    Select { what: Select, pointer: (f64, f64), scrolled: (bool, bool) },
    /// A scrollbar's thumb, held `grab` from its start; `max` is the scroll at the track's end.
    Bar { vertical: bool, grab: f32, max: f64 },
    /// A column's right edge, taken at `from`, now at `to`; `width` on screen before.
    Column { col: u32, width: f64, from: f64, to: f64 },
    /// Selecting in the text being typed.
    Text { in_bar: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Select {
    Cells,
    Rows,
    Cols,
}

/// One scrollbar, in grid coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub track: Rect,
    pub thumb: Rect,
    pub max: f64,
}

/// Where the unfrozen cells begin on screen.
fn split(view: &Viewport) -> (f64, f64) {
    let x = view.panes().iter().find(|p| !p.frozen_cols).map_or(view.header_w, |p| f64::from(p.rect.left));
    let y = view.panes().iter().find(|p| !p.frozen_rows).map_or(view.header_h, |p| f64::from(p.rect.top));
    (x, y)
}

fn bar(vertical: bool, view: &Viewport, max: f64) -> Bar {
    let split = split(view);
    let (length, seen) = if vertical { (view.height, view.height - split.1) } else { (view.width, view.width - split.0) };
    let (length, seen) = (length as f32, seen.max(1.0));
    let track = if vertical {
        Rect { left: view.width as f32, top: 0.0, right: view.width as f32 + BAR, bottom: length }
    } else {
        Rect { left: 0.0, top: view.height as f32, right: length, bottom: view.height as f32 + BAR }
    };
    let size = ((seen / (max + seen)) as f32 * length).max(MIN_THUMB).min(length);
    let at = if max > 0.0 { ((if vertical { view.scroll.1 } else { view.scroll.0 }) / max) as f32 * (length - size) } else { 0.0 };
    let thumb = if vertical {
        Rect { left: track.left + 2.0, top: at, right: track.right - 2.0, bottom: at + size }
    } else {
        Rect { left: at, top: track.top + 2.0, right: at + size, bottom: track.bottom - 2.0 }
    };
    Bar { track, thumb, max }
}

fn pick(modifiers: Modifiers, cx: &App) -> Pick {
    if modifiers.shift {
        Pick::Extend
    } else if modifiers.secondary(cx) {
        Pick::Add
    } else {
        Pick::New
    }
}

impl NghienWindow {
    /// Both scrollbars: vertical, then horizontal.
    pub fn scrollbars(&mut self) -> (Bar, Bar) {
        let selection = self.book.selection();
        let area = selection.current();
        // A whole row or column "ends" at the edge of the sheet; that is not how far one has gone.
        let far = (!area.is_full_cols() && !area.is_full_rows()).then(|| selection.moving_end());
        let view = self.viewport();
        let max = view.max_scroll(far);
        (bar(true, &view, max.1), bar(false, &view, max.0))
    }

    fn local(&self, position: Point<Pixels>) -> (f64, f64) {
        let p = position - self.grid.origin;
        (f64::from(f32::from(p.x)), f64::from(f32::from(p.y)))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.end_drag();
        if self.cell_box(window).is_some_and(|b| b.contains(event.position)) {
            self.point_in_text(false, event.position, event.modifiers.shift, window);
            self.drag = Some(Drag::Text { in_bar: false });
            cx.notify();
            return;
        }
        let (x, y) = self.local(event.position);
        let view = self.viewport();
        match (x >= view.width, y >= view.height) {
            (true, true) => {}
            (true, false) => self.bar_down(true, y as f32, cx),
            (false, true) => self.bar_down(false, x as f32, cx),
            (false, false) => self.cells_down(&view, (x, y), event, cx),
        }
    }

    /// The formula bar. Clicking it starts editing the active cell.
    pub(crate) fn formula_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.end_drag();
        if self.draft.is_none() {
            self.message = None;
            if !self.begin_draft(self.book.selection().active, false, cx) {
                return;
            }
            // Lay the text out from its start, as it was just shown.
            self.type_into(cx, |d| d.place(0, false));
        }
        self.point_in_text(true, event.position, event.modifiers.shift, window);
        self.drag = Some(Drag::Text { in_bar: true });
        cx.notify();
    }

    /// Grab the thumb, or go one screen towards the click.
    fn bar_down(&mut self, vertical: bool, at: f32, cx: &mut Context<Self>) {
        let bars = self.scrollbars();
        let bar = if vertical { bars.0 } else { bars.1 };
        let (from, to) = if vertical { (bar.thumb.top, bar.thumb.bottom) } else { (bar.thumb.left, bar.thumb.right) };
        if at >= from && at < to {
            self.drag = Some(Drag::Bar { vertical, grab: at - from, max: bar.max });
            return;
        }
        let view = self.viewport();
        let split = split(&view);
        let step = if at < from { -1.0 } else { 1.0 };
        let (x, y) = view.scroll;
        self.set_scroll(if vertical { (x, y + step * (view.height - split.1)) } else { (x + step * (view.width - split.0), y) });
        cx.notify();
    }

    /// The hit is worked out from the view as it was clicked: writing the draft may move things.
    fn cells_down(&mut self, view: &Viewport, (x, y): (f64, f64), event: &MouseDownEvent, cx: &mut Context<Self>) {
        let how = pick(event.modifiers, cx);
        let split = split(view);
        let edge = view.col_edge_at(x, y);
        let hit = view.cell_at(x, y);
        self.message = None;
        if !self.finish_draft(cx) {
            return;
        }
        if let Some(col) = edge {
            self.drag = Some(Drag::Column { col, width: view.col_width(col), from: x, to: x });
            return;
        }
        let lines = self.lines();
        let what = match hit {
            Hit::Corner => {
                self.select_all(cx);
                return;
            }
            Hit::ColHeader(col) => {
                navigate::select_col(&mut self.book, &lines, col, how);
                Select::Cols
            }
            Hit::RowHeader(row) => {
                navigate::select_row(&mut self.book, &lines, row, how);
                Select::Rows
            }
            Hit::Cell(cell) => {
                match how {
                    Pick::Extend => navigate::drag_to(&mut self.book, &lines, cell),
                    Pick::Add => navigate::add_cell(&mut self.book, &lines, cell),
                    Pick::New => navigate::select_cell(&mut self.book, &lines, cell),
                };
                if how == Pick::New && event.click_count >= 2 {
                    self.selection_changed(cx);
                    self.begin_draft(cell, false, cx);
                    return;
                }
                Select::Cells
            }
        };
        self.drag = Some(Drag::Select { what, pointer: (x, y), scrolled: (x >= split.0, y >= split.1) });
        self.selection_changed(cx);
    }

    /// Tells the pointer apart over a column edge.
    fn hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, y) = self.local(position);
        let view = self.viewport();
        let on_edge = x >= 0.0 && x < view.width && view.col_edge_at(x, y).is_some();
        if on_edge != self.resize_hover {
            self.resize_hover = on_edge;
            cx.notify();
        }
    }

    /// The columns a dragged edge resizes: the selected whole columns it is among, else itself.
    fn resized(&self, col: u32) -> RangeInclusive<u32> {
        let chosen = self.book.selection().ranges.iter().find(|r| r.is_full_cols() && (r.start.col..=r.end.col).contains(&col));
        chosen.map_or(col..=col, |r| r.start.col..=r.end.col)
    }

    fn resize(&mut self, col: u32, width: f64, cx: &mut Context<Self>) {
        // The model's widths are at 100%.
        let width = width.max(0.0) / self.viewport().zoom;
        let cols = self.resized(col);
        if let Err(why) = self.book.set_column_width(cols, width) {
            self.message = Some(why.into());
        }
        // Without revealing the active cell: the view stays on what was resized.
        self.written(cx);
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(Drag::Column { col, width, from, to }) = self.drag
            && from != to
        {
            self.resize(col, width + to - from, cx);
            cx.notify();
        }
        self.end_drag();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            self.hover(event.position, cx);
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag();
            return;
        }
        let at = self.local(event.position);
        match drag {
            Drag::Bar { vertical, grab, max } => self.drag_thumb(vertical, grab, max, at, cx),
            Drag::Select { what, scrolled, .. } => {
                self.drag = Some(Drag::Select { what, pointer: at, scrolled });
                self.extend_to_pointer(cx);
                if self.overshoot() != (0.0, 0.0) {
                    self.start_autoscroll(cx);
                }
            }
            Drag::Column { col, width, from, .. } => {
                self.drag = Some(Drag::Column { col, width, from, to: at.0 });
                cx.notify();
            }
            Drag::Text { in_bar } => {
                self.point_in_text(in_bar, event.position, true, window);
                cx.notify();
            }
        }
    }

    fn drag_thumb(&mut self, vertical: bool, grab: f32, max: f64, (x, y): (f64, f64), cx: &mut Context<Self>) {
        let view = self.viewport();
        let bar = bar(vertical, &view, max);
        let (length, size, at) =
            if vertical { (bar.track.height(), bar.thumb.height(), y as f32) } else { (bar.track.width(), bar.thumb.width(), x as f32) };
        let to = f64::from(((at - grab) / (length - size).max(1.0)).clamp(0.0, 1.0)) * max;
        let (sx, sy) = view.scroll;
        self.set_scroll(if vertical { (sx, to) } else { (to, sy) });
        cx.notify();
    }

    /// Moves the end of the selection to the cell under (or nearest to) the pointer.
    fn extend_to_pointer(&mut self, cx: &mut Context<Self>) {
        let Some(Drag::Select { what, pointer: (x, y), scrolled }) = self.drag else { return };
        let view = self.viewport();
        let split = split(&view);
        // Coming from the scrolled side, the frozen lines aren't what is wanted while there is
        // still something to scroll back to.
        let low = |from_scrolled: bool, scroll: f64, split: f64, header: f64| if from_scrolled && scroll > 0.0 { split } else { header };
        let x = x.max(low(scrolled.0, view.scroll.0, split.0, view.header_w));
        let y = y.max(low(scrolled.1, view.scroll.1, split.1, view.header_h));
        let cell: CellRef = view.nearest_cell(x, y);
        let lines = self.lines();
        let before = self.book.selection().ranges.clone();
        match what {
            Select::Cells => navigate::drag_to(&mut self.book, &lines, cell),
            Select::Rows => navigate::select_row(&mut self.book, &lines, cell.row, Pick::Extend),
            Select::Cols => navigate::select_col(&mut self.book, &lines, cell.col, Pick::Extend),
        };
        if self.book.selection().ranges != before {
            self.selection_changed(cx);
        }
    }

    /// How far past the cells the pointer is dragging, signed, per axis.
    fn overshoot(&mut self) -> (f64, f64) {
        let Some(Drag::Select { what, pointer: (x, y), scrolled }) = self.drag else { return (0.0, 0.0) };
        let view = self.viewport();
        let split = split(&view);
        let past = |at: f64, header: f64, split: f64, end: f64, from_scrolled: bool, scroll: f64| {
            let start = if from_scrolled { split } else { header };
            if at >= end {
                at - end + 1.0
            } else if at < start && scroll > 0.0 {
                at - start
            } else {
                0.0
            }
        };
        let dx = past(x, view.header_w, split.0, view.width, scrolled.0, view.scroll.0);
        let dy = past(y, view.header_h, split.1, view.height, scrolled.1, view.scroll.1);
        match what {
            Select::Cells => (dx, dy),
            Select::Rows => (0.0, dy),
            Select::Cols => (dx, 0.0),
        }
    }

    fn start_autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.autoscroll.is_some() {
            return;
        }
        self.autoscroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !this.update(cx, |this, cx| this.autoscroll_tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let (dx, dy) = self.overshoot();
        if (dx, dy) == (0.0, 0.0) {
            self.autoscroll = None;
            return false;
        }
        let step = |over: f64| if over == 0.0 { 0.0 } else { over.signum() * (8.0 + over.abs().min(120.0)) };
        let (x, y) = self.scroll();
        self.set_scroll((x + step(dx), y + step(dy)));
        self.extend_to_pointer(cx);
        cx.notify();
        true
    }

    pub(crate) fn end_drag(&mut self) {
        self.drag = None;
        self.autoscroll = None;
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let mut delta = event.delta.pixel_delta(px(20.));
        // Not every system turns Shift+wheel sideways itself.
        if event.modifiers.shift && delta.x == px(0.) {
            delta = gpui_kit::point(delta.y, px(0.));
        }
        let (x, y) = self.scroll();
        self.set_scroll((x - f64::from(f32::from(delta.x)), y - f64::from(f32::from(delta.y))));
        cx.notify();
    }

    /// Reads what is in view, ready to paint.
    fn prepare(&mut self, bounds: Bounds<Pixels>) -> Frame {
        self.grid = bounds;
        let view = self.viewport();
        let bars = self.scrollbars();
        let (wb, index) = (self.book.workbook(), self.book.sheet_index());
        let panes: Vec<PaneCells> = view.panes().iter().map(|p| PaneCells::read(wb, index, p, view.lines(), &mut self.looks)).collect();
        self.cells_drawn = panes.iter().map(|p| p.cells.len()).sum();
        let now = Instant::now();
        self.first_frame_at.get_or_insert(now);
        if self.has_loaded_file() {
            self.file_shown_at.get_or_insert(now);
        }
        let gridlines = self.book.sheet().show_gridlines;
        let guide = match self.drag {
            // Never left of the column's own left edge.
            Some(Drag::Column { width, from, to, .. }) => Some((from + (to - from).max(-width)) as f32),
            _ => None,
        };
        let shown = self.book.sheet().uid.get();
        let agent = self.book.agent_selection().filter(|(sheet, _)| *sheet == shown).map(|(_, s)| s.clone());
        Frame {
            view,
            panes,
            bars,
            gridlines,
            guide,
            agent,
            selection: self.book.selection().clone(),
            wb: self.book.workbook().clone(),
            region: self.book.region(),
        }
    }

    pub(crate) fn grid_area(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity: Entity<Self> = cx.entity();
        let (prepare, paint) = (entity.clone(), entity);
        let resizing = self.resize_hover || matches!(self.drag, Some(Drag::Column { .. }));
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(resizing, |d| d.cursor_col_resize())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|this, event, _, cx| this.wheel(event, cx)))
            .child(
                canvas(
                    move |bounds, _, cx| prepare.update(cx, |this, _| this.prepare(bounds)),
                    move |bounds, frame, window, cx| paint_grid(bounds, frame, &paint, window, cx),
                )
                .size_full(),
            )
    }
}

fn paint_grid(bounds: Bounds<Pixels>, frame: Frame, entity: &Entity<NghienWindow>, window: &mut Window, cx: &mut App) {
    let focus = entity.read(cx).focus.clone();
    window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        entity.update(cx, |this, cx| {
            paint::paint(&frame, bounds.origin, &mut this.fonts, window, cx);
            this.paint_cell_editor(window, cx);
        });
    });
    // Drags go on outside the grid.
    let drag = entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            drag.update(cx, |this, cx| this.mouse_move(event, window, cx));
        }
    });
    let release = entity.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            release.update(cx, |this, cx| this.release(cx));
        }
    });
}
