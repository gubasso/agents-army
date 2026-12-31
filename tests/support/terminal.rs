//! The terminal `lark`: sessions with tabs, and a real pseudo-terminal in each.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::desktop::Desktop;
use super::process::family;
use super::protocol::Answer;
use super::pty::{Pty, WIDE};
use super::server::Fake;
use super::wait::wait_for;

/// One tab, with one terminal for each program that `open` got for it.
#[derive(Clone)]
pub struct Tab {
    pub id: String,
    pub session: String,
    /// The id of the window that the desktop knows.
    pub desktop_window: String,
    pub title: String,
    pub soldier: Option<String>,
    pub dir: PathBuf,
    pub panes: Vec<Pty>,
}

impl Tab {
    /// The terminal of the main program.
    #[must_use]
    pub fn main(&self) -> &Pty {
        &self.panes[0]
    }

    /// The user closes the tab.
    pub fn close(&self) {
        for pane in &self.panes {
            pane.close();
        }
        for pane in &self.panes {
            pane.wait_for_the_end();
        }
    }

    fn runs(&self) -> bool {
        self.panes.iter().any(|pane| pane.end().is_none())
    }

    fn pane_with(&self, pid: i32) -> Option<&Pty> {
        self.panes
            .iter()
            .find(|pane| family(pane.pid).iter().any(|process| process.pid == pid))
    }
}

struct Session {
    id: String,
    on_the_desktop: String,
    front: String,
    tabs: Vec<Tab>,
    /// Its own program. Without one, the terminal is a part of the test.
    program: Option<Fake>,
}

#[derive(Default)]
struct State {
    sessions: Vec<Session>,
    next: u32,
    start: Vec<String>,
    interruption: Option<Interruption>,
    /// The program of the next new session, which runs already.
    next_program: Option<Fake>,
    /// The program of this session runs, and answers no action.
    silent: Option<String>,
}

/// It gets the environment of the new tab.
type Act = Box<dyn FnOnce(&BTreeMap<String, String>) + Send>;

/// What happens during the next action `open`, before its answer.
struct Interruption {
    tab: TabOfAnOpening,
    act: Act,
}

/// What becomes of the tab of an interrupted opening.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabOfAnOpening {
    OpensBefore,
    OpensAfter,
    Fails,
}

/// The terminal program of the user.
#[derive(Clone)]
pub struct Terminal {
    state: Arc<Mutex<State>>,
    desktop: Desktop,
}

impl Terminal {
    pub(super) fn new(desktop: Desktop) -> Self {
        Self {
            state: Arc::default(),
            desktop,
        }
    }

    /// Do something during the next action `open`.
    pub(super) fn interrupt_the_next_open(
        &self,
        tab: TabOfAnOpening,
        act: impl FnOnce(&BTreeMap<String, String>) + Send + 'static,
    ) {
        self.state().interruption = Some(Interruption {
            tab,
            act: Box::new(act),
        });
    }

    /// The next new session belongs to this program.
    pub(super) fn set_next_program(&self, program: Fake) {
        self.state().next_program = Some(program);
    }

    /// The program of the session with this soldier answers nothing, or it answers
    /// again.
    pub(super) fn set_silent(&self, soldier: Option<&str>) {
        let session = soldier.map(|name| self.tab_of(name).session);
        self.state().silent = session;
    }

    /// The state, without each tab whose programs ended. A tab closes with its
    /// last program, and a session with its last tab.
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for session in &mut state.sessions {
            session.tabs.retain(Tab::runs);
            if !session.tabs.iter().any(|tab| tab.id == session.front) {
                session.front = session
                    .tabs
                    .first()
                    .map_or_else(String::new, |tab| tab.id.clone());
            }
        }
        state.sessions.retain(|session| {
            if session.tabs.is_empty() {
                self.desktop.remove_window(&session.on_the_desktop);
            }
            !session.tabs.is_empty()
        });
        state
    }

    /// Every tab, by session and then by its place.
    #[must_use]
    pub fn tabs(&self) -> Vec<Tab> {
        self.state()
            .sessions
            .iter()
            .flat_map(|session| session.tabs.clone())
            .collect()
    }

    /// The ids of the sessions, from the oldest to the newest.
    #[must_use]
    pub fn sessions(&self) -> Vec<String> {
        self.state()
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect()
    }

    /// Wait for the tab of a soldier.
    #[track_caller]
    #[must_use]
    pub fn tab_of(&self, soldier: &str) -> Tab {
        wait_for(&format!("tab of `{soldier}`"), || {
            self.tabs()
                .into_iter()
                .find(|tab| tab.soldier.as_deref() == Some(soldier))
        })
    }

    /// The tab where a program runs.
    #[track_caller]
    #[must_use]
    pub fn tab_with(&self, program: &Pty) -> Tab {
        self.tabs()
            .into_iter()
            .find(|tab| tab.panes.iter().any(|pane| pane.pid == program.pid))
            .unwrap_or_else(|| panic!("no tab runs `{}`", program.argv.join(" ")))
    }

    /// The titles of the tabs in the session of a soldier, in their order.
    #[track_caller]
    #[must_use]
    pub fn titles_beside(&self, soldier: &str) -> Vec<String> {
        let session = self.tab_of(soldier).session;
        self.tabs()
            .into_iter()
            .filter(|tab| tab.session == session)
            .map(|tab| tab.title)
            .collect()
    }

    /// The tab that the user sees and types into, where `lark` has the focus.
    #[must_use]
    pub fn front(&self) -> Option<Tab> {
        let focus = self.desktop.focus();
        let state = self.state();
        let session = state
            .sessions
            .iter()
            .find(|session| session.on_the_desktop == focus)?;
        session
            .tabs
            .iter()
            .find(|tab| tab.id == session.front)
            .cloned()
    }

    /// The user opens a tab in a new session and starts a program there.
    pub(super) fn open_by_hand(
        &self,
        dir: &Path,
        argv: &[String],
        env: &BTreeMap<String, String>,
    ) -> std::io::Result<Tab> {
        let commands = [argv.to_vec()];
        self.open(None, None, None, "by hand", None, dir, &commands, env)
    }

    /// The user opens a tab directly after another one.
    pub(super) fn open_after(
        &self,
        tab: &Tab,
        argv: &[String],
        env: &BTreeMap<String, String>,
    ) -> std::io::Result<Tab> {
        let mut tabs = self.tabs();
        tabs.retain(|other| other.session == tab.session);
        let place = tabs.iter().position(|other| other.id == tab.id);
        let place = place.map(|place| place + 1);
        let commands = [argv.to_vec()];
        let session = Some(tab.session.as_str());
        self.open(
            None, session, place, "by hand", None, &tab.dir, &commands, env,
        )
    }

    /// The user starts a program beside the one of a tab, in the same tab.
    pub(super) fn open_beside(
        &self,
        tab: &Tab,
        argv: &[String],
        env: &BTreeMap<String, String>,
    ) -> std::io::Result<Pty> {
        let mut state = self.state();
        let start = state.start.clone();
        let session = state.sessions.iter_mut().find(|one| one.id == tab.session);
        let session =
            session.ok_or_else(|| std::io::Error::other(format!("lark: no tab {}", tab.id)))?;
        let pane = match &session.program {
            Some(program) => Pty::start_in(program, argv, &tab.dir, env, WIDE)?,
            None => Pty::start(&start, argv, &tab.dir, env, WIDE)?,
        };
        for tab in session.tabs.iter_mut().filter(|other| other.id == tab.id) {
            tab.panes.push(pane.clone());
        }
        drop(state);
        Ok(pane)
    }

    pub(super) fn after_boot(&self, start: Vec<String>) {
        let mut state = self.state();
        for session in state.sessions.drain(..) {
            self.desktop.remove_window(&session.on_the_desktop);
        }
        state.start = start;
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "they are the fields of the action `open`"
    )]
    fn open(
        &self,
        program: Option<Fake>,
        session: Option<&str>,
        position: Option<usize>,
        title: &str,
        soldier: Option<&str>,
        dir: &Path,
        commands: &[Vec<String>],
        env: &BTreeMap<String, String>,
    ) -> std::io::Result<Tab> {
        let mut state = self.state();
        let place = match session {
            Some(id) => state
                .sessions
                .iter()
                .position(|session| session.id == id)
                .ok_or_else(|| std::io::Error::other(format!("lark: no session {id}")))?,
            None => state.sessions.len(),
        };
        let program = state
            .sessions
            .get(place)
            .map_or(program, |session| session.program.clone());
        let panes = commands
            .iter()
            .map(|argv| {
                if argv.is_empty() {
                    return Err(std::io::Error::other("lark: an empty command"));
                }
                program.as_ref().map_or_else(
                    || Pty::start(&state.start, argv, dir, env, WIDE),
                    |program| Pty::start_in(program, argv, dir, env, WIDE),
                )
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        if panes.is_empty() {
            return Err(std::io::Error::other("lark: no command"));
        }
        state.next += 1;
        let tab_id = format!("t{}", state.next);
        if place == state.sessions.len() {
            let id = format!("s{}", state.next);
            state.sessions.push(Session {
                id,
                on_the_desktop: self.desktop.add_window(),
                front: tab_id.clone(),
                tabs: Vec::new(),
                program,
            });
        }
        let session = &mut state.sessions[place];
        let tab = Tab {
            id: tab_id,
            session: session.id.clone(),
            desktop_window: session.on_the_desktop.clone(),
            title: title.to_owned(),
            soldier: soldier.map(str::to_owned),
            dir: dir.to_owned(),
            panes,
        };
        let position = position.map_or(session.tabs.len(), |place| place.min(session.tabs.len()));
        session.tabs.insert(position, tab.clone());
        drop(state);
        Ok(tab)
    }

    fn find(&self, input: &Value) -> Result<Tab, Answer> {
        let session = input["session"].as_str().unwrap_or_default();
        let id = input["tab"].as_str().unwrap_or_default();
        self.must_answer(Some(session))?;
        self.tabs()
            .into_iter()
            .find(|tab| tab.id == id && tab.session == session)
            .ok_or_else(|| failure(&format!("lark: no tab {id} in the session {session}")))
    }

    fn must_answer(&self, session: Option<&str>) -> Result<(), Answer> {
        let silent = self.state().silent.clone();
        if silent.is_some() && silent.as_deref() == session {
            return Err(failure("lark: the session gives no answer"));
        }
        Ok(())
    }

    fn find_pane(&self, input: &Value) -> Result<Pty, Answer> {
        let tab = self.find(input)?;
        let pid = input["pid"].as_i64().unwrap_or_default();
        i32::try_from(pid)
            .ok()
            .and_then(|pid| tab.pane_with(pid).cloned())
            .ok_or_else(|| failure(&format!("lark: no process {pid} in the tab {}", tab.id)))
    }

    /// End the part of a tab where a process runs, or the whole tab. What stays of
    /// a tab is the tab of no soldier.
    fn close(&self, input: &Value) -> Result<Answer, Answer> {
        let tab = self.find(input)?;
        if input["pid"].is_null() {
            tab.close();
            return Ok(Answer::default());
        }
        let closed = self.find_pane(input)?;
        closed.close();
        closed.wait_for_the_end();
        for session in &mut self.state().sessions {
            for left in session.tabs.iter_mut().filter(|left| left.id == tab.id) {
                left.panes.retain(|pane| pane.pid != closed.pid);
                left.soldier = None;
            }
        }
        Ok(Answer::default())
    }

    /// One action of the terminal profile.
    /// `program` is the one that a new session has.
    pub(super) fn act(&self, action: &str, input: &Value, program: Option<Fake>) -> Answer {
        let answer = self.try_act(action, input, program);
        answer.unwrap_or_else(|answer| answer)
    }

    fn try_act(
        &self,
        action: &str,
        input: &Value,
        program: Option<Fake>,
    ) -> Result<Answer, Answer> {
        if input["schema_version"] != 1 {
            return Err(failure("lark: no schema_version 1 on stdin"));
        }
        match action {
            "list" => Ok(success(&self.list())),
            "open" => self.open_from(input, program),
            "focus" => {
                let tab = self.find(input)?;
                for session in &mut self.state().sessions {
                    if session.id == tab.session {
                        session.front.clone_from(&tab.id);
                    }
                }
                self.desktop.set_focus(&tab.desktop_window);
                Ok(Answer::default())
            }
            "close" => self.close(input),
            "screen" => Ok(success(&json!({ "text": self.find_pane(input)?.screen() }))),
            _ => Err(failure(&format!("lark: no action {action}"))),
        }
    }

    fn list(&self) -> Value {
        let state = self.state();
        let sessions: Vec<Value> = state
            .sessions
            .iter()
            .filter(|session| state.silent.as_ref() != Some(&session.id))
            .map(|session| {
                let tabs: Vec<Value> = session
                    .tabs
                    .iter()
                    .map(|tab| {
                        let processes: Vec<Value> = tab
                            .panes
                            .iter()
                            .flat_map(|pane| {
                                let title = Some(pane.title()).filter(|title| !title.is_empty());
                                let family = family(pane.pid).into_iter();
                                family.map(move |process| (process, title.clone()))
                            })
                            .map(|(process, title)| {
                                let mut process =
                                    json!({ "pid": process.pid, "command": process.argv });
                                if let Some(title) = title {
                                    process["program_title"] = json!(title);
                                }
                                process
                            })
                            .collect();
                        json!({
                            "tab": tab.id,
                            "title": tab.title,
                            "soldier": tab.soldier,
                            "processes": processes,
                        })
                    })
                    .collect();
                json!({
                    "session": session.id,
                    "desktop_window": session.on_the_desktop,
                    "tabs": tabs,
                })
            })
            .collect();
        if state.silent.is_some() {
            return json!({ "sessions": sessions, "complete": false });
        }
        json!({ "sessions": sessions })
    }

    fn open_from(&self, input: &Value, program: Option<Fake>) -> Result<Answer, Answer> {
        let wrong = |field: &str| failure(&format!("lark: the field `{field}` is wrong: {input}"));
        let commands: Vec<Vec<String>> =
            serde_json::from_value(input["commands"].clone()).map_err(|_| wrong("commands"))?;
        let env: BTreeMap<String, String> =
            serde_json::from_value(input["env"].clone()).map_err(|_| wrong("env"))?;
        let dir = input["dir"].as_str().ok_or_else(|| wrong("dir"))?;
        let title = input["title"].as_str().ok_or_else(|| wrong("title"))?;
        let position: Option<usize> =
            serde_json::from_value(input["position"].clone()).map_err(|_| wrong("position"))?;
        self.must_answer(input["session"].as_str())?;
        let program = if input["session"].is_null() {
            self.state().next_program.take().or(program)
        } else {
            program
        };
        let interruption = self.state().interruption.take();
        let mut act_after = None;
        if let Some(Interruption { tab, act }) = interruption {
            if tab == TabOfAnOpening::OpensBefore {
                act_after = Some(act);
            } else {
                act(&env);
            }
            if tab == TabOfAnOpening::Fails {
                return Err(failure("lark: no tab opened"));
            }
        }
        let tab = self
            .open(
                program,
                input["session"].as_str(),
                position,
                title,
                input["soldier"].as_str(),
                Path::new(dir),
                &commands,
                &env,
            )
            .map_err(|error| failure(&error.to_string()))?;
        if let Some(act) = act_after {
            act(&env);
        }
        Ok(success(&json!({
            "session": tab.session,
            "tab": tab.id,
            "desktop_window": tab.desktop_window,
        })))
    }
}

pub(super) fn success(value: &Value) -> Answer {
    Answer {
        code: 0,
        stdout: format!("{value}\n"),
        stderr: String::new(),
    }
}

pub(super) fn failure(text: &str) -> Answer {
    Answer {
        code: 1,
        stdout: String::new(),
        stderr: format!("{text}\n"),
    }
}
