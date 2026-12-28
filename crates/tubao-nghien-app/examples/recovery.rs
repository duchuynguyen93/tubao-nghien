//! What recovery copies cost: making one, writing one, the memory, and typing and scrolling while
//! one is being written.
//!
//! `cargo run --release -p tubao-nghien-app --example recovery -- FILE`

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::time::{Duration, Instant};

    use gpui_kit::{AnyWindowHandle, Bounds, Entity, Keystroke, Modifiers, VisualTestAppContext, point, px, size};
    use tubao_nghien_app::{Config, NghienWindow};
    use tubao_nghien_core::recovery::{RecoveryJob, Shelf, Slot};
    use tubao_nghien_mcp::platform::rss_mb;

    const KEYS: usize = 200;
    const ENTERS: usize = 40;
    const FRAMES: usize = 300;

    struct Run {
        cx: VisualTestAppContext,
        window: AnyWindowHandle,
        app: Entity<NghienWindow>,
    }

    /// A thread that writes one copy after another, as fast as it is handed jobs.
    struct Writer {
        jobs: SyncSender<RecoveryJob>,
        busy: Arc<AtomicBool>,
        written: Arc<AtomicUsize>,
    }

    impl Writer {
        fn start(slot: Slot) -> Writer {
            let (jobs, waiting) = sync_channel::<RecoveryJob>(1);
            let (busy, written) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
            let (now_busy, done) = (busy.clone(), written.clone());
            std::thread::spawn(move || {
                for (seq, job) in (1..).zip(waiting) {
                    now_busy.store(true, Ordering::SeqCst);
                    slot.write(job, seq).expect("write");
                    now_busy.store(false, Ordering::SeqCst);
                    done.fetch_add(1, Ordering::SeqCst);
                }
            });
            Writer { jobs, busy, written }
        }

        /// Keeps one job waiting. Not part of what is measured.
        fn feed(&self, run: &mut Run) {
            let job = run.app.read_with(&run.cx, |a, _| a.book().recovery_job());
            // Full while one is waiting already.
            self.jobs.try_send(job).ok();
        }
    }

    /// Each kind of action is spread over this long, more than one write of the large file takes.
    const SPREAD: Duration = Duration::from_secs(4);

    /// The times of one kind of action, and how many ran while a copy was being written.
    #[derive(Default)]
    struct Times {
        all: Vec<f64>,
        during: usize,
    }

    impl Times {
        fn take(&mut self, run: &mut Run, writer: Option<&Writer>, f: impl FnOnce(&mut Run) -> f64) {
            let busy = || writer.is_some_and(|w| w.busy.load(Ordering::SeqCst));
            if let Some(writer) = writer {
                writer.feed(run);
            }
            let before = busy();
            let taken = f(run);
            self.during += usize::from(before || busy());
            self.all.push(taken);
        }

        fn report(mut self, name: &str) {
            self.all.sort_by(f64::total_cmp);
            let at = |p: usize| self.all.get((self.all.len() * p / 100).min(self.all.len().saturating_sub(1))).copied().unwrap_or_default();
            let max = self.all.last().copied().unwrap_or_default();
            let count = self.all.len();
            println!("{name}: {count} lần ({} chồng lên lượt ghi), p50 {:.2} ms, p95 {:.2} ms, max {max:.2} ms", self.during, at(50), at(95));
        }
    }

    fn stroke(key: &'static str) -> Keystroke {
        let mut out = Keystroke::parse(key).expect("keystroke");
        if out.modifiers == Modifiers::default() && key.chars().count() == 1 {
            out.key_char = Some(key.to_string());
        }
        out
    }

    fn ms(taken: Duration) -> f64 {
        taken.as_secs_f64() * 1000.0
    }

    impl Run {
        /// One key, from the moment it arrives until the frame showing it is drawn.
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
            ms(taken)
        }

        /// Keys that only set a measurement up.
        fn press(&mut self, keys: &'static str) {
            for key in keys.split_whitespace() {
                self.timed(key);
                self.cx.run_until_parked();
            }
        }

        /// Moves the view down by `by`, then times one whole frame.
        fn scrolled(&mut self, by: f64) -> f64 {
            let app = self.app.clone();
            let taken = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    app.update(cx, |a, _| {
                        let (x, y) = a.scroll();
                        a.set_scroll((x, y + by));
                    });
                    window.refresh();
                    let start = Instant::now();
                    window.draw(cx).clear(cx);
                    start.elapsed()
                })
                .expect("window");
            self.cx.run_until_parked();
            ms(taken)
        }
    }

    fn measure(run: &mut Run, writer: Option<&Writer>, label: &str) {
        // Past the data, on a blank cell; the first key opens the draft.
        run.press("cmd-home cmd-right right a");
        let mut typing = Times::default();
        for _ in 0..KEYS {
            std::thread::sleep(SPREAD / KEYS as u32);
            typing.take(run, writer, |run| run.timed("a"));
        }
        typing.report(&format!("{label}, gõ một chữ"));
        run.press("escape cmd-home down down down down right");

        let mut entering = Times::default();
        for i in 0..ENTERS {
            run.press(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][i % 10]);
            std::thread::sleep(SPREAD / ENTERS as u32);
            entering.take(run, writer, |run| run.timed("enter"));
            run.cx.run_until_parked();
        }
        entering.report(&format!("{label}, Enter ở ô thường"));

        run.press("cmd-home");
        let mut scrolling = Times::default();
        for _ in 0..FRAMES {
            std::thread::sleep(SPREAD / FRAMES as u32);
            scrolling.take(run, writer, |run| run.scrolled(60.0));
        }
        scrolling.report(&format!("{label}, cuộn 60 px/khung"));
    }

    fn load() -> String {
        Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    }

    fn copy_size(data: &Path) -> u64 {
        let folders = std::fs::read_dir(data.join("recovery")).into_iter().flatten().flatten();
        let files = folders.flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten());
        files.filter(|f| f.file_name().to_string_lossy().starts_with("book-")).filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
    }

    /// The part on the UI thread, then one write with the memory watched.
    fn one_write(run: &mut Run, data: &Path, slot: &Slot) {
        let mut jobs = Times::default();
        for _ in 0..100 {
            jobs.take(run, None, |run| {
                let (taken, job) = run.app.read_with(&run.cx, |a, _| {
                    let start = Instant::now();
                    let job = a.book().recovery_job();
                    (start.elapsed(), job)
                });
                drop(job);
                ms(taken)
            });
        }
        jobs.report("tạo recovery_job (luồng giao diện)");

        let before = rss_mb().unwrap_or_default();
        let job = run.app.read_with(&run.cx, |a, _| a.book().recovery_job());
        let done = Arc::new(AtomicBool::new(false));
        let ended = done.clone();
        let sampler = std::thread::spawn(move || {
            let mut peak: f64 = 0.0;
            while !ended.load(Ordering::SeqCst) {
                peak = peak.max(rss_mb().unwrap_or_default());
                std::thread::sleep(Duration::from_millis(20));
            }
            peak
        });
        let start = Instant::now();
        slot.write(job, 1).expect("write");
        let taken = start.elapsed();
        done.store(true, Ordering::SeqCst);
        let peak = sampler.join().expect("sampler");
        println!("một lượt ghi: {:.0} ms, file {:.1} MB", ms(taken), copy_size(data) as f64 / 1_048_576.0);
        println!("RSS: trước khi ghi {before:.0} MB, đỉnh lúc ghi {peak:.0} MB");
    }

    pub fn run() {
        let file = PathBuf::from(std::env::args_os().nth(1).expect("usage: recovery FILE"));
        let data = tempfile::tempdir().expect("temp");
        // Apart from the window's folder: these copies are the measurement's own.
        let copies = tempfile::tempdir().expect("temp");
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
        while run.app.read_with(&run.cx, |a, _| a.is_opening()) {
            run.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(1));
        }
        run.press("cmd-home");
        assert!(run.app.read_with(&run.cx, |a, _| a.has_loaded_file()), "file did not open");

        let slot = Slot::new(&Shelf::of(copies.path())).expect("slot");
        one_write(&mut run, copies.path(), &slot);
        measure(&mut run, None, "không ghi");

        // A new slot: the first one has counted a write already.
        let writer = Writer::start(Slot::new(&Shelf::of(copies.path())).expect("slot"));
        writer.feed(&mut run);
        while !writer.busy.load(Ordering::SeqCst) && writer.written.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let before = writer.written.load(Ordering::SeqCst);
        measure(&mut run, Some(&writer), "đang ghi");
        println!("số lượt ghi xong trong lúc đo: {}", writer.written.load(Ordering::SeqCst) - before);
        // Nothing is saved: the file on disk is as it was.
        println!("sau khi đo: {}", load());
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("recovery: BỎ QUA (chỉ chạy trên macOS)");
}
