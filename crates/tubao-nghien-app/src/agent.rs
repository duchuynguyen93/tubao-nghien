//! The switch that lets an agent in, and what the window does after each of its calls: it draws
//! what changed and leaves the person where they are. No scrolling, no writing of the draft, no
//! line in the status bar.

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context};
use gridcraft_engine::Selection;
use gridcraft_model::Workbook;
use tubao_nghien_core::bridge::{AgentRequest, Bridge};
use tubao_nghien_core::{Book, Draft};
use tubao_nghien_mcp::agent_dir;

use crate::grid::Drag;
use crate::window::NghienWindow;

pub(crate) struct Door {
    calls: async_channel::Sender<AgentRequest>,
    /// Open only while the switch is on.
    bridge: Option<Bridge>,
}

impl Door {
    /// Shut. The calls that come once it is open are served on the window's thread.
    pub fn new(cx: &mut Context<NghienWindow>) -> Door {
        let (calls, requests) = async_channel::unbounded::<AgentRequest>();
        cx.spawn(async move |this, cx| {
            while let Ok(request) = requests.recv().await {
                if this.update(cx, |this, cx| this.serve_agent(request, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Door { calls, bridge: None }
    }

    pub fn shut(&mut self) {
        self.bridge = None;
    }
}

/// What the person was looking at before the agent did something.
struct Seen {
    workbook: Arc<Workbook>,
    sheet: u64,
    selection: Selection,
}

impl NghienWindow {
    pub fn agent_allowed(&self) -> bool {
        self.door.bridge.is_some()
    }

    /// Calls that have arrived and not been run yet.
    pub fn agent_calls_waiting(&self) -> usize {
        self.door.calls.len()
    }

    /// The switch, and "stop" when `false`.
    pub fn set_agent_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        cx.notify();
        if !allowed {
            self.door.shut();
            self.book.clear_agent();
        } else if self.door.bridge.is_none() {
            match Bridge::start(&self.data_dir, self.door.calls.clone()) {
                Ok(bridge) => {
                    self.door.bridge = Some(bridge);
                    self.message = None;
                }
                Err(why) => self.message = Some(why.into()),
            }
        }
    }

    pub fn can_undo_agent(&self) -> bool {
        self.draft.is_none() && self.book.can_undo_agent_turn()
    }

    /// The person's button: takes back the agent's turn.
    pub fn undo_agent_turn(&mut self, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        self.message = None;
        if let Err(why) = self.with_agent(cx, |book, _| book.undo_agent_turn()) {
            self.message = Some(why.into());
        }
    }

    fn serve_agent(&mut self, request: AgentRequest, cx: &mut Context<Self>) {
        let open = self.door.bridge.as_ref().map(Bridge::generation);
        let dir = agent_dir(&self.data_dir);
        if let Some(copy) = self.with_agent(cx, |book, draft| request.serve(book, open, draft, &dir)) {
            cx.background_spawn(async move { copy.run() }).detach();
        }
    }

    /// Runs `f`, which changes the book on the agent's behalf, then catches the window up.
    fn with_agent<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Book, Option<&Draft>) -> R) -> R {
        let seen = Seen { workbook: self.book.workbook().clone(), sheet: self.book.sheet().uid.get(), selection: self.book.selection().clone() };
        let out = f(&mut self.book, self.draft.as_ref());
        self.catch_up(&seen, cx);
        out
    }

    fn catch_up(&mut self, seen: &Seen, cx: &mut Context<Self>) {
        cx.notify();
        let other_sheet = self.book.sheet().uid.get() != seen.sheet;
        let changed = !Arc::ptr_eq(&seen.workbook, self.book.workbook());
        // A drag holds on to lines that may now be other ones.
        let stale = match self.drag {
            Some(Drag::Select { .. }) => other_sheet || *self.book.selection() != seen.selection,
            Some(Drag::Column { .. }) => changed,
            _ => false,
        };
        if stale {
            self.end_drag();
        }
        if other_sheet {
            self.show_tab();
        }
        // Only then: a count still running is for values that are still there.
        if changed {
            self.selection_changed(cx);
        }
    }
}
