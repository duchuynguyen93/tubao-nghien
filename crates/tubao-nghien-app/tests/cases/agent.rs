//! An agent beside the person, through the built `tubao-nghien-mcp` binary, the way a client
//! reaches the window.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gpui_kit::{Modifiers, MouseButton, point, px};
use serde_json::{Value, json};
use tubao_nghien_app::{Question, Reply, strings};

use crate::mac::{Scene, WIDTH};

const PURPLE: u32 = 0x8b3fd9;

/// Cargo puts test binaries at different depths; the relay is in a folder above.
fn relay() -> PathBuf {
    let exe = std::env::current_exe().expect("test binary");
    let found = exe.ancestors().skip(1).map(|d| d.join("tubao-nghien-mcp")).find(|f| f.is_file());
    found.expect("tubao-nghien-mcp missing: run `cargo build -p tubao-nghien-mcp` first")
}

/// An MCP client talking to the real relay process.
struct Agent {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    id: u64,
}

impl Agent {
    fn start(data_dir: &Path) -> Self {
        let mut command = Command::new(relay());
        command.env(tubao_nghien_mcp::HOME_ENV, data_dir).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().expect("tubao-nghien-mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if line.map(|l| tx.send(l)).is_err() {
                    break;
                }
            }
        });
        Self { child, stdin, lines, id: 0 }
    }

    fn send(&mut self, method: &str, params: Value) {
        self.id += 1;
        writeln!(self.stdin, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).expect("write");
    }

    /// Lets the app run until the reply is back.
    fn receive(&mut self, scene: &mut Scene) -> Value {
        let start = Instant::now();
        loop {
            scene.cx.run_until_parked();
            if let Ok(line) = self.lines.try_recv() {
                let reply: Value = serde_json::from_str(&line).expect("json");
                assert_eq!(reply["id"], self.id, "{reply}");
                return reply;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "no reply");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn request(&mut self, scene: &mut Scene, method: &str, params: Value) -> Value {
        self.send(method, params);
        self.receive(scene)
    }

    fn hello(&mut self, scene: &mut Scene) -> Value {
        let client = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}});
        self.request(scene, "initialize", client)
    }

    /// The text of a tool's answer, and whether it is an error.
    fn answer(reply: &Value) -> (String, bool) {
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
        (text.to_string(), result["isError"] == true)
    }

    fn tool(&mut self, scene: &mut Scene, name: &str, args: Value) -> String {
        let reply = self.request(scene, "tools/call", json!({"name": name, "arguments": args}));
        let (text, error) = Self::answer(&reply);
        assert!(!error, "{name}: {text}");
        scene.frame();
        text
    }

    fn refused(&mut self, scene: &mut Scene, name: &str, args: Value) -> String {
        let reply = self.request(scene, "tools/call", json!({"name": name, "arguments": args}));
        let (text, error) = Self::answer(&reply);
        assert!(error, "{name} was let through: {text}");
        scene.frame();
        text
    }

    fn set(&mut self, scene: &mut Scene, cell: &str, input: &str) {
        self.tool(scene, "set_cell", json!({"cell": cell, "input": input}));
    }

    fn run(&mut self, scene: &mut Scene, command: &str, params: Value) {
        self.tool(scene, "execute_command", json!({"command": command, "params": params}));
    }

    /// Sends, and waits until the call is at the window, without letting anything run.
    fn queue(&mut self, scene: &mut Scene, name: &str, args: Value) {
        self.send("tools/call", json!({"name": name, "arguments": args}));
        let start = Instant::now();
        while scene.raw(|a, _, _| a.agent_calls_waiting()) == 0 {
            assert!(start.elapsed() < Duration::from_secs(30), "the call never arrived");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn done(&mut self, scene: &mut Scene) {
        let reply = self.receive(scene);
        let (text, error) = Self::answer(&reply);
        assert!(!error, "{text}");
        scene.frame();
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

fn allow(scene: &mut Scene, on: bool) {
    scene.update(|a, _, cx| a.set_agent_allowed(on, cx));
    scene.frame();
    assert_eq!(scene.update(|a, _, _| a.agent_allowed()), on, "{}", scene.said());
}

fn person(scene: &mut Scene, cell: &str, input: &str) {
    scene.update(|a, _, cx| a.command("cell.set", json!({"cell": cell, "input": input}), cx));
    scene.frame();
}

fn title(scene: &mut Scene) -> String {
    scene.update(|a, _, _| a.title().to_string())
}

fn sheet(scene: &mut Scene) -> String {
    scene.update(|a, _, _| a.book().sheet().name.clone())
}

fn question(scene: &mut Scene) -> Option<Question> {
    scene.update(|a, _, _| a.question())
}

fn answer(scene: &mut Scene, reply: Reply) {
    scene.update(|a, w, cx| a.answer(reply, w, cx));
    scene.frame();
}

fn undoable(scene: &mut Scene) -> bool {
    scene.update(|a, _, _| a.can_undo_agent())
}

fn undo_turn(scene: &mut Scene) {
    scene.update(|a, _, cx| a.undo_agent_turn(cx));
    scene.frame();
}

/// A clean copy of the ledger.
fn fresh(scene: &mut Scene, ledger: &Path) {
    scene.open(ledger);
    if question(scene).is_some() {
        answer(scene, Reply::Discard);
    }
    scene.keys("escape cmd-home");
}

pub(crate) fn run(scene: &mut Scene, dir: &Path) {
    let own = dir.join("ai");
    std::fs::create_dir(&own).expect("dir");
    let ledger = crate::fixture::ledger(&own);
    let other = crate::fixture::small(&own);
    let data = scene.update(|a, _, _| a.data_dir().to_path_buf());
    fresh(scene, &ledger);

    let mut agent = Agent::start(&data);
    let refused = agent.hello(scene);
    assert_eq!(refused["error"]["code"], -32000, "nothing listens while the switch is off: {refused}");

    writes_beside_the_person(scene, &mut agent);
    areas(scene, &mut agent);
    while_the_person_types(scene, &mut agent);
    structure(scene, &mut agent, &ledger);
    turns(scene, &mut agent, &ledger);
    copies(scene, &mut agent, &data);
    drags(scene, &mut agent, &ledger);
    stopping(scene, &mut agent, &other);
    door_taken(scene, &data);
    unsaved(scene, &mut agent, &ledger, &other);
    buttons(scene, &mut agent, &ledger);
    fresh(scene, &other);
}

fn writes_beside_the_person(scene: &mut Scene, agent: &mut Agent) {
    scene.go("B10");
    scene.scroll_to(0.0, 60.0);
    allow(scene, true);
    let hello = agent.hello(scene);
    assert_eq!(hello["result"]["serverInfo"]["name"], "tubao-nghien", "{hello}");
    assert!(agent.tool(scene, "read_range", json!({"range": "A1:B3"})).contains("BÁO CÁO"));
    let clean = title(scene);
    assert!(!clean.starts_with('•'), "reading changed something: {clean}");

    let was = (scene.selected(), scene.scroll(), scene.said());
    agent.set(scene, "M12", "42");
    assert_eq!(scene.value("M12"), "42");
    assert_eq!((scene.selected(), scene.scroll(), scene.said()), was, "the person was moved");
    assert!(title(scene).starts_with('•'));

    agent.run(scene, "selection.set", json!({"range": "M12"}));
    assert_eq!((scene.selected(), scene.scroll()), (was.0, was.1));
    // Let the switch finish sliding: the test clock only moves when told to.
    scene.cx.advance_clock(Duration::from_secs(1));
    let picture = scene.shot("14-ai-duoc-dieu-khien");
    let cell = scene.cell("M12");
    picture.assert_colour(point(cell.left() - px(0.5), cell.center().y), PURPLE, "the agent's outline");
    picture.assert_colour(point(cell.left() + px(1.0), cell.top() - px(8.0)), PURPLE, "the agent's tag");
}

/// Whole columns, and an area across the frozen lines.
fn areas(scene: &mut Scene, agent: &mut Agent) {
    scene.scroll_to(0.0, 0.0);
    agent.run(scene, "selection.set", json!({"range": "M:M"}));
    let picture = scene.shot("16-ai-chon-ca-cot");
    let low = scene.cell("M20");
    picture.assert_colour(point(low.left() - px(0.5), low.center().y), PURPLE, "a whole column");

    scene.scroll_to(200.0, 100.0);
    agent.run(scene, "selection.set", json!({"range": "A1:N30"}));
    scene.shot("17-ai-chon-qua-vung-co-dinh");
    scene.scroll_to(0.0, 0.0);
    // On another sheet than the one shown: nothing is drawn.
    agent.run(scene, "selection.set", json!({"range": "M12"}));
    scene.keys("cmd-pagedown");
    scene.shot("18-ai-o-sheet-khac");
    scene.keys("cmd-pageup");
}

fn while_the_person_types(scene: &mut Scene, agent: &mut Agent) {
    scene.go("M13");
    scene.typed("abc");
    let why = agent.refused(scene, "set_cell", json!({"cell": "M13", "input": "x"}));
    assert!(why.contains("đang soạn"), "{why}");
    assert_eq!((scene.drafted().as_deref(), scene.value("M13").as_str()), (Some("abc"), ""));
    assert!(!undoable(scene), "no taking back while a cell is being typed");

    let caret = |scene: &mut Scene| scene.update(|a, _, _| a.draft().map(|d| d.caret()));
    let was = (caret(scene), scene.selected(), scene.scroll(), scene.said());
    agent.set(scene, "M16", "việc khác");
    agent.run(scene, "selection.set", json!({"range": "M16"}));
    assert_eq!(scene.value("M16"), "việc khác");
    assert_eq!((caret(scene), scene.selected(), scene.scroll(), scene.said()), was);
    assert_eq!(scene.drafted().as_deref(), Some("abc"));
    scene.cx.advance_clock(Duration::from_secs(1));
    scene.shot("15-soan-trong-khi-ai-lam");
    scene.keys("escape");
    assert!(undoable(scene));

    scene.typed("=A5");
    let why = agent.refused(scene, "execute_command", json!({"command": "home.insertRows", "params": {"rows": "3:3"}}));
    assert!(why.contains("công thức"), "{why}");
    assert_eq!(scene.drafted().as_deref(), Some("=A5"));
    scene.keys("escape");
}

fn structure(scene: &mut Scene, agent: &mut Agent, ledger: &Path) {
    fresh(scene, ledger);
    allow(scene, true);
    agent.hello(scene);
    scene.go("B10");
    scene.scroll_to(0.0, 60.0);
    agent.run(scene, "home.insertRows", json!({"rows": "3:4"}));
    assert_eq!((scene.selected(), scene.scroll()), ("B12".into(), (0.0, 60.0)), "moved with its row, the view still");

    // The sheet being looked at goes.
    scene.scroll_to(0.0, 0.0);
    scene.keys("cmd-pagedown");
    assert_eq!(sheet(scene), "Thuế");
    let from = scene.centre("A2");
    scene.cx.simulate_mouse_down(scene.window, from, MouseButton::Left, Modifiers::default());
    scene.frame();
    assert!(scene.update(|a, _, _| a.is_dragging()));
    agent.run(scene, "home.deleteSheet", json!({"sheet": "Thuế"}));
    // The sheet next in the list is the hidden "Nháp", which has no tab to show.
    assert_eq!(sheet(scene), "Phóng to");
    assert!(!scene.update(|a, _, _| a.is_dragging()), "the drag was on the sheet that is gone");
    scene.cx.simulate_mouse_up(scene.window, from, MouseButton::Left, Modifiers::default());
    scene.shot("19-ai-xoa-sheet-dang-xem");
}

fn turns(scene: &mut Scene, agent: &mut Agent, ledger: &Path) {
    fresh(scene, ledger);
    allow(scene, true);
    agent.hello(scene);
    person(scene, "M20", "của tôi");
    assert!(!undoable(scene));
    agent.set(scene, "M21", "1");
    agent.set(scene, "M22", "2");
    assert!(undoable(scene));
    let was = (scene.selected(), scene.scroll());
    undo_turn(scene);
    assert_eq!((scene.value("M20"), scene.value("M21"), scene.value("M22")), ("của tôi".into(), String::new(), String::new()));
    assert_eq!((scene.selected(), scene.scroll(), scene.said()), (was.0, was.1, String::new()));
    assert!(!undoable(scene));

    agent.set(scene, "M21", "1");
    person(scene, "M23", "xen vào");
    assert!(!undoable(scene), "the person's edit came after");
    agent.set(scene, "M22", "2");
    undo_turn(scene);
    assert_eq!((scene.value("M21"), scene.value("M22"), scene.value("M23")), ("1".into(), String::new(), "xen vào".into()));
}

fn copies(scene: &mut Scene, agent: &mut Agent, data: &Path) {
    let was = scene.update(|a, _, _| (a.book().path(), a.book().dirty()));
    assert!(was.1);
    agent.tool(scene, "save_copy", json!({"name": "bản sao.xlsx"}));
    assert!(tubao_nghien_mcp::agent_dir(data).join("bản sao.xlsx").is_file());
    assert_eq!(scene.update(|a, _, _| (a.book().path(), a.book().dirty())), was);
}

/// Changes under a held mouse button.
fn drags(scene: &mut Scene, agent: &mut Agent, ledger: &Path) {
    fresh(scene, ledger);
    allow(scene, true);
    agent.hello(scene);
    let press = |scene: &mut Scene, p| {
        scene.cx.simulate_mouse_down(scene.window, p, MouseButton::Left, Modifiers::default());
        scene.frame();
        assert!(scene.update(|a, _, _| a.is_dragging()));
    };
    let release = |scene: &mut Scene, p| {
        scene.cx.simulate_mouse_up(scene.window, p, MouseButton::Left, Modifiers::default());
        scene.frame();
    };
    let dragging = |scene: &mut Scene| scene.update(|a, _, _| a.is_dragging());

    // Selecting: a change elsewhere leaves it, one that moves the anchor ends it.
    let from = scene.centre("B10");
    press(scene, from);
    agent.set(scene, "M12", "1");
    assert!(dragging(scene));
    agent.run(scene, "home.insertRows", json!({"rows": "3:3"}));
    assert!(!dragging(scene));
    assert_eq!(scene.selected(), "B11");
    release(scene, from);

    let cell = scene.cell("B10");
    let header = scene.grid(0.0, 6.0).y;
    let edge = point(cell.right(), header);
    press(scene, edge);
    scene.cx.simulate_mouse_move(scene.window, point(edge.x + px(40.0), header), Some(MouseButton::Left), Modifiers::default());
    scene.frame();
    agent.set(scene, "M12", "2");
    assert!(!dragging(scene), "a column being resized");
    release(scene, point(edge.x + px(40.0), header));
    assert_eq!(scene.cell("B10").size.width, cell.size.width);
}

/// Another window holds the door: the switch stays off and says why.
fn door_taken(scene: &mut Scene, data: &Path) {
    allow(scene, false);
    let (calls, _requests) = async_channel::unbounded();
    let other = tubao_nghien_core::bridge::Bridge::start(data, calls).expect("the door is free");
    scene.update(|a, _, cx| a.set_agent_allowed(true, cx));
    assert!(!scene.update(|a, _, _| a.agent_allowed()));
    assert!(scene.update(|a, _, _| a.message().is_some_and(|m| m.contains("khác"))));
    drop(other);
    allow(scene, true);
    assert!(scene.update(|a, _, _| a.agent_allowed()));
    allow(scene, false);
}

fn stopping(scene: &mut Scene, agent: &mut Agent, other: &Path) {
    agent.run(scene, "selection.set", json!({"range": "M12"}));
    allow(scene, false);
    assert!(scene.update(|a, _, _| a.book().agent_selection().is_none()), "its selection goes with it");
    let refused = agent.request(scene, "tools/call", json!({"name": "read_range", "arguments": {"range": "A1"}}));
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
    allow(scene, true);
    agent.tool(scene, "read_range", json!({"range": "A1"}));

    // The book was saved as a copy only, so there is a question first.
    scene.open(other);
    if question(scene).is_some() {
        assert!(scene.update(|a, _, _| a.agent_allowed()), "not before the book is replaced");
        answer(scene, Reply::Discard);
    }
    assert!(!scene.update(|a, _, _| a.agent_allowed()), "another book turns the switch off");
    assert!(scene.said().starts_with(strings::AGENT_OFF), "{}", scene.said());
    let refused = agent.request(scene, "tools/call", json!({"name": "read_range", "arguments": {"range": "A1"}}));
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
    scene.open(other);
    assert!(!scene.said().starts_with(strings::AGENT_OFF), "nothing to say when it was off");
}

/// The agent changes the book while the person is being asked, or a file is on its way.
fn unsaved(scene: &mut Scene, agent: &mut Agent, ledger: &Path, other: &Path) {
    fresh(scene, ledger);
    allow(scene, true);
    agent.hello(scene);

    person(scene, "M20", "tôi");
    scene.open(other);
    assert_eq!(question(scene), Some(Question::Unsaved));
    agent.set(scene, "M21", "lúc đang hỏi");
    answer(scene, Reply::Discard);
    assert_eq!(question(scene), Some(Question::Unsaved), "asked again");
    assert_eq!(scene.value("M21"), "lúc đang hỏi");
    answer(scene, Reply::Cancel);

    // Changed while the save the person chose is running.
    scene.open(other);
    agent.queue(scene, "set_cell", json!({"cell": "M22", "input": "lúc đang lưu"}));
    scene.raw(|a, w, cx| a.answer(Reply::Save, w, cx));
    agent.done(scene);
    assert_eq!(question(scene), Some(Question::Unsaved), "asked again after the save");
    assert_eq!((scene.value("M22"), scene.update(|a, _, _| a.book().dirty())), ("lúc đang lưu".into(), true));
    answer(scene, Reply::Cancel);

    // Changed while a file is being read.
    scene.keys("cmd-s");
    assert!(!scene.update(|a, _, _| a.book().dirty()));
    agent.queue(scene, "set_cell", json!({"cell": "M23", "input": "lúc đang đọc"}));
    let path = other.to_path_buf();
    scene.raw(|a, w, cx| a.open(path, w, cx));
    agent.done(scene);
    assert_eq!(question(scene), Some(Question::Unsaved));
    assert_eq!((scene.update(|a, _, _| a.book().path()), scene.value("M23")), (Some(ledger.to_path_buf()), "lúc đang đọc".into()));
    answer(scene, Reply::Cancel);
}

/// The three controls themselves, clicked: they sit at the right end of the toolbar.
fn buttons(scene: &mut Scene, agent: &mut Agent, ledger: &Path) {
    fresh(scene, ledger);
    let y = scene.grid(0.0, 0.0).y - px(19.0);
    let click = |scene: &mut Scene, from_right: f32| scene.click(point(px(WIDTH - from_right), y), Modifiers::default());
    let allowed = |scene: &mut Scene| scene.update(|a, _, _| a.agent_allowed());
    let was = (scene.selected(), scene.scroll());

    click(scene, SWITCH_AT);
    assert!(allowed(scene), "the switch");
    agent.hello(scene);
    agent.set(scene, "M12", "1");
    click(scene, UNDO_AT);
    assert_eq!(scene.value("M12"), "", "the undo button");
    click(scene, STOP_AT);
    assert!(!allowed(scene), "the stop button");
    assert_eq!((scene.selected(), scene.scroll()), was);
}

/// Where the controls are, from the window's right edge.
const SWITCH_AT: f32 = 330.0;
const STOP_AT: f32 = 170.0;
const UNDO_AT: f32 = 70.0;
