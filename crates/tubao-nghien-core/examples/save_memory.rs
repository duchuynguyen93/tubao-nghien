//! Memory while a workbook is saved, or written aside as a recovery copy, over and over.
//!
//! `cargo run --release -p tubao-nghien-core --example save_memory -- FILE save|recovery [TIMES]`

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tubao_nghien_core::Book;
use tubao_nghien_core::recovery::{Shelf, Slot};
use tubao_nghien_mcp::platform::rss_mb;

fn rss() -> f64 {
    rss_mb().unwrap_or_default()
}

/// Runs `f` and gives the most memory held meanwhile, in MB.
fn peak(f: impl FnOnce()) -> f64 {
    let done = Arc::new(AtomicBool::new(false));
    let ended = done.clone();
    let sampler = std::thread::spawn(move || {
        let mut peak: f64 = 0.0;
        while !ended.load(Ordering::SeqCst) {
            peak = peak.max(rss());
            std::thread::sleep(Duration::from_millis(10));
        }
        peak
    });
    f();
    done.store(true, Ordering::SeqCst);
    sampler.join().expect("sampler")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: save_memory FILE save|recovery [TIMES]";
    let (file, how) = (args.next().expect(usage), args.next().expect(usage));
    let times: u64 = args.next().and_then(|n| n.parse().ok()).unwrap_or(1);
    let dir = tempfile::tempdir().expect("temp");
    let book = Book::open(Path::new(&file)).expect("open");
    println!("{how}: mở xong {:.0} MB", rss());
    let slot = Slot::new(&Shelf::of(dir.path())).expect("slot");
    for i in 1..=times {
        let start = Instant::now();
        let peak = peak(|| match how.as_str() {
            "save" => drop(book.save_job(&dir.path().join("saved.xlsx")).run().expect("save")),
            "recovery" => slot.write(book.recovery_job(), i).expect("write"),
            _ => panic!("{usage}"),
        });
        let taken = start.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        println!("lượt {i}: {:.0} ms, đỉnh {peak:.0} MB, một giây sau {:.0} MB", taken.as_secs_f64() * 1000.0, rss());
    }
}
