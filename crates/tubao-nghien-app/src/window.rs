//! The window's state: the open book, where each sheet is scrolled to, and what runs in the
//! background for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use gpui_kit::{
    AppContext as _, Bounds, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Styled as _, Task, Window, div, rgb,
};
use gridcraft_core::region::Region;
use gridcraft_core::{CellRef, RangeRef};
use gridcraft_model::{Visibility, Workbook};
use tubao_nghien_core::cells::Looks;
use tubao_nghien_core::geometry::{SheetLines, Viewport};
use tubao_nghien_core::missing::missing;
use tubao_nghien_core::navigate;
use tubao_nghien_core::settings::{self, Settings};
use tubao_nghien_core::stats::{self, Stats};
use tubao_nghien_core::{Book, Draft};
use tubao_nghien_mcp::APP_NAME;

use crate::agent::Door;
use crate::draft_view::Shift;
use crate::files::Files;
use crate::grid::{BAR, Drag};
use crate::recovery::Copies;
use crate::text::Fonts;
use crate::{Config, keys, strings};

/// Selections with at most this many cells inside the used range are counted right away.
const COUNT_NOW: u64 = 4096;

#[derive(Default)]
struct Counting {
    cancel: Arc<AtomicBool>,
    seq: u64,
    result: Option<Stats>,
    pending: bool,
}

pub struct NghienWindow {
    pub(crate) book: Book,
    pub(crate) data_dir: PathBuf,
    pub(crate) focus: FocusHandle,
    /// The cell being typed into; not in the workbook until written.
    pub(crate) draft: Option<Draft>,
    /// The caret is in the formula bar.
    pub(crate) in_bar: bool,
    /// How far the draft is scrolled in its cell and in the formula bar.
    pub(crate) shifts: (Shift, Shift),
    /// The formula bar, in window coordinates, as last drawn.
    pub(crate) bar: Bounds<Pixels>,
    /// The pointer is on a column edge.
    pub(crate) resize_hover: bool,
    pub(crate) files: Files,
    pub(crate) door: Door,
    pub(crate) copies: Copies,
    pub(crate) lines: Option<Arc<SheetLines>>,
    pub(crate) looks: Looks,
    pub(crate) fonts: Fonts,
    /// Scroll of each sheet that has been looked at, by the sheet's uid.
    pub(crate) scrolls: HashMap<u64, (f64, f64)>,
    /// The grid and its scrollbars, in window coordinates, as last drawn.
    pub(crate) grid: Bounds<Pixels>,
    pub(crate) drag: Option<Drag>,
    pub(crate) autoscroll: Option<Task<()>>,
    pub(crate) tabs: ScrollHandle,
    pub(crate) message: Option<SharedString>,
    counting: Counting,
    pub(crate) missing: Option<(Weak<Workbook>, usize, Option<SharedString>)>,
    title: String,
    edited: bool,
    pub(crate) loaded: bool,
    pub(crate) first_frame_at: Option<Instant>,
    pub(crate) file_shown_at: Option<Instant>,
    pub(crate) cells_drawn: usize,
}

/// Drops something large away from the UI thread.
pub(crate) fn discard<T: Send + 'static>(value: T, cx: &mut Context<NghienWindow>) {
    cx.background_spawn(async move { drop(value) }).detach();
}

impl NghienWindow {
    pub fn new(config: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let entity = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| entity.update(cx, |this, cx| this.should_close(window, cx)).unwrap_or(true));
        let mut book = Book::blank();
        book.set_region(config.region);
        let mut this = Self {
            book,
            data_dir: config.data_dir.clone(),
            focus,
            draft: None,
            in_bar: false,
            shifts: (Shift::default(), Shift::default()),
            bar: Bounds::default(),
            resize_hover: false,
            files: Files::new(config.dialogs),
            door: Door::new(cx),
            copies: Copies::new(&config.data_dir, cx),
            lines: None,
            looks: Looks::default(),
            fonts: Fonts::new(window),
            scrolls: HashMap::new(),
            grid: Bounds::default(),
            drag: None,
            autoscroll: None,
            tabs: ScrollHandle::new(),
            message: None,
            counting: Counting::default(),
            missing: None,
            title: String::new(),
            edited: false,
            loaded: false,
            first_frame_at: None,
            file_shown_at: None,
            cells_drawn: 0,
        };
        if let Some(file) = config.file {
            this.open(file, window, cx);
        }
        this
    }

    // ---- what tests and `main` look at ----

    pub fn book(&self) -> &Book {
        &self.book
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn first_frame_at(&self) -> Option<Instant> {
        self.first_frame_at
    }

    /// When the first frame with an opened file was drawn.
    pub fn file_shown_at(&self) -> Option<Instant> {
        self.file_shown_at
    }

    /// How numbers and dates are typed and shown.
    pub fn region(&self) -> &'static Region {
        self.book.region()
    }

    /// The status bar's button. A draft stays open and is still read as it was begun.
    pub fn toggle_region(&mut self, cx: &mut Context<Self>) {
        let region = settings::other(self.book.region());
        self.book.set_region(region);
        if let Err(why) = (Settings { region }).save(&self.data_dir) {
            self.message = Some(why.into());
        }
        cx.notify();
    }

    /// The window's title.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn has_loaded_file(&self) -> bool {
        self.loaded
    }

    /// Where the grid and its scrollbars are in the window.
    pub fn grid_bounds(&self) -> Bounds<Pixels> {
        self.grid
    }

    /// Cells handed to the painter in the last frame.
    pub fn cells_drawn(&self) -> usize {
        self.cells_drawn
    }

    /// Count, sum and average of the selection, when they are known.
    pub fn stats(&self) -> Option<Stats> {
        self.counting.result
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn is_autoscrolling(&self) -> bool {
        self.autoscroll.is_some()
    }

    // ---- where things are ----

    pub(crate) fn lines(&mut self) -> Arc<SheetLines> {
        let sheet = self.book.sheet();
        match &self.lines {
            Some(lines) if lines.is_current(sheet) => lines.clone(),
            _ => {
                let lines = Arc::new(SheetLines::of(sheet));
                self.lines = Some(lines.clone());
                lines
            }
        }
    }

    /// The current sheet as the grid shows it now. Also settles the sheet's scroll.
    pub fn viewport(&mut self) -> Viewport {
        let lines = self.lines();
        let sheet = self.book.sheet().clone();
        let uid = sheet.uid.get();
        let width = f64::from(f32::from(self.grid.size.width) - BAR).max(0.0);
        let height = f64::from(f32::from(self.grid.size.height) - BAR).max(0.0);
        let known = self.scrolls.get(&uid).copied();
        let mut view = Viewport::new(&sheet, lines.clone(), width, height, known.unwrap_or_default());
        // Nothing is known about the size before the first frame.
        if width <= 0.0 {
            return view;
        }
        let top_left = self.book.view_top_left();
        let frozen = CellRef::new(view.freeze.0, view.freeze.1);
        if known.is_none() && top_left != CellRef::default() && top_left != frozen {
            view = Viewport::new(&sheet, lines, width, height, view.scroll_to(top_left));
        }
        self.scrolls.insert(uid, view.scroll);
        view
    }

    pub fn scroll(&self) -> (f64, f64) {
        self.scrolls.get(&self.book.sheet().uid.get()).copied().unwrap_or_default()
    }

    /// Scrolls the current sheet, as far as the sheet goes.
    pub fn set_scroll(&mut self, to: (f64, f64)) {
        self.scrolls.insert(self.book.sheet().uid.get(), to);
        self.viewport();
    }

    // ---- selection ----

    /// Runs a key that moves the selection and returns the cell to bring into view. `page` is how
    /// many rows PageUp and PageDown go.
    pub(crate) fn navigate(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Book, &SheetLines, i64) -> CellRef) {
        self.message = None;
        if !self.finish_draft(cx) {
            return;
        }
        let lines = self.lines();
        let page = self.page_rows();
        let cell = f(&mut self.book, &lines, page);
        self.reveal(cell);
        self.selection_changed(cx);
    }

    fn page_rows(&mut self) -> i64 {
        let view = self.viewport();
        let whole = view.panes().iter().find(|p| !p.frozen_rows).map(|p| {
            let inside = |l: &&tubao_nghien_core::geometry::Line| l.start >= p.rect.top - 0.5 && l.end <= p.rect.bottom + 0.5;
            p.rows.iter().filter(inside).count()
        });
        i64::try_from(whole.unwrap_or(1)).unwrap_or(1).max(1)
    }

    pub(crate) fn reveal(&mut self, cell: CellRef) {
        let area: RangeRef = self.book.selection().current();
        let view = self.viewport();
        let (x, y) = view.reveal(cell);
        // Stretching a whole column or row must not run off to its far end.
        let x = if area.is_full_rows() { view.scroll.0 } else { x };
        let y = if area.is_full_cols() { view.scroll.1 } else { y };
        self.set_scroll((x, y));
    }

    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        if !self.finish_draft(cx) {
            return;
        }
        navigate::select_all(&mut self.book);
        self.selection_changed(cx);
    }

    /// Whether more than one cell is selected, a merged area being one.
    pub(crate) fn several_selected(&self) -> bool {
        let selection = self.book.selection();
        !(selection.is_single_cell() || selection.is_one_merged_cell(self.book.sheet()))
    }

    /// Starts counting the new selection; a count still running is told to stop.
    pub(crate) fn selection_changed(&mut self, cx: &mut Context<Self>) {
        self.counting.cancel.store(true, Ordering::Relaxed);
        self.counting = Counting { seq: self.counting.seq + 1, ..Counting::default() };
        cx.notify();
        let ranges = self.book.selection().ranges.clone();
        let Some(used) = self.lines().used else { return };
        let cells: u64 = ranges.iter().filter_map(|r| r.intersection(&used)).map(|r| u64::from(r.height()) * u64::from(r.width())).sum();
        if cells <= COUNT_NOW {
            self.counting.result = stats::compute(self.book.sheet(), &ranges, &self.counting.cancel);
            return;
        }
        self.counting.pending = true;
        let (wb, index) = (self.book.workbook().clone(), self.book.sheet_index());
        let (cancel, seq) = (self.counting.cancel.clone(), self.counting.seq);
        let job = cx.background_spawn(async move { wb.sheet(index).and_then(|sheet| stats::compute(sheet, &ranges, &cancel)) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |this, cx| {
                if this.counting.seq == seq {
                    this.counting.pending = false;
                    this.counting.result = result;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn is_counting(&self) -> bool {
        self.counting.pending
    }

    // ---- sheets ----

    /// The indexes of the sheets that have a tab.
    pub(crate) fn visible_sheets(&self) -> Vec<usize> {
        let sheets = &self.book.workbook().sheets;
        sheets.iter().enumerate().filter(|(_, s)| s.visibility == Visibility::Visible).map(|(i, _)| i).collect()
    }

    /// Scrolls the tabs to the shown sheet's.
    pub(crate) fn show_tab(&mut self) {
        let index = self.book.sheet_index();
        if let Some(at) = self.visible_sheets().iter().position(|&i| i == index) {
            self.tabs.scroll_to_item(at);
        }
    }

    pub fn activate_sheet(&mut self, index: usize, cx: &mut Context<Self>) {
        self.end_drag();
        self.message = None;
        if !self.finish_draft(cx) {
            return;
        }
        if let Err(why) = self.book.activate_sheet(index) {
            self.message = Some(why.into());
        }
        self.written(cx);
        self.show_tab();
    }

    pub(crate) fn step_sheet(&mut self, step: isize, cx: &mut Context<Self>) {
        let sheets = self.visible_sheets();
        let at = sheets.iter().position(|&i| i == self.book.sheet_index()).unwrap_or(0);
        if let Some(&next) = at.checked_add_signed(step).and_then(|i| sheets.get(i)) {
            self.activate_sheet(next, cx);
        }
    }

    /// The "not drawn yet" line, worked out again only for another workbook or sheet.
    pub fn missing_line(&mut self) -> Option<SharedString> {
        let wb = self.book.workbook();
        let index = self.book.sheet_index();
        if let Some((seen, sheet, line)) = &self.missing
            && std::ptr::eq(seen.as_ptr(), Arc::as_ptr(wb))
            && *sheet == index
        {
            return line.clone();
        }
        let found = missing(self.book.sheet(), wb);
        let line: Option<SharedString> = (!found.is_empty()).then(|| strings::missing(&found).into());
        self.missing = Some((Arc::downgrade(wb), index, line.clone()));
        line
    }

    fn sync_title(&mut self, window: &mut Window) {
        let name = self.book.path().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        // A book opened from a recovery copy has no file, but it has a name.
        let name = name.or_else(|| self.book.origin().map(|o| o.name.clone()));
        let title = name.map_or_else(|| APP_NAME.to_string(), |n| format!("{n} - {APP_NAME}"));
        let edited = self.book.dirty();
        let title = if edited { format!("• {title}") } else { title };
        if edited != self.edited {
            window.set_window_edited(edited);
            self.edited = edited;
        }
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }
}

impl Render for NghienWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_title(window);
        let root =
            div().size_full().flex().flex_col().bg(rgb(0xf6f6f7)).text_color(rgb(0x1c1c22)).key_context(keys::CONTEXT).track_focus(&self.focus);
        crate::actions::register(root, cx)
            .child(self.toolbar(cx))
            .children(self.offer_bar(cx))
            .child(self.grid_area(cx))
            .child(self.tab_bar(cx))
            .child(self.status_bar(cx))
    }
}
