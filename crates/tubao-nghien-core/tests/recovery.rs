//! Recovery copies on disk, and the workbooks opened from them.

mod common;

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::at;
use serde_json::{Value as Json, json};
use tubao_nghien_core::recovery::{MAX_COPIES, Offer, Refused, Rhythm, Shelf, Slot, same_file};
use tubao_nghien_core::{AgentReply, Book};

fn exec(book: &mut Book, id: &str, params: Json) {
    book.run(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn set(book: &mut Book, a1: &str, input: &str) {
    exec(book, "cell.set", json!({"cell": a1, "input": input}));
}

fn shown(book: &Book, a1: &str) -> String {
    book.sheet().value(at(a1)).display()
}

fn save(book: &mut Book, path: &Path) {
    let saved = book.save_job(path).run().unwrap();
    book.saved(saved);
}

fn data() -> (tempfile::TempDir, Shelf) {
    let data = tempfile::tempdir().unwrap();
    let shelf = Shelf::of(data.path());
    (data, shelf)
}

fn typed(text: &str) -> Book {
    let mut book = Book::blank();
    set(&mut book, "A1", text);
    book
}

fn write(slot: &Slot, book: &Book, seq: u64) {
    slot.write(book.recovery_job(), seq).unwrap();
}

/// Folders under `recovery/`.
fn folders(data: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(data.join("recovery")) else { return Vec::new() };
    entries.map(|e| e.unwrap().path()).collect()
}

fn folder(data: &Path) -> PathBuf {
    let mut all = folders(data);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    out.sort();
    out
}

fn only(shelf: &Shelf) -> Offer {
    let mut offers = shelf.offers();
    assert_eq!(offers.len(), 1);
    offers.remove(0)
}

/// A copy of `book` left behind by a window that is gone.
fn left(data: &Path, book: &Book) -> PathBuf {
    let slot = Slot::new(&Shelf::of(data)).unwrap();
    write(&slot, book, 1);
    folder(data)
}

fn info(dir: &Path) -> Json {
    serde_json::from_slice(&std::fs::read(dir.join("info.json")).unwrap()).unwrap()
}

#[test]
fn slots_and_jobs_move_between_threads() {
    fn assert_send_sync<T: Send + Sync>() {}
    fn assert_send<T: Send>() {}
    assert_send_sync::<Slot>();
    assert_send::<tubao_nghien_core::recovery::RecoveryJob>();
}

#[test]
fn a_copy_is_offered_once_its_window_is_gone() {
    let (data, shelf) = data();
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
    let slot = Slot::new(&shelf).unwrap();
    assert_eq!(shelf.count(), 0, "nothing written yet");
    assert!(shelf.offers().is_empty());
    let book = typed("một");
    write(&slot, &book, 1);
    let dir = folder(data.path());
    assert_eq!(files(&dir), ["book-1.xlsx", "info.json", "lock"]);
    assert_eq!(info(&dir)["file"], "book-1.xlsx");
    assert_eq!((shelf.count(), shelf.offers().len()), (1, 0), "held by its window");

    drop(slot);
    let offer = only(&shelf);
    assert_eq!(offer.id(), dir.file_name().unwrap().to_str().unwrap());
    assert_eq!((offer.info().name.as_str(), &offer.info().original), (book.title(), &None));
    assert!(offer.info().saved_at > 1_700_000_000);
    assert_eq!((shelf.count(), shelf.offers().len()), (1, 0), "held while offered");

    let again = offer.open().unwrap();
    assert_eq!(shown(&again, "A1"), "một");
    assert_eq!((again.path(), again.dirty(), again.save_target(), again.title()), (None, true, None, book.title()));
    let origin = again.origin().unwrap();
    assert_eq!((origin.id.as_str(), origin.name.as_str(), &origin.original), (offer.id(), book.title(), &None));
    assert_eq!(again.session().active().unwrap().trust, gridcraft_engine::Trust::FromFile);

    // The window takes over the slot: the new version replaces the old one in place.
    let taken = offer.slot();
    drop(offer);
    assert!(shelf.offers().is_empty());
    write(&taken, &typed("hai"), 1);
    assert_eq!(files(&dir), ["book-2.xlsx", "info.json", "lock"]);
    drop(taken);
    assert_eq!(shown(&only(&shelf).open().unwrap(), "A1"), "hai");
}

#[cfg(unix)]
#[test]
fn a_copy_is_the_users_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let (data, _) = data();
    let dir = left(data.path(), &typed("x"));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&data.path().join("recovery")), mode(&dir)), (0o700, 0o700));
    assert_eq!((mode(&dir.join("book-1.xlsx")), mode(&dir.join("info.json"))), (0o600, 0o600));
}

#[test]
fn writing_changes_nothing_in_the_book() {
    let (data, shelf) = data();
    let mut book = typed("x");
    save(&mut book, &data.path().join("a.xlsx"));
    set(&mut book, "A2", "y");
    let agent = data.path().join("agent-files");
    let call = json!({"command": "cell.set", "params": {"cell": "A3", "input": 1}});
    assert!(matches!(book.agent_call("engine.execute", call, None, &agent), AgentReply::Done(Ok(_))));
    let state = |book: &Book| {
        let doc = book.session().active().unwrap();
        (Arc::as_ptr(&doc.wb), doc.undo.len(), book.dirty(), book.path(), book.title().to_string(), book.can_undo_agent_turn())
    };
    let before = state(&book);
    let slot = Slot::new(&shelf).unwrap();
    let job = book.recovery_job();
    std::thread::scope(|s| s.spawn(|| slot.write(job, 1)).join().unwrap()).unwrap();
    assert_eq!(state(&book), before);
    assert!(before.5 && book.origin().is_none() && book.take_ui_requests().is_empty());
}

#[test]
fn an_older_write_is_skipped() {
    let (data, shelf) = data();
    let slot = Slot::new(&shelf).unwrap();
    write(&slot, &typed("mới"), 5);
    for seq in [5, 4] {
        write(&slot, &typed("cũ"), seq);
    }
    assert_eq!(files(&folder(data.path())), ["book-1.xlsx", "info.json", "lock"]);
    drop(slot);
    assert_eq!(shown(&only(&shelf).open().unwrap(), "A1"), "mới");
}

#[test]
fn a_job_holds_the_version_it_was_made_from() {
    let (_data, shelf) = data();
    let mut book = typed("trước");
    let job = book.recovery_job();
    set(&mut book, "A1", "sau");
    let slot = Slot::new(&shelf).unwrap();
    slot.write(job, 1).unwrap();
    drop(slot);
    assert_eq!(shown(&only(&shelf).open().unwrap(), "A1"), "trước");
}

#[test]
fn a_dropped_copy_is_gone_and_stays_gone() {
    let (data, shelf) = data();
    let slot = Slot::new(&shelf).unwrap();
    write(&slot, &typed("x"), 1);
    let clone = slot.clone();
    slot.drop_copy().unwrap();
    assert!(folders(data.path()).is_empty());
    clone.drop_copy().unwrap();
    write(&clone, &typed("y"), 2);
    assert!(folders(data.path()).is_empty());
    Slot::new(&shelf).unwrap().drop_copy().unwrap();
    assert!(folders(data.path()).is_empty());
}

#[test]
fn dropped_then_dead_before_clearing_is_never_offered() {
    let (data, shelf) = data();
    let dir = left(data.path(), &typed("x"));
    std::fs::write(dir.join("dropped"), "").unwrap();
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
    assert!(folders(data.path()).is_empty());
}

/// Each place a write can die, as it leaves the disk.
#[test]
fn a_write_that_died_leaves_one_whole_copy() {
    let (data, shelf) = data();
    let spare = tempfile::tempdir().unwrap();
    let new = std::fs::read(left(spare.path(), &typed("mới")).join("book-1.xlsx")).unwrap();

    // In the first write: only the engine's temporary file.
    let dir = left(data.path(), &typed("cũ"));
    std::fs::rename(dir.join("book-1.xlsx"), dir.join("book-1.xlsx.sctmp")).unwrap();
    std::fs::remove_file(dir.join("info.json")).unwrap();
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
    assert!(folders(data.path()).is_empty());

    let dir = left(data.path(), &typed("cũ"));
    let old_info = std::fs::read(dir.join("info.json")).unwrap();
    let opened = || shown(&only(&shelf).open().unwrap(), "A1");
    // While the engine writes the second.
    std::fs::write(dir.join("book-2.xlsx.sctmp"), &new[..new.len() / 2]).unwrap();
    assert_eq!(opened(), "cũ");
    assert_eq!(files(&dir), ["book-1.xlsx", "info.json", "lock"], "the half file is cleared");
    // Before and while info.json.tmp is written.
    std::fs::write(dir.join("book-2.xlsx"), &new).unwrap();
    assert_eq!(opened(), "cũ");
    std::fs::write(dir.join("info.json.tmp"), "{\"fil").unwrap();
    assert_eq!(opened(), "cũ");
    // After the rename, before the old one is removed.
    std::fs::write(dir.join("info.json"), String::from_utf8(old_info).unwrap().replace("book-1", "book-2")).unwrap();
    assert_eq!(opened(), "mới");
}

#[test]
fn a_folder_with_nothing_to_lose_is_cleared() {
    let (data, shelf) = data();
    drop(Slot::new(&shelf).unwrap());
    assert_eq!(folders(data.path()).len(), 1);
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
    assert!(folders(data.path()).is_empty());
}

#[test]
fn a_bad_info_does_not_lose_the_copy() {
    let (data, shelf) = data();
    let dir = left(data.path(), &typed("x"));
    std::fs::copy(dir.join("book-1.xlsx"), data.path().join("ngoài.xlsx")).unwrap();
    let naming = |file: &str| json!({"file": file, "name": "giả", "original": null, "saved_at": 1}).to_string();
    let outside = data.path().join("ngoài.xlsx").to_string_lossy().into_owned();
    let bad = ["{".to_string(), naming("../../ngoài.xlsx"), naming(&outside), naming("book-9.xlsx"), naming("book-1.xlsx.sctmp")];
    for text in bad.iter().map(Some).chain([None]) {
        match text {
            Some(text) => std::fs::write(dir.join("info.json"), text).unwrap(),
            None => std::fs::remove_file(dir.join("info.json")).unwrap(),
        }
        assert_eq!(shelf.count(), 1, "{text:?}");
        let offer = only(&shelf);
        assert_eq!((offer.info().name.as_str(), &offer.info().original), ("không rõ tên", &None), "{text:?}");
        assert!(offer.info().saved_at > 1_700_000_000);
        assert_eq!(shown(&offer.open().unwrap(), "A1"), "x");
    }
}

#[test]
fn a_damaged_copy_says_so_and_stays() {
    let (data, shelf) = data();
    let dir = left(data.path(), &typed("x"));
    let whole = std::fs::read(dir.join("book-1.xlsx")).unwrap();
    for bytes in [b"a,b\n1,2\n".as_slice(), &whole[..whole.len() / 2], b""] {
        std::fs::write(dir.join("book-1.xlsx"), bytes).unwrap();
        let why = only(&shelf).open().err().unwrap();
        assert!(why.starts_with("Không mở lại được bản khôi phục"), "{why}");
        assert_eq!(files(&dir), ["book-1.xlsx", "info.json", "lock"]);
    }
}

#[cfg(unix)]
#[test]
fn links_in_the_shelf_are_not_followed() {
    use std::os::unix::fs::symlink;
    let (data, shelf) = data();
    let dir = left(data.path(), &typed("x"));
    let outside = data.path().join("ngoài");
    std::fs::rename(&dir, &outside).unwrap();
    symlink(&outside, &dir).unwrap();
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
    assert_eq!(files(&outside), ["book-1.xlsx", "info.json", "lock"]);

    std::fs::remove_file(&dir).unwrap();
    std::fs::create_dir(&dir).unwrap();
    symlink(outside.join("book-1.xlsx"), dir.join("book-1.xlsx")).unwrap();
    std::fs::copy(outside.join("info.json"), dir.join("info.json")).unwrap();
    assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
}

#[test]
fn newest_first_and_sixteen_at_most() {
    let (data, shelf) = data();
    let book = typed("x");
    let mut slots: Vec<Slot> = (0..MAX_COPIES).map(|_| Slot::new(&shelf).unwrap()).collect();
    for slot in &slots {
        write(slot, &book, 1);
    }
    assert_eq!(shelf.count(), MAX_COPIES);
    assert_eq!(Slot::new(&shelf).err(), Some(Refused::Full));
    slots.pop().unwrap().drop_copy().unwrap();
    assert!(Slot::new(&shelf).is_ok());

    drop(slots);
    for (n, dir) in folders(data.path()).iter().filter(|d| d.join("info.json").exists()).enumerate() {
        let mut json = info(dir);
        json["saved_at"] = json!(1000 + (n * 7) % MAX_COPIES);
        std::fs::write(dir.join("info.json"), json.to_string()).unwrap();
    }
    let times: Vec<u64> = shelf.offers().iter().map(|o| o.info().saved_at).collect();
    assert_eq!(times.len(), MAX_COPIES - 1);
    assert!(times.windows(2).all(|w| w[0] >= w[1]), "{times:?}");
}

#[test]
fn a_shelf_that_cannot_be_made_is_an_error() {
    let (data, shelf) = data();
    std::fs::write(data.path().join("recovery"), "a file").unwrap();
    let Err(Refused::Failed(why)) = Slot::new(&shelf) else { panic!("a slot in a file") };
    assert!(why.starts_with("Không tạo được thư mục bản khôi phục"), "{why}");
}

#[test]
fn the_copy_keeps_where_it_came_from_until_it_is_saved() {
    let (data, shelf) = data();
    let home = data.path().join("nhà");
    std::fs::create_dir(&home).unwrap();
    let path = home.join("sổ.xlsx");
    let mut book = typed("x");
    set(&mut book, "B1", "=CELL(\"filename\",A1)");
    save(&mut book, &path);
    set(&mut book, "A1", "chưa lưu");
    let slot = Slot::new(&shelf).unwrap();
    write(&slot, &book, 1);
    drop(slot);

    let offer = only(&shelf);
    assert_eq!((offer.info().name.as_str(), offer.info().original.as_deref()), ("sổ.xlsx", Some(path.as_path())));
    let mut again = offer.open().unwrap();
    assert_eq!((again.title(), again.path(), shown(&again, "A1").as_str()), ("sổ.xlsx", None, "chưa lưu"));
    assert_eq!(shown(&again, "B1"), "[sổ.xlsx]Sheet1");
    assert_eq!(again.workbook().source_dir.as_deref(), Some(home.as_path()));
    assert_eq!(recorded_original(&again), Some(path.clone()));

    // An export leaves the book without a file, so it keeps its origin.
    save(&mut again, &data.path().join("bản.csv"));
    assert!(again.origin().is_some() && again.dirty());
    save(&mut again, &data.path().join("khác.xlsx"));
    assert_eq!((again.origin(), again.dirty()), (None, false));
}

/// What a copy of this book records as its file.
fn recorded_original(book: &Book) -> Option<PathBuf> {
    let data = tempfile::tempdir().unwrap();
    let slot = Slot::new(&Shelf::of(data.path())).unwrap();
    write(&slot, book, 1);
    info(&folder(data.path())).get("original").and_then(Json::as_str).map(PathBuf::from)
}

#[test]
fn a_copy_of_a_macro_book_keeps_its_macros() {
    for (name, expected) in [("a.xlsm", "book-1.xlsm"), ("A.XLTM", "book-1.xlsm"), ("a.xlsx", "book-1.xlsx")] {
        let (data, shelf) = data();
        let path = data.path().join(name);
        let mut book = typed("x");
        let macros = name != "a.xlsx";
        if macros {
            let doc = book.session_mut().active_mut().unwrap();
            Arc::make_mut(&mut doc.wb).vba_project = Some(Arc::new(b"vba".to_vec()));
        }
        save(&mut book, &path);
        set(&mut book, "A2", "y");
        let slot = Slot::new(&shelf).unwrap();
        write(&slot, &book, 1);
        assert!(folder(data.path()).join(expected).is_file(), "{name}");
        drop(slot);
        let again = only(&shelf).open().unwrap();
        assert_eq!(again.workbook().vba_project.is_some(), macros, "{name}");
    }
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A workbook with a link to `nguon.xlsx` beside it.
fn linked(path: &Path) {
    let rels = |id: &str, kind: &str, target: &str, mode: &str| {
        format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="{id}" Type="{R}/{kind}" Target="{target}"{mode}/></Relationships>"#
        )
    };
    let of = |part: &str, kind: &str| {
        format!(r#"<Override PartName="/xl/{part}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.{kind}+xml"/>"#)
    };
    let types = format!(
        r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{}{}{}</Types>"#,
        of("workbook.xml", "sheet.main"),
        of("worksheets/sheet1.xml", "worksheet"),
        of("externalLinks/externalLink1.xml", "externalLink"),
    );
    let workbook = format!(
        r#"<?xml version="1.0"?><workbook xmlns="{MAIN}" xmlns:r="{R}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rId2"/></externalReferences></workbook>"#
    );
    let sheet = format!(
        r#"<?xml version="1.0"?><worksheet xmlns="{MAIN}"><sheetData><row r="1"><c r="A1"><f>[1]Sheet1!$A$1</f><v>7</v></c></row></sheetData></worksheet>"#
    );
    let link = format!(
        r#"<?xml version="1.0"?><externalLink xmlns="{MAIN}" xmlns:r="{R}"><externalBook r:id="rId1"><sheetNames><sheetName val="Sheet1"/></sheetNames></externalBook></externalLink>"#
    );
    let workbook_rels = rels("rId1", "worksheet", "worksheets/sheet1.xml", "").replace(
        "</Relationships>",
        &format!(r#"<Relationship Id="rId2" Type="{R}/externalLink" Target="externalLinks/externalLink1.xml"/></Relationships>"#),
    );
    let parts = [
        ("[Content_Types].xml", types),
        ("_rels/.rels", rels("rId1", "officeDocument", "xl/workbook.xml", "")),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/externalLinks/externalLink1.xml", link),
        ("xl/externalLinks/_rels/externalLink1.xml.rels", rels("rId1", "externalLinkPath", "nguon.xlsx", r#" TargetMode="External""#)),
    ];
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// The relationships of the file's links to other workbooks.
fn link_rels(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        if part.name().unwrap().starts_with("xl/externalLinks/_rels/") {
            part.read_to_string(&mut out).unwrap();
        }
    }
    assert!(out.contains("nguon.xlsx"), "no link left: {out}");
    out
}

#[test]
fn relative_links_keep_naming_the_same_file() {
    let (data, shelf) = data();
    let (from, deeper) = (data.path().join("a"), data.path().join("sâu").join("b"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&deeper).unwrap();
    linked(&from.join("x.xlsx"));
    // Saved where it was read, and saved somewhere else first.
    for home in [&from, &deeper] {
        let mut book = Book::open(&from.join("x.xlsx")).unwrap();
        let own = home.join("y.xlsx");
        save(&mut book, &own);
        set(&mut book, "B1", "sửa");
        let slot = Slot::new(&shelf).unwrap();
        write(&slot, &book, 1);
        drop(slot);
        let offer = only(&shelf);
        let mut again = offer.open().unwrap();
        let back = home.join("lại.xlsx");
        save(&mut again, &back);
        assert_eq!(link_rels(&back), link_rels(&own), "{}", home.display());
        assert_eq!(link_rels(&back).contains(r#"Target="nguon.xlsx""#), home == &from);
        offer.slot().drop_copy().unwrap();
    }
}

/// The engine would rewrite the link from the copy's folder back to the book's.
#[test]
fn an_agents_copy_does_not_say_where_a_link_led_from() {
    let (data, _) = data();
    let secret = data.path().join("thưmụcgốc");
    std::fs::create_dir(&secret).unwrap();
    linked(&secret.join("x.xlsx"));
    let mut book = Book::open(&secret.join("x.xlsx")).unwrap();
    let agent = data.path().join("agent-files");
    let call = json!({"command": "nghien.saveCopy", "params": {"name": "c.xlsx"}});
    let AgentReply::Save(job) = book.agent_call("engine.execute", call, None, &agent) else { panic!("no copy") };
    job.run().unwrap();
    let rels = link_rels(&agent.join("c.xlsx"));
    assert!(rels.contains(r#"Target="nguon.xlsx""#), "{rels}");
}

#[test]
fn an_agent_neither_reaches_the_copies_nor_learns_where_they_are() {
    let (data, shelf) = data();
    let secret = data.path().join("thưmụcgốc");
    std::fs::create_dir(&secret).unwrap();
    let mut book = typed("x");
    save(&mut book, &secret.join("a.xlsx"));
    set(&mut book, "A2", "y");
    let dir = left(data.path(), &book);
    let offer = only(&shelf);
    let mut again = offer.open().unwrap();
    let agent = data.path().join("agent-files");
    let copy = dir.join("book-1.xlsx").to_string_lossy().into_owned();
    let mut ask = |method: &str, params: Json| match again.agent_call(method, params, None, &agent) {
        AgentReply::Done(out) => out,
        AgentReply::Save(job) => job.run(),
    };
    for (method, params) in [
        ("engine.execute", json!({"command": "file.open", "params": {"path": copy}})),
        ("engine.execute", json!({"command": "file.save", "params": {"path": copy}})),
        ("engine.execute", json!({"command": "nghien.saveCopy", "params": {"name": copy}})),
    ] {
        let why = ask(method, params).unwrap_err();
        assert!(!why.contains("recovery"), "{why}");
    }
    let recovery = data.path().join("recovery").to_string_lossy().into_owned();
    for (n, text) in [copy.clone(), recovery, secret.to_string_lossy().into_owned()].iter().enumerate() {
        let cell = format!("C{}", n + 1);
        ask("engine.execute", json!({"command": "cell.set", "params": {"cell": cell, "input": text}})).unwrap();
        let out = ask("engine.execute", json!({"command": "cell.get", "params": {"cell": cell}})).unwrap();
        assert_eq!(out["value"], json!(text), "what was typed comes back as typed: {out}");
        ask("engine.execute", json!({"command": "cell.set", "params": {"cell": cell, "input": format!("=\"{text}\"&\"\"")}})).unwrap();
        let out = ask("engine.execute", json!({"command": "cell.get", "params": {"cell": cell}})).unwrap();
        let shown = format!("{}{}", out["value"], out["text"]);
        assert!(!shown.contains("recovery") && !shown.contains("thưmụcgốc"), "{shown}");
    }
}

#[test]
fn the_shelf_holds_what_is_inside_it() {
    let (data, shelf) = data();
    let inside = |p: &str| shelf.holds(&data.path().join(p));
    // Before the folder exists, and after.
    for _ in 0..2 {
        assert!(inside("recovery") && inside("recovery/a/b.xlsx") && inside("khác/../recovery/b.xlsx"));
        assert!(!inside("recovery.xlsx") && !inside("recovery/../b.xlsx") && !inside("a.xlsx"));
        std::fs::create_dir_all(data.path().join("recovery")).unwrap();
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(data.path().join("recovery"), data.path().join("lối")).unwrap();
        assert!(inside("lối/mới.xlsx") && inside("lối"));
    }
    if data.path().join("RECOVERY").exists() {
        assert!(inside("Recovery/mới.xlsx"));
    }
}

#[test]
fn one_file_however_it_is_spelled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("S\u{1ed5}.xlsx");
    assert!(same_file(&path, &path) && same_file(&path, &dir.path().join(".").join("S\u{1ed5}.xlsx")));
    assert!(!same_file(&path, &dir.path().join("khác.xlsx")));
    std::fs::write(&path, "x").unwrap();
    std::fs::write(dir.path().join("khác.xlsx"), "x").unwrap();
    assert!(!same_file(&path, &dir.path().join("khác.xlsx")));
    // Only where the file system itself takes the two for one: case, then NFD.
    for spelled in ["s\u{1ed5}.xlsx", "So\u{302}\u{309}.xlsx"] {
        let other = dir.path().join(spelled);
        assert_eq!(same_file(&path, &other), other.exists(), "{spelled}");
    }
    #[cfg(unix)]
    {
        let link = dir.path().join("lối.xlsx");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(same_file(&path, &link));
    }
}

#[test]
fn a_change_waits_and_a_slow_write_spaces_the_next() {
    let start = Instant::now();
    let at = |s: u64| start + Duration::from_secs(s);
    let mut rhythm = Rhythm::default();
    assert_eq!((rhythm.due(), rhythm.took()), (None, None));
    rhythm.changed(at(0));
    rhythm.changed(at(20));
    assert_eq!(rhythm.due(), Some(at(30)), "from the first change");
    rhythm.wrote(at(31), Duration::from_secs(1));
    assert_eq!((rhythm.due(), rhythm.took()), (None, Some(Duration::from_secs(1))));
    rhythm.changed(at(32));
    assert_eq!(rhythm.due(), Some(at(62)), "the wait is longer than the spacing");
    rhythm.wrote(at(70), Duration::from_secs(10));
    rhythm.changed(at(71));
    assert_eq!(rhythm.due(), Some(at(270)), "twenty times the write");
    rhythm.saved();
    assert_eq!(rhythm.due(), None);
    rhythm.changed(at(400));
    assert_eq!(rhythm.due(), Some(at(430)));
}
