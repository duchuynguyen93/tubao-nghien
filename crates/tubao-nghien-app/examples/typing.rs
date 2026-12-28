//! How long from a key arriving to the frame being drawn.
//!
//! `cargo run --release -p tubao-nghien-app --example typing -- FILE`

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use gpui_kit::{AnyWindowHandle, Bounds, Entity, Keystroke, Modifiers, VisualTestAppContext, point, px, size};
    use gridcraft_model::Sheet;
    use gridcraft_model::features::LineInfo;
    use tubao_nghien_app::{Config, NghienWindow};
    use tubao_nghien_core::cells::{Looks, PaneCells};
    use tubao_nghien_core::geometry::SheetLines;
    use tubao_nghien_core::stats;

    struct Run {
        cx: VisualTestAppContext,
        window: AnyWindowHandle,
        app: Entity<NghienWindow>,
    }

    fn stroke(key: &'static str) -> Keystroke {
        let mut out = Keystroke::parse(key).expect("keystroke");
        if out.modifiers == Modifiers::default() && key.chars().count() == 1 {
            out.key_char = Some(key.to_string());
        }
        out
    }

    impl Run {
        /// One key, from the moment it arrives until the frame showing it is drawn. Background
        /// work is not let run.
        fn timed(&mut self, key: &'static str) -> f64 {
            let stroke = stroke(key);
            let taken = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    let start = Instant::now();
                    window.dispatch_keystroke(stroke, cx);
                    window.draw(cx).clear(cx);
                    start.elapsed()
                })
                .expect("window");
            taken.as_secs_f64() * 1000.0
        }

        /// Keys that only set a measurement up.
        fn press(&mut self, keys: &'static str) {
            for key in keys.split_whitespace() {
                self.timed(key);
                self.cx.run_until_parked();
            }
        }

        fn read<R>(&mut self, f: impl FnOnce(&NghienWindow) -> R) -> R {
            self.app.read_with(&self.cx, |a, _| f(a))
        }

        fn command(&mut self, id: &str, params: serde_json::Value) {
            let app = self.app.clone();
            self.cx.update_window(self.window, |_, _, cx| app.update(cx, |a, cx| a.command(id, params, cx))).expect("window");
            self.cx.run_until_parked();
        }
    }

    fn digit(i: usize) -> &'static str {
        ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][i % 10]
    }

    fn report(name: &str, mut times: Vec<f64>) {
        times.sort_by(f64::total_cmp);
        let at = |p: usize| times.get((times.len() * p / 100).min(times.len().saturating_sub(1))).copied().unwrap_or_default();
        let max = times.last().copied().unwrap_or_default();
        println!("{name}: {} lần, p50 {:.2} ms, p95 {:.2} ms, max {max:.2} ms", times.len(), at(50), at(95));
    }

    fn load() -> String {
        Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    }

    fn typing(run: &mut Run) {
        // Past the data, on a blank cell; the first key opens the draft.
        run.press("cmd-home cmd-right right a");
        let times = (0..200).map(|_| run.timed("a")).collect();
        report("gõ một chữ trong ô đang soạn", times);
        run.press("escape cmd-home");
    }

    fn entering(run: &mut Run) {
        run.press("cmd-home down down down down right");
        let times = (0..100)
            .map(|i| {
                run.press(digit(i));
                let taken = run.timed("enter");
                run.cx.run_until_parked();
                taken
            })
            .collect();
        report("Enter ở ô thường", times);

        let times = (0..20)
            .map(|i| {
                run.command("selection.set", serde_json::json!({"range": "A1"}));
                assert_eq!(run.read(|a| a.address()), "A1");
                run.press(digit(i));
                let taken = run.timed("enter");
                run.cx.run_until_parked();
                taken
            })
            .collect();
        report("Enter ở A1", times);
    }

    /// Type and Enter with the whole sheet selected, its sum still being counted. The active cell
    /// is where `to` left it.
    fn counting_from(run: &mut Run, name: &str, to: &'static str) {
        let mut pending = 0;
        let times = (0..20)
            .map(|i| {
                run.press(to);
                run.timed("cmd-a");
                let typed = run.timed(digit(i));
                let entered = run.timed("enter");
                pending += usize::from(run.read(|a| a.stats_line()).is_some_and(|s| s.starts_with("Đang tính")));
                run.cx.run_until_parked();
                typed + entered
            })
            .collect();
        report(name, times);
        run.press("cmd-a");
        let shown = run.read(|a| a.stats());
        let true_sum = run.read(|a| stats::compute(a.book().sheet(), &a.book().selection().ranges, &AtomicBool::new(false)));
        println!("  còn đang đếm ở {pending}/20 lần; tổng cuối {:?}, tính lại {:?}", shown.map(|s| s.sum), true_sum.map(|s| s.sum));
        assert_eq!(shown, true_sum, "the sum on show is stale");
    }

    fn while_counting(run: &mut Run) {
        counting_from(run, "đang đếm cả bảng, gõ + Enter ở ô thường (cộng hai khung)", "cmd-home down down down down right");
        counting_from(run, "đang đếm cả bảng, gõ + Enter ở A1 (cộng hai khung)", "cmd-home");
        let copy = run.timed("cmd-c");
        println!("chép cả bảng: 1 lần, {copy:.0} ms");
        let held = run.cx.read_from_clipboard().and_then(|i| i.text()).map_or(0, |t| t.len());
        println!("(clipboard giả của bộ test: {} KB; thông báo: {:?})", held / 1024, run.read(|a| a.message().map(str::to_string)));
    }

    fn once(f: impl FnOnce()) -> f64 {
        let start = Instant::now();
        f();
        start.elapsed().as_secs_f64() * 1000.0
    }

    /// What a new version of a sheet costs before anything is drawn.
    fn rebuilt(run: &mut Run) {
        let app = run.app.clone();
        let (lines_ms, looks_ms) = app.update(&mut run.cx, |a, _| {
            let view = a.viewport();
            let (wb, sheet, index) = (a.book().workbook().clone(), a.book().sheet().clone(), a.book().sheet_index());
            let lines = once(|| drop(std::hint::black_box(SheetLines::of(&sheet))));
            let looks = once(|| {
                let mut looks = Looks::default();
                for pane in view.panes() {
                    std::hint::black_box(PaneCells::read(&wb, index, pane, view.lines(), &mut looks));
                }
            });
            (lines, looks)
        });
        println!("ca C: SheetLines::of {lines_ms:.2} ms, Looks từ đầu cho phần đang thấy {looks_ms:.2} ms");
        let mut tall = Sheet::new("cao");
        for row in 0..200_000 {
            tall.rows.insert(row, LineInfo { size: Some(24.0), custom: true, ..Default::default() });
        }
        let tall = Arc::new(tall);
        let ms = once(|| drop(std::hint::black_box(SheetLines::of(&tall))));
        println!("200.000 dòng đều có chiều cao riêng: SheetLines::of {ms:.2} ms");
    }

    pub fn run() {
        let file = PathBuf::from(std::env::args_os().nth(1).expect("usage: typing FILE"));
        let data = tempfile::tempdir().expect("temp");
        println!("file: {}", file.display());
        println!("trước khi đo: {}", load());
        let mut cx = VisualTestAppContext::with_asset_source(gpui_kit::platform::current_platform(false), Arc::new(gpui_kit::assets::Assets));
        cx.update(tubao_nghien_app::init);
        let bounds = Bounds { origin: point(px(-10000.), px(-10000.)), size: size(px(1400.), px(900.)) };
        let opening = cx.update(|cx| {
            let options = gpui_kit::WindowOptions { focus: false, ..tubao_nghien_app::window_options(Some(bounds), cx) };
            tubao_nghien_app::open_window(
                options,
                Config { file: None, data_dir: data.path().to_path_buf(), dialogs: false, region: tubao_nghien_core::settings::vietnamese() },
                cx,
            )
        });
        let (window, app) = cx.foreground_executor().block_test(opening).expect("window");
        let mut run = Run { cx, window, app };
        let app = run.app.clone();
        run.cx.update_window(run.window, |_, window, cx| app.update(cx, |a, cx| a.open(file, window, cx))).expect("window");
        while run.read(NghienWindow::is_opening) {
            run.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(1));
        }
        run.press("cmd-home");
        assert!(run.read(NghienWindow::has_loaded_file), "file did not open");

        rebuilt(&mut run);
        typing(&mut run);
        entering(&mut run);
        while_counting(&mut run);
        // Nothing is saved: the file on disk is as it was.
        println!("sau khi đo: {}", load());
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("typing: BỎ QUA (chỉ chạy trên macOS)");
}
