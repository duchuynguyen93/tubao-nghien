//! The real window, rendered off screen by GPUI's Metal renderer and driven like a person.
//! Screenshots go to `$TUBAO_NGHIEN_SHOTS_DIR`, by default `tubao-nghien-shots` next to the test
//! binary.
//!
//! `harness = false`: AppKit only works on the main thread.

#[cfg(target_os = "macos")]
#[path = "cases/agent.rs"]
mod agent;
#[cfg(target_os = "macos")]
#[path = "cases/editing.rs"]
mod editing;
#[cfg(target_os = "macos")]
#[path = "cases/files.rs"]
mod files;
#[cfg(target_os = "macos")]
mod fixture;
#[cfg(target_os = "macos")]
#[path = "cases/recovery.rs"]
mod recovery;
#[cfg(target_os = "macos")]
#[path = "cases/region.rs"]
mod region;

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use gpui_kit::{
        AnyWindowHandle, Bounds, Context, Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, VisualTestAppContext, Window,
        point, px, size,
    };
    use gridcraft_core::region::{EN_US, Region};
    use gridcraft_core::{CellRef, RangeRef};
    use tubao_nghien_app::{Config, NghienWindow};

    use super::{editing, files, fixture, recovery, region};

    pub(crate) const WIDTH: f32 = 1100.0;
    pub(crate) const HEIGHT: f32 = 700.0;

    pub(crate) fn shots_dir() -> PathBuf {
        let dir = std::env::var_os("TUBAO_NGHIEN_SHOTS_DIR")
            .map_or_else(|| std::env::current_exe().expect("test binary").parent().expect("folder").join("tubao-nghien-shots"), PathBuf::from);
        std::fs::create_dir_all(&dir).expect("shots dir");
        dir
    }

    pub(crate) fn at(a1: &str) -> CellRef {
        CellRef::parse(a1).expect("a1")
    }

    pub(crate) struct Picture {
        image: Vec<u8>,
        width: u32,
        scale: f32,
    }

    impl Picture {
        /// The colour at a window position.
        pub(crate) fn colour(&self, p: Point<Pixels>) -> [u8; 3] {
            let (x, y) = ((f32::from(p.x) * self.scale) as u32, (f32::from(p.y) * self.scale) as u32);
            let i = ((y * self.width + x) * 4) as usize;
            [self.image[i], self.image[i + 1], self.image[i + 2]]
        }

        #[track_caller]
        pub(crate) fn assert_colour(&self, p: Point<Pixels>, rgb: u32, what: &str) {
            let got = self.colour(p);
            let want = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
            let off = got.iter().zip(want).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
            assert!(off <= 6, "{what}: {got:?} at {p:?}, wanted {want:?}");
        }
    }

    /// An off-screen window on a blank book.
    fn open_window(cx: &mut VisualTestAppContext, data_dir: &Path, region: &'static Region) -> (AnyWindowHandle, Entity<NghienWindow>) {
        let bounds = Bounds { origin: point(px(-10000.), px(-10000.)), size: size(px(WIDTH), px(HEIGHT)) };
        let data_dir = data_dir.to_path_buf();
        let opening = cx.update(|cx| {
            let options = gpui_kit::WindowOptions { focus: false, ..tubao_nghien_app::window_options(Some(bounds), cx) };
            tubao_nghien_app::open_window(options, Config { file: None, data_dir, dialogs: false, region }, cx)
        });
        cx.foreground_executor().block_test(opening).expect("window")
    }

    pub(crate) struct Scene {
        pub(crate) cx: VisualTestAppContext,
        pub(crate) window: AnyWindowHandle,
        pub(crate) app: Entity<NghienWindow>,
    }

    impl Scene {
        pub(crate) fn start(data_dir: &Path) -> Self {
            let mut cx = VisualTestAppContext::with_asset_source(gpui_kit::platform::current_platform(false), Arc::new(gpui_kit::assets::Assets));
            cx.update(tubao_nghien_app::init);
            let (window, app) = open_window(&mut cx, data_dir, &EN_US);
            let mut scene = Self { cx, window, app };
            scene.frame();
            scene
        }

        /// Another window, for after the first has been closed.
        pub(crate) fn reopen(&mut self, data_dir: &Path) {
            self.reopen_in(data_dir, &EN_US);
        }

        pub(crate) fn reopen_in(&mut self, data_dir: &Path, region: &'static Region) {
            (self.window, self.app) = open_window(&mut self.cx, data_dir, region);
            self.frame();
        }

        /// Runs `f` on the window without letting background work finish.
        pub(crate) fn raw<R>(&mut self, f: impl FnOnce(&mut NghienWindow, &mut Window, &mut Context<NghienWindow>) -> R) -> R {
            let app = self.app.clone();
            self.cx.update_window(self.window, |_, window, cx| app.update(cx, |a, cx| f(a, window, cx))).expect("window")
        }

        pub(crate) fn update<R>(&mut self, f: impl FnOnce(&mut NghienWindow, &mut Window, &mut Context<NghienWindow>) -> R) -> R {
            let out = self.raw(f);
            self.cx.run_until_parked();
            out
        }

        pub(crate) fn frame(&mut self) {
            self.cx.run_until_parked();
            self.cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx)).expect("draw");
            self.cx.run_until_parked();
        }

        pub(crate) fn open(&mut self, path: &Path) {
            let path = path.to_path_buf();
            self.update(|a, w, cx| a.open(path, w, cx));
            self.frame();
            assert!(!self.update(|a, _, _| a.is_opening()));
        }

        pub(crate) fn keys(&mut self, keys: &str) {
            self.cx.simulate_keystrokes(self.window, keys);
            self.frame();
        }

        pub(crate) fn address(&mut self) -> String {
            self.update(|a, _, _| a.address())
        }

        pub(crate) fn selected(&mut self) -> String {
            self.update(|a, _, _| a.book().selection().a1())
        }

        pub(crate) fn scroll(&mut self) -> (f64, f64) {
            self.update(|a, _, _| a.scroll())
        }

        pub(crate) fn scroll_to(&mut self, x: f64, y: f64) {
            self.update(|a, _, cx| {
                a.set_scroll((x, y));
                cx.notify();
            });
            self.frame();
        }

        /// The window rectangle of a cell that is in view.
        pub(crate) fn cell(&mut self, a1: &str) -> Bounds<Pixels> {
            let c = at(a1);
            self.update(|a, _, _| {
                let origin = a.grid_bounds().origin;
                let view = a.viewport();
                let pane = view.panes().iter().find(|p| p.rows.iter().any(|l| l.index == c.row) && p.cols.iter().any(|l| l.index == c.col));
                let r = view.rect_of(RangeRef::cell(c), pane.unwrap_or_else(|| panic!("{} is not in view", c.a1())));
                Bounds::new(origin + point(px(r.left), px(r.top)), size(px(r.width()), px(r.height())))
            })
        }

        pub(crate) fn centre(&mut self, a1: &str) -> Point<Pixels> {
            self.cell(a1).center()
        }

        /// A position given from the grid's top left corner.
        pub(crate) fn grid(&mut self, x: f32, y: f32) -> Point<Pixels> {
            self.update(|a, _, _| a.grid_bounds().origin) + point(px(x), px(y))
        }

        pub(crate) fn click(&mut self, p: Point<Pixels>, modifiers: Modifiers) {
            self.cx.simulate_click(self.window, p, modifiers);
            self.frame();
        }

        pub(crate) fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
            self.cx.simulate_mouse_down(self.window, from, MouseButton::Left, Modifiers::default());
            self.frame();
            self.cx.simulate_mouse_move(self.window, to, Some(MouseButton::Left), Modifiers::default());
            self.cx.simulate_mouse_up(self.window, to, MouseButton::Left, Modifiers::default());
            self.frame();
        }

        pub(crate) fn wheel(&mut self, dx: f32, dy: f32, modifiers: Modifiers) {
            let position = self.grid(300.0, 300.0);
            let delta = ScrollDelta::Pixels(point(px(dx), px(dy)));
            self.cx.simulate_event(self.window, ScrollEvent { position, delta, modifiers, ..Default::default() });
            self.frame();
        }

        pub(crate) fn shot(&mut self, name: &str) -> Picture {
            self.frame();
            let image = self.cx.capture_screenshot(self.window).expect("capture");
            let path = shots_dir().join(format!("{name}.png"));
            image.save(&path).expect("png");
            eprintln!("shot {} ({}x{})", path.display(), image.width(), image.height());
            let width = image.width();
            let picture = Picture { scale: width as f32 / WIDTH, width, image: image.into_raw() };
            // The grid may not paint over what is around it, wherever it is scrolled. These spots
            // have no text or button in them.
            let grid = self.update(|a, _, _| a.grid_bounds());
            picture.assert_colour(point(px(WIDTH - 4.0), grid.top() - px(4.0)), 0xf6f6f7, "the toolbar was painted over");
            picture.assert_colour(point(px(WIDTH - 4.0), grid.bottom() + px(14.0)), 0xf6f6f7, "the tabs were painted over");
            picture
        }
    }

    pub fn run() {
        let dir = tempfile::tempdir().expect("temp");
        let data = dir.path().join("data");
        let ledger = fixture::ledger(dir.path());
        let other = fixture::small(dir.path());
        let mut scene = Scene::start(&data);

        files::new_book(&mut scene, dir.path());
        opening(&mut scene, &ledger, &other, dir.path());
        first_look(&mut scene);
        far_and_frozen(&mut scene);
        mouse(&mut scene);
        autoscroll(&mut scene);
        keys(&mut scene);
        wheel_and_bars(&mut scene);
        sheets(&mut scene);
        editing::run(&mut scene);
        files::run(&mut scene, dir.path(), &ledger, &other);
        // No window is left.
        region::run(&mut scene, dir.path());
        // It ends by quitting the app.
        recovery::run(&mut scene, dir.path());
    }

    /// The later of two files wins, a file that can't be read leaves the book alone.
    fn opening(scene: &mut Scene, ledger: &Path, other: &Path, dir: &Path) {
        assert_eq!(scene.address(), "A1", "a blank book before any file");
        let (first, second) = (other.to_path_buf(), ledger.to_path_buf());
        scene.raw(|a, w, cx| {
            a.open(first, w, cx);
            assert!(a.is_opening());
            assert!(a.message().is_some_and(|m| m.starts_with("Đang mở nhỏ.xlsx")), "{:?}", a.message());
            a.open(second, w, cx);
        });
        scene.frame();
        let name = |a: &NghienWindow| a.book().path().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        assert_eq!(scene.update(|a, _, _| name(a)).as_deref(), Some("sổ quỹ.xlsx"), "the later open wins");
        assert!(!scene.update(|a, _, _| a.is_opening()));
        assert_eq!(scene.update(|a, _, _| a.message().map(str::to_string)), None);

        let gone = dir.join("không có.xlsx");
        scene.open(&gone);
        assert!(scene.update(|a, _, _| a.message().is_some_and(|m| m.starts_with("Không đọc được file"))));
        assert_eq!(scene.update(|a, _, _| name(a)).as_deref(), Some("sổ quỹ.xlsx"), "the old book stays");
        scene.open(other);
        assert!(scene.scroll().0 > 0.0 && scene.scroll().1 > 0.0, "opens where the file was left: {:?}", scene.scroll());
        let top = scene.grid(0.0, 21.0).y;
        assert_eq!(scene.cell("C40").origin.y, top, "C40 is first under the headers");
        scene.open(ledger);
    }

    fn first_look(scene: &mut Scene) {
        assert_eq!((scene.scroll(), scene.selected()), ((0.0, 0.0), "A1:F1".to_string()));
        assert_eq!(scene.address(), "A1", "a merged area is one cell");
        let picture = scene.shot("01-mo-dau");
        let header = scene.cell("A2");
        picture.assert_colour(header.origin + point(px(3.), px(3.)), 0x1f4e79, "the header row's fill");
        // Gridlines do not show through a fill: its right edge is the fill too.
        let title = scene.cell("A1");
        picture.assert_colour(title.origin + point(px(3.), px(3.)), 0xddebf7, "the merged title's fill");
        // The line under the frozen rows runs across the whole grid.
        let frozen = scene.cell("B2");
        let line = point(frozen.right() - px(20.), frozen.bottom() - px(0.5));
        picture.assert_colour(line, 0x8a8a92, "the freeze line");
        assert_eq!(scene.update(|a, _, _| a.content()), "BÁO CÁO THU CHI QUÝ IV — Công ty TNHH Nghiên Bút");
        assert!(scene.update(|a, _, _| a.cells_drawn()) > 100);
        assert_eq!(scene.update(|a, _, _| a.missing_line()).as_deref(), Some("Chưa vẽ: chữ xoay"));
        // The merged title runs across the frozen column: its start is painted there.
        let a1 = scene.cell("A1");
        let inked = (0..12).any(|dx| {
            (8..26).any(|dy| {
                let [r, g, b] = picture.colour(point(a1.right() - px(2.0 + dx as f32), a1.top() + px(dy as f32)));
                r < 100 && g < 140 && b > 90
            })
        });
        assert!(inked, "the title is missing from the frozen column");
        // Text runs over an empty filled cell, which keeps its fill.
        let filled = scene.cell("J6");
        picture.assert_colour(filled.origin + point(px(60.), px(3.)), 0xfff2cc, "the fill under spilling text");
    }

    fn far_and_frozen(scene: &mut Scene) {
        scene.scroll_to(260.0, 1200.0);
        assert_eq!(scene.scroll(), (260.0, 1200.0));
        let picture = scene.shot("02-cuon-xa-co-freeze");
        // The frozen header row is still there.
        let header = scene.cell("A2");
        picture.assert_colour(header.origin + point(px(3.), px(3.)), 0x1f4e79, "the frozen header after scrolling");
        scene.scroll_to(0.0, 330.0);
        scene.shot("09-bang-va-chu-rat-dai");
        scene.scroll_to(0.0, 0.0);
    }

    fn mouse(scene: &mut Scene) {
        let (none, shift, command) = (Modifiers::default(), Modifiers::shift(), Modifiers::command());
        let p = scene.centre("D3");
        scene.click(p, none);
        assert_eq!((scene.selected(), scene.address()), ("D3".into(), "D3".into()));
        let p = scene.centre("E8");
        scene.click(p, shift);
        assert_eq!((scene.selected(), scene.address()), ("D3:E8".into(), "6R x 2C".into()));
        assert!(scene.update(|a, _, _| a.stats_line()).is_some_and(|s| s.contains("Tổng") && s.contains("Trung bình")));
        let picture = scene.shot("04-chon-vung-va-thong-ke");
        let inside = scene.cell("D5");
        let tinted = picture.colour(inside.origin + point(px(3.), px(3.)));
        assert!(tinted[2] > tinted[0], "the selection is tinted blue: {tinted:?}");

        let p = scene.centre("B4");
        scene.click(p, command);
        assert_eq!(scene.selected(), "D3:E8,B4");
        scene.shot("07-chon-nhieu-phan");
        let (from, to) = (scene.centre("B3"), scene.centre("C6"));
        scene.drag(from, to);
        assert_eq!(scene.selected(), "B3:C6");

        // Row and column headers, then the corner.
        let c = scene.cell("C3");
        let header_c = point(c.center().x, scene.grid(0.0, 6.0).y);
        scene.click(header_c, none);
        assert_eq!(scene.selected(), "C:C");
        let d = scene.cell("D3");
        let header_d = point(d.center().x, header_c.y);
        scene.drag(header_c, header_d);
        assert_eq!(scene.selected(), "C:D");
        let row5 = point(scene.grid(8.0, 0.0).x, scene.centre("A5").y);
        scene.click(row5, none);
        assert_eq!(scene.selected(), "5:5");
        scene.shot("08-chon-ca-dong");
        let scroll = scene.scroll();
        let corner = scene.grid(8.0, 8.0);
        scene.click(corner, none);
        assert_eq!((scene.selected(), scene.scroll()), ("A1:XFD1048576".into(), scroll), "selecting all does not scroll");
    }

    /// Held below the window, a drag goes on scrolling while the mouse rests.
    fn autoscroll(scene: &mut Scene) {
        scene.scroll_to(0.0, 0.0);
        let from = scene.centre("B3");
        let below = point(from.x, px(HEIGHT + 60.0));
        scene.cx.simulate_mouse_down(scene.window, from, MouseButton::Left, Modifiers::default());
        scene.frame();
        scene.cx.simulate_mouse_move(scene.window, below, Some(MouseButton::Left), Modifiers::default());
        scene.frame();
        assert!(scene.update(|a, _, _| a.is_autoscrolling()));
        let start = scene.scroll().1;
        for _ in 0..10 {
            scene.cx.advance_clock(Duration::from_millis(30));
            scene.frame();
        }
        let after = scene.scroll().1;
        assert!(after > start + 200.0, "kept scrolling: {start} then {after}");
        let end = scene.update(|a, _, _| a.book().selection().moving_end());
        assert!(end.row > 30, "the selection followed: {}", end.a1());
        scene.cx.simulate_mouse_up(scene.window, below, MouseButton::Left, Modifiers::default());
        scene.frame();
        assert!(!scene.update(|a, _, _| a.is_dragging() || a.is_autoscrolling()));
        let rest = scene.scroll().1;
        scene.cx.advance_clock(Duration::from_millis(300));
        scene.frame();
        assert_eq!(scene.scroll().1, rest, "nothing scrolls after the button is up");
    }

    fn keys(scene: &mut Scene) {
        scene.scroll_to(0.0, 0.0);
        let p = scene.centre("B3");
        scene.click(p, Modifiers::default());
        let steps = [
            ("down", "B4"),
            ("right", "C4"),
            ("up", "C3"),
            ("left", "B3"),
            ("shift-down shift-right", "B3:C4"),
            ("cmd-down", "B80"),
            ("home", "A80"),
            ("cmd-home", "B3"),
            ("cmd-end", "K81"),
            ("cmd-home tab", "C3"),
            ("shift-tab enter", "B4"),
            ("shift-enter", "B3"),
            ("cmd-shift-down", "B3:B80"),
        ];
        for (press, want) in steps {
            scene.keys(press);
            assert_eq!(scene.selected(), want, "after {press}");
        }
        // Enter goes round a selection of several cells.
        scene.keys("cmd-home shift-down shift-right enter enter");
        assert_eq!((scene.selected(), scene.update(|a, _, _| a.book().selection().active)), ("B3:C4".into(), at("C3")));
        scene.keys("cmd-home pagedown");
        let paged = scene.update(|a, _, _| a.book().selection().active.row);
        assert!(paged > 15 && scene.scroll().1 > 0.0, "a page down: row {paged}");
        scene.keys("pageup");
        assert_eq!(scene.selected(), "B3");
        scene.keys("cmd-a");
        assert_eq!(scene.selected(), "A1:XFD1048576");
        assert!(scene.update(|a, _, _| a.stats_line()).is_some_and(|s| s.contains("Tổng")), "counted in the background");
        // The view follows the active cell.
        scene.keys("cmd-home cmd-down");
        assert!(scene.scroll().1 > 0.0, "B80 was brought into view");
        scene.keys("cmd-home");
    }

    fn wheel_and_bars(scene: &mut Scene) {
        scene.scroll_to(0.0, 0.0);
        scene.wheel(0.0, -240.0, Modifiers::default());
        assert_eq!(scene.scroll(), (0.0, 240.0));
        scene.wheel(0.0, -100.0, Modifiers::shift());
        assert_eq!(scene.scroll(), (100.0, 240.0), "shift turns the wheel sideways");
        scene.wheel(5000.0, 5000.0, Modifiers::default());
        assert_eq!(scene.scroll(), (0.0, 0.0), "no further than the start");

        let (vertical, horizontal) = scene.update(|a, _, _| a.scrollbars());
        let thumb = scene.grid((vertical.thumb.left + vertical.thumb.right) / 2.0, vertical.thumb.top + 4.0);
        let lower = point(thumb.x, thumb.y + px(100.0));
        scene.drag(thumb, lower);
        assert!(scene.scroll().1 > 100.0, "{:?}", scene.scroll());
        scene.scroll_to(0.0, 0.0);
        let track = scene.grid(horizontal.thumb.right + 20.0, (horizontal.track.top + horizontal.track.bottom) / 2.0);
        scene.click(track, Modifiers::default());
        assert!(scene.scroll().0 > 300.0, "a click on the track goes a screen: {:?}", scene.scroll());
        scene.scroll_to(0.0, 0.0);
    }

    fn sheets(scene: &mut Scene) {
        let sheet = |scene: &mut Scene| scene.update(|a, _, _| a.book().sheet().name.clone());
        scene.scroll_to(0.0, 120.0);
        scene.keys("cmd-pagedown");
        assert_eq!((sheet(scene), scene.scroll()), ("Thuế".into(), (0.0, 0.0)));
        scene.shot("05-sheet-2");
        assert_eq!(scene.update(|a, _, _| a.missing_line()), None, "the rotated text is on another sheet");
        scene.keys("cmd-end");
        assert_eq!(scene.address(), "B1048576");
        scene.shot("03-dong-1048576");
        scene.keys("cmd-pagedown");
        assert_eq!(sheet(scene), "Phóng to", "the hidden sheet in between has no tab");
        scene.shot("06-zoom-150");
        scene.keys("cmd-pagedown");
        assert_eq!(sheet(scene), "Phóng to", "there is no sheet after the last");
        scene.keys("cmd-pageup cmd-pageup");
        assert_eq!((sheet(scene), scene.scroll()), ("Sổ quỹ".into(), (0.0, 120.0)), "each sheet keeps its scroll");
        scene.scroll_to(0.0, 0.0);
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    {
        // This binary run again, as the process that gets killed.
        if recovery::victim() {
            return;
        }
        mac::run();
        println!("visual: ok");
    }
    #[cfg(not(target_os = "macos"))]
    println!("visual: BỎ QUA (chỉ chạy trên macOS)");
}
