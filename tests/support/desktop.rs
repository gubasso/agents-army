//! The desktop `roost`: nine desktops, the windows on them, and the focus.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::protocol::Answer;

/// The window where the user works in something else, such as a browser.
pub const BROWSER: &str = "1001";

struct State {
    desktops: Vec<String>,
    current: String,
    windows: Vec<(String, Option<String>)>,
    focus: String,
    next: u32,
}

/// The desktop of the user.
#[derive(Clone)]
pub struct Desktop(Arc<Mutex<State>>);

impl Desktop {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            desktops: (1..=9).map(|number: u8| number.to_string()).collect(),
            current: "1".to_owned(),
            windows: vec![(BROWSER.to_owned(), Some("1".to_owned()))],
            focus: BROWSER.to_owned(),
            next: 71_303_175,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window that gets the keys of the user.
    #[must_use]
    pub fn focus(&self) -> String {
        self.state().focus.clone()
    }

    /// The user works in the browser again.
    pub fn focus_the_browser(&self) {
        self.set_focus(BROWSER);
    }

    /// The desktop that holds a window. A window on every desktop has none.
    #[must_use]
    pub fn desktop_of(&self, window: &str) -> Option<String> {
        self.state()
            .windows
            .iter()
            .find(|(id, _)| id == window)
            .and_then(|(_, desktop)| desktop.clone())
    }

    /// The user moves a window, or shows it on every desktop with `None`.
    pub fn move_window(&self, window: &str, desktop: Option<&str>) {
        for (id, place) in &mut self.state().windows {
            if id == window {
                *place = desktop.map(str::to_owned);
            }
        }
    }

    pub(super) fn add_window(&self) -> String {
        let mut state = self.state();
        let id = state.next.to_string();
        state.next += 1;
        let desktop = state.current.clone();
        state.windows.push((id.clone(), Some(desktop)));
        drop(state);
        id
    }

    pub(super) fn remove_window(&self, window: &str) {
        let mut state = self.state();
        state.windows.retain(|(id, _)| id != window);
        if state.focus == window {
            BROWSER.clone_into(&mut state.focus);
        }
    }

    pub(super) fn set_focus(&self, window: &str) {
        let mut state = self.state();
        window.clone_into(&mut state.focus);
        let desktop = state
            .windows
            .iter()
            .find(|(id, _)| id == window)
            .and_then(|(_, desktop)| desktop.clone());
        if let Some(desktop) = desktop {
            state.current = desktop;
        }
    }

    /// One action of the desktop profile.
    pub(super) fn act(&self, action: &str, input: &Value) -> Answer {
        let window = input["window"].as_str().unwrap_or_default();
        let known = self.state().windows.iter().any(|(id, _)| id == window);
        if input["schema_version"] != 1 {
            return super::terminal::failure("roost: no schema_version 1 on stdin");
        }
        match action {
            "desktops" => {
                let state = self.state();
                let windows: Vec<Value> = state
                    .windows
                    .iter()
                    .map(|(id, desktop)| json!({ "window": id, "desktop": desktop }))
                    .collect();
                super::terminal::success(&json!({
                    "desktops": state.desktops,
                    "windows": windows,
                }))
            }
            "place" | "focus" if !known => {
                super::terminal::failure(&format!("roost: no window {window}"))
            }
            "place" => {
                let desktop = input["desktop"].as_str().unwrap_or_default();
                if !self.state().desktops.iter().any(|name| name == desktop) {
                    return super::terminal::failure(&format!("roost: no desktop {desktop}"));
                }
                self.move_window(window, Some(desktop));
                Answer::default()
            }
            "focus" => {
                self.set_focus(window);
                Answer::default()
            }
            _ => super::terminal::failure(&format!("roost: no action {action}")),
        }
    }
}
