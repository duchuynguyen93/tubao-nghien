//! How long the UI thread takes to draw a frame while scrolling.
//!
//! `cargo run --release -p tubao-nghien-app --example scroll -- FILE [FRAMES] [vi-VN|en-US]`

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use gpui_kit::{AnyWindowHandle, Bounds, Entity, VisualTestAppContext, point, px, size};
    use tubao_nghien_app::{Config, NghienWindow};

    struct Run {
        cx: VisualTestAppContext,
        window: AnyWindowHandle,
        app: Entity<NghienWindow>,
    }

    impl Run {
        /// Moves the view with `scroll`, then times one whole frame.
        fn frame(&mut self, scroll: impl FnOnce(&mut NghienWindow)) -> f64 {
            let app = self.app.clone();
            let taken = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    app.update(cx, |a, _| scroll(a));
                    window.refresh();
                    let start = Instant::now();
                    window.draw(cx).clear(cx);
                    start.elapsed()
                })
                .expect("window");
            self.cx.run_until_parked();
            taken.as_secs_f64() * 1000.0
        }

        fn measure(&mut self, name: &str, frames: usize, step: impl Fn(&mut NghienWindow) -> (f64, f64)) {
            self.frame(|a| a.set_scroll((0.0, 0.0)));
            let mut cells = 0;
            let mut times: Vec<f64> = (0..=frames)
                .map(|_| {
                    let t = self.frame(|a| {
                        let to = step(a);
                        a.set_scroll(to);
                    });
                    cells += self.app.clone().read_with(&self.cx, |a, _| a.cells_drawn());
                    t
                })
                .collect();
            let first = times.remove(0);
            times.sort_by(f64::total_cmp);
            let at = |p: usize| times.get((times.len() * p / 100).min(times.len() - 1)).copied().unwrap_or_default();
            println!(
                "{name}: {frames} khung, p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms (khung đầu {first:.2} ms), {} ô mỗi khung",
                at(50),
                at(95),
                times.last().copied().unwrap_or_default(),
                cells / (frames + 1),
            );
        }
    }

    fn load() -> String {
        Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    }

    pub fn run() {
        let mut args = std::env::args_os().skip(1);
        let file = PathBuf::from(args.next().expect("usage: scroll FILE [FRAMES] [TAG]"));
        let frames: usize = args.next().and_then(|a| a.to_str()?.parse().ok()).unwrap_or(600);
        let tag = args.next().map_or_else(|| "vi-VN".to_string(), |a| a.to_string_lossy().into_owned());
        let region = gridcraft_core::region::find(&tag).expect("a region tag such as vi-VN");
        let data = tempfile::tempdir().expect("temp");

        println!("file: {}", file.display());
        println!("vùng: {}", region.tag);
        println!("trước khi đo: {}", load());
        let mut cx = VisualTestAppContext::with_asset_source(gpui_kit::platform::current_platform(false), Arc::new(gpui_kit::assets::Assets));
        cx.update(tubao_nghien_app::init);
        let bounds = Bounds { origin: point(px(-10000.), px(-10000.)), size: size(px(1400.), px(900.)) };
        let opening = cx.update(|cx| {
            let options = gpui_kit::WindowOptions { focus: false, ..tubao_nghien_app::window_options(Some(bounds), cx) };
            tubao_nghien_app::open_window(options, Config { file: None, data_dir: data.path().to_path_buf(), dialogs: false, region }, cx)
        });
        let (window, app) = cx.foreground_executor().block_test(opening).expect("window");
        let mut run = Run { cx, window, app };
        run.frame(|_| {});

        let start = Instant::now();
        let app = run.app.clone();
        run.cx.update_window(run.window, |_, window, cx| app.update(cx, |a, cx| a.open(file, window, cx))).expect("window");
        while run.app.read_with(&run.cx, |a, _| a.is_opening()) {
            run.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(1));
        }
        let read = start.elapsed();
        run.frame(|_| {});
        let shown = start.elapsed();
        assert!(run.app.read_with(&run.cx, |a, _| a.has_loaded_file()), "file did not open");
        let scale = run.cx.update_window(run.window, |_, window, _| window.scale_factor()).expect("window");
        println!(
            "mở: {:.0} ms đọc file, {:.0} ms tới khi vẽ xong lưới; cửa sổ 1400x900, scale {scale}",
            read.as_secs_f64() * 1000.0,
            shown.as_secs_f64() * 1000.0
        );

        run.measure("cuộn 60 px/khung", frames, |a| {
            let (x, y) = a.scroll();
            (x, y + 60.0)
        });
        run.measure("nhảy một trang/khung", frames, |a| {
            let height = a.viewport().height;
            let (x, y) = a.scroll();
            (x, y + height)
        });
        println!("sau khi đo: {}", load());
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("scroll: BỎ QUA (chỉ chạy trên macOS)");
}
