//! The terminal `lark`: windows with tabs, and a real pseudo-terminal in each.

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
    pub window: String,
    /// The id of the window that the desktop knows.
    pub desktop_window: String,
    pub title: String,
    pub session: Option<String>,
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

struct Window {
    id: String,
    on_the_desktop: String,
    front: String,
    tabs: Vec<Tab>,
    /// Its own program. Without one, the terminal is a part of the test.
    program: Option<Fake>,
}

#[derive(Default)]
struct State {
    windows: Vec<Window>,
    next: u32,
    start: Vec<String>,
    interruption: Option<Interruption>,
    /// The program of the next new window, which runs already.
    next_program: Option<Fake>,
    /// The program of this window runs, and answers no action.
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

    /// The next new window belongs to this program.
    pub(super) fn set_next_program(&self, program: Fake) {
        self.state().next_program = Some(program);
    }

    /// The program of the window with this session answers nothing, or it answers
    /// again.
    pub(super) fn set_silent(&self, session: Option<&str>) {
        let window = session.map(|name| self.tab_of(name).window);
        self.state().silent = window;
    }

    /// The state, without each tab whose programs ended. A tab closes with its
    /// last program, and a window with its last tab.
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for window in &mut state.windows {
            window.tabs.retain(Tab::runs);
            if !window.tabs.iter().any(|tab| tab.id == window.front) {
                window.front = window
                    .tabs
                    .first()
                    .map_or_else(String::new, |tab| tab.id.clone());
            }
        }
        state.windows.retain(|window| {
            if window.tabs.is_empty() {
                self.desktop.remove_window(&window.on_the_desktop);
            }
            !window.tabs.is_empty()
        });
        state
    }

    /// Every tab, by window and then by its place.
    #[must_use]
    pub fn tabs(&self) -> Vec<Tab> {
        self.state()
            .windows
            .iter()
            .flat_map(|window| window.tabs.clone())
            .collect()
    }

    /// The ids of the windows, from the oldest to the newest.
    #[must_use]
    pub fn windows(&self) -> Vec<String> {
        self.state()
            .windows
            .iter()
            .map(|window| window.id.clone())
            .collect()
    }

    /// Wait for the tab of a session.
    #[track_caller]
    #[must_use]
    pub fn tab_of(&self, session: &str) -> Tab {
        wait_for(&format!("tab of `{session}`"), || {
            self.tabs()
                .into_iter()
                .find(|tab| tab.session.as_deref() == Some(session))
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

    /// The titles of the tabs in the window of a session, in their order.
    #[track_caller]
    #[must_use]
    pub fn titles_beside(&self, session: &str) -> Vec<String> {
        let window = self.tab_of(session).window;
        self.tabs()
            .into_iter()
            .filter(|tab| tab.window == window)
            .map(|tab| tab.title)
            .collect()
    }

    /// The tab that the user sees and types into, where `lark` has the focus.
    #[must_use]
    pub fn front(&self) -> Option<Tab> {
        let focus = self.desktop.focus();
        let state = self.state();
        let window = state
            .windows
            .iter()
            .find(|window| window.on_the_desktop == focus)?;
        window
            .tabs
            .iter()
            .find(|tab| tab.id == window.front)
            .cloned()
    }

    /// The user opens a tab in a new window and starts a program there.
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
        tabs.retain(|other| other.window == tab.window);
        let place = tabs.iter().position(|other| other.id == tab.id);
        let place = place.map(|place| place + 1);
        let commands = [argv.to_vec()];
        let window = Some(tab.window.as_str());
        self.open(
            None, window, place, "by hand", None, &tab.dir, &commands, env,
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
        let window = state.windows.iter_mut().find(|one| one.id == tab.window);
        let window =
            window.ok_or_else(|| std::io::Error::other(format!("lark: no tab {}", tab.id)))?;
        let pane = match &window.program {
            Some(program) => Pty::start_in(program, argv, &tab.dir, env, WIDE)?,
            None => Pty::start(&start, argv, &tab.dir, env, WIDE)?,
        };
        for tab in window.tabs.iter_mut().filter(|other| other.id == tab.id) {
            tab.panes.push(pane.clone());
        }
        drop(state);
        Ok(pane)
    }

    pub(super) fn after_boot(&self, start: Vec<String>) {
        let mut state = self.state();
        for window in state.windows.drain(..) {
            self.desktop.remove_window(&window.on_the_desktop);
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
        window: Option<&str>,
        position: Option<usize>,
        title: &str,
        session: Option<&str>,
        dir: &Path,
        commands: &[Vec<String>],
        env: &BTreeMap<String, String>,
    ) -> std::io::Result<Tab> {
        let mut state = self.state();
        let place = match window {
            Some(id) => state
                .windows
                .iter()
                .position(|window| window.id == id)
                .ok_or_else(|| std::io::Error::other(format!("lark: no window {id}")))?,
            None => state.windows.len(),
        };
        let program = state
            .windows
            .get(place)
            .map_or(program, |window| window.program.clone());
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
        if place == state.windows.len() {
            let id = format!("w{}", state.next);
            state.windows.push(Window {
                id,
                on_the_desktop: self.desktop.add_window(),
                front: tab_id.clone(),
                tabs: Vec::new(),
                program,
            });
        }
        let window = &mut state.windows[place];
        let tab = Tab {
            id: tab_id,
            window: window.id.clone(),
            desktop_window: window.on_the_desktop.clone(),
            title: title.to_owned(),
            session: session.map(str::to_owned),
            dir: dir.to_owned(),
            panes,
        };
        let position = position.map_or(window.tabs.len(), |place| place.min(window.tabs.len()));
        window.tabs.insert(position, tab.clone());
        drop(state);
        Ok(tab)
    }

    fn find(&self, input: &Value) -> Result<Tab, Answer> {
        let window = input["window"].as_str().unwrap_or_default();
        let id = input["tab"].as_str().unwrap_or_default();
        self.must_answer(Some(window))?;
        self.tabs()
            .into_iter()
            .find(|tab| tab.id == id && tab.window == window)
            .ok_or_else(|| failure(&format!("lark: no tab {id} in the window {window}")))
    }

    fn must_answer(&self, window: Option<&str>) -> Result<(), Answer> {
        let silent = self.state().silent.clone();
        if silent.is_some() && silent.as_deref() == window {
            return Err(failure("lark: the window gives no answer"));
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
    /// a tab is the tab of no session.
    fn close(&self, input: &Value) -> Result<Answer, Answer> {
        let tab = self.find(input)?;
        if input["pid"].is_null() {
            tab.close();
            return Ok(Answer::default());
        }
        let closed = self.find_pane(input)?;
        closed.close();
        closed.wait_for_the_end();
        for window in &mut self.state().windows {
            for left in window.tabs.iter_mut().filter(|left| left.id == tab.id) {
                left.panes.retain(|pane| pane.pid != closed.pid);
                left.session = None;
            }
        }
        Ok(Answer::default())
    }

    /// One action of the terminal profile.
    /// `program` is the one that a new window has.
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
                for window in &mut self.state().windows {
                    if window.id == tab.window {
                        window.front.clone_from(&tab.id);
                    }
                }
                self.desktop.set_focus(&tab.desktop_window);
                Ok(Answer::default())
            }
            "close" => self.close(input),
            "screen" => Ok(success(&json!({ "text": self.find_pane(input)?.screen() }))),
            "type" => {
                let text = input["text"].as_str().unwrap_or_default();
                let control = |key: char| key.is_control() && key != '\n' && key != '\t';
                if text.chars().any(control) {
                    return Err(failure("lark: a control character in the text"));
                }
                self.find_pane(input)?.paste(text);
                Ok(Answer::default())
            }
            _ => Err(failure(&format!("lark: no action {action}"))),
        }
    }

    fn list(&self) -> Value {
        let state = self.state();
        let windows: Vec<Value> = state
            .windows
            .iter()
            .filter(|window| state.silent.as_ref() != Some(&window.id))
            .map(|window| {
                let tabs: Vec<Value> = window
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
                            "session": tab.session,
                            "processes": processes,
                        })
                    })
                    .collect();
                json!({
                    "window": window.id,
                    "desktop_window": window.on_the_desktop,
                    "tabs": tabs,
                })
            })
            .collect();
        if state.silent.is_some() {
            return json!({ "windows": windows, "complete": false });
        }
        json!({ "windows": windows })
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
        self.must_answer(input["window"].as_str())?;
        let program = if input["window"].is_null() {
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
                input["window"].as_str(),
                position,
                title,
                input["session"].as_str(),
                Path::new(dir),
                &commands,
                &env,
            )
            .map_err(|error| failure(&error.to_string()))?;
        if let Some(act) = act_after {
            act(&env);
        }
        Ok(success(&json!({
            "window": tab.window,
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
