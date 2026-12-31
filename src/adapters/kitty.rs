//! The shipped terminal profile `kitty`, through the remote control of kitty.

mod program;
mod remote;
mod start;

use serde_json::{Value, json};

use super::ewmh::{self, Display};
use super::processes::Processes;
use super::terminal::{Closing, Open, Opened, Place, Running, Session, Sessions, Tab};
use program::Program;
use remote::{Found, Instance, OsWindow, Pane};
use start::Start;

/// The variable of a pane that keeps the name of a soldier.
const SOLDIER: &str = "agents_army_soldier";

type Answer<T> = Result<T, String>;

/// The pane of a tab, by a process that can run in it.
#[derive(Debug, serde::Deserialize)]
pub struct Look {
    session: String,
    tab: String,
    pid: u32,
}

/// The text on a part of a tab.
#[derive(Debug, serde::Serialize)]
pub struct Screen {
    text: String,
}

/// The sessions of each instance. An instance that does not run yet is no failure, only a
/// host where none can run.
pub fn list() -> Answer<Sessions> {
    program::kitty()?;
    let found = remote::all()?;
    Ok(sessions_of(&found, &Processes::look()))
}

fn sessions_of(found: &Found, processes: &Processes) -> Sessions {
    let sessions = found
        .all
        .iter()
        .flat_map(|(instance, own)| own.iter().map(|one| session(instance, one, processes)));
    Sessions {
        sessions: sessions.collect(),
        // A part of a tab can be missing after a failed look.
        complete: found.is_complete && !processes.has_a_gap(),
    }
}

fn session(instance: &Instance, own: &OsWindow, processes: &Processes) -> Session {
    let tabs = own.tabs.iter().map(|tab| {
        let running = tab
            .windows
            .iter()
            .flat_map(|pane| processes.below(pane.pid));
        let running = running.map(|one| Running {
            pid: one.pid,
            command: one.command.clone(),
        });
        Tab {
            tab: instance.id_of(tab.id),
            title: tab.title.clone(),
            soldier: tab
                .windows
                .iter()
                .find_map(|pane| pane.user_vars.get(SOLDIER).cloned()),
            processes: running.collect(),
        }
    });
    Session {
        session: instance.id_of(own.id),
        desktop_window: own.platform_window_id.map(|id| id.to_string()),
        tabs: tabs.collect(),
    }
}

pub fn open(input: &Open) -> Answer<Opened> {
    let pane = match &input.session {
        None => new_session(input)?,
        Some(session) => new_tab(input, session)?,
    };
    let windows = pane.0.windows()?;
    let found = windows.iter().find_map(|window| {
        let has_it = |tab: &&remote::Tab| tab.windows.iter().any(|one| one.id == pane.1);
        Some((window, window.tabs.iter().find(has_it)?))
    });
    let (window, tab) = found.ok_or("the new tab closed at once")?;
    Ok(Opened {
        session: pane.0.id_of(window.id),
        tab: pane.0.id_of(tab.id),
        desktop_window: window.platform_window_id.map(|id| id.to_string()),
    })
}

/// Start an instance with one window, and give the focus back where the desktop moved
/// it.
fn new_session(input: &Open) -> Answer<(Instance, u64)> {
    let display = Display::connect().ok();
    let before = display.as_ref().and_then(|display| display.active().ok()?);
    let command = input.commands.first().ok_or("`commands` is empty")?;
    let start = Start::write(command, input)?;
    let mut program = Program::start(input, start)?;
    let pane = program.first_pane()?;
    let instance = &program.instance.clone();
    let the_pane = |field: &str| format!("{field}:{pane}");
    if let Some(name) = &input.soldier {
        let var = [format!("{SOLDIER}={name}")];
        let var = json!({ "match": the_pane("id"), "var": var });
        instance.call("set-user-vars", var)?;
    }
    let title = json!({ "match": the_pane("window_id"), "title": input.title });
    instance.call("set-tab-title", title)?;
    more_panes(instance, input, pane, &mut |start| program.keep(start))?;
    if let (Some(display), Some(before)) = (display, before) {
        let new = instance.windows()?.into_iter().next();
        let new = new.and_then(|window| u32::try_from(window.platform_window_id?).ok());
        // Some desktops leave the focus, and the user can go to a third window in
        // the meantime. Only the new window gives the focus back.
        let is_the_new_one = || Ok(display.active()? == new);
        if new.is_some() && ewmh::wait_for(is_the_new_one) == Ok(true) {
            let _ = display.activate(before);
        }
    }
    Ok((program.leave(), pane))
}

/// Open a tab at a place. kitty puts a tab only next to the active one, so the
/// tab at the place is active for a moment.
fn new_tab(input: &Open, session: &str) -> Answer<(Instance, u64)> {
    let (instance, _) = remote::of_the_id(session)?;
    let window = instance.window(session)?;
    let any = window.tabs.first().and_then(|tab| tab.windows.first());
    let any = any.ok_or("the window has no tab")?.id;
    let show = |place: usize| instance.act_on(&format!("goto_tab {}", place + 1), any);
    let position = input.position.and_then(|place| usize::try_from(place).ok());
    let position = position.filter(|place| *place < window.tabs.len());
    let active = window.tabs.iter().position(|tab| tab.is_active);
    let active = active.ok_or("the window has no active tab")?;
    if let Some(place) = position.filter(|place| *place != active) {
        show(place)?;
    }
    let location = if position.is_some() { "before" } else { "last" };
    let place = json!({
        "type": "tab",
        "match": format!("window_id:{any}"),
        "location": location,
    });
    let pane = first_pane(&instance, input, place);
    let mut done = Ok(());
    if let Ok(pane) = &pane
        && input.commands.len() > 1
    {
        // An action on a part of a tab works in the active one.
        done = show(position.unwrap_or(window.tabs.len()));
        done = done.and_then(|()| more_panes(&instance, input, *pane, &mut Start::leave));
    }
    // kitty keeps the active tab only in the window with the focus.
    let is_behind = pane.is_ok() && position.is_some_and(|place| place <= active);
    show(active + usize::from(is_behind))?;
    done?;
    Ok((instance, pane?))
}

/// Start the main program of a tab at this place.
fn first_pane(instance: &Instance, input: &Open, place: Value) -> Answer<u64> {
    let command = input.commands.first().ok_or("`commands` is empty")?;
    let mut launch = place;
    launch["tab_title"] = json!(input.title);
    let soldier = input.soldier.iter();
    let soldier = soldier.map(|name| format!("{SOLDIER}={name}"));
    launch["var"] = soldier.collect();
    start_in(instance, input, command, launch, &mut Start::leave)
}

/// Start each other program beside the main one, which stays the active one.
fn more_panes(
    instance: &Instance,
    input: &Open,
    first: u64,
    keep: &mut impl FnMut(Start),
) -> Answer<()> {
    let more = input.commands.get(1..).unwrap_or_default();
    for command in more {
        let place = json!({
            "type": "window",
            "match": format!("window_id:{first}"),
            "location": "last",
        });
        start_in(instance, input, command, place, keep)?;
    }
    if more.is_empty() {
        Ok(())
    } else {
        instance.act_on("first_window", first)
    }
}

/// Start a program at this place. Its tab can come also after an error, so `keep` gets the
/// start before kitty does.
fn start_in(
    instance: &Instance,
    input: &Open,
    command: &[String],
    mut launch: Value,
    keep: &mut impl FnMut(Start),
) -> Answer<u64> {
    let start = Start::write(command, input)?;
    launch["args"] = json!(start.command);
    launch["cwd"] = json!(input.dir);
    launch["keep_focus"] = json!(true);
    keep(start);
    instance.launch(launch)
}

pub fn focus(input: &Place) -> Answer<()> {
    let (instance, tab) = tab(&input.session, &input.tab)?;
    let pane = tab.windows.iter().find(|pane| pane.is_active);
    let pane = pane
        .or_else(|| tab.windows.first())
        .ok_or("the tab is empty")?;
    let the_pane = json!({ "match": format!("id:{}", pane.id) });
    instance.call("focus-window", the_pane).map(drop)
}

/// Close the part of a tab where a process runs, or the whole tab.
pub fn close(input: &Closing) -> Answer<()> {
    let (instance, command, id) = if let Some(pid) = input.pid {
        let (instance, pane) = pane(&Look {
            session: input.session.clone(),
            tab: input.tab.clone(),
            pid,
        })?;
        (instance, "close-window", pane.id)
    } else {
        let (instance, tab) = tab(&input.session, &input.tab)?;
        (instance, "close-tab", tab.id)
    };
    let the_one = json!({ "match": format!("id:{id}") });
    let closed = instance.call(command, the_one).map(drop);
    // The program ends with its last window, possibly before its answer.
    closed.or_else(|why| if instance.is_gone() { Ok(()) } else { Err(why) })
}

pub fn screen(input: &Look) -> Answer<Screen> {
    let (instance, pane) = pane(input)?;
    let the_pane = json!({ "match": format!("id:{}", pane.id), "extent": "screen" });
    let text = instance.call("get-text", the_pane)?;
    let text = text.as_str().ok_or("kitty gave no text")?.to_owned();
    Ok(Screen { text })
}

fn tab(session: &str, id: &str) -> Answer<(Instance, remote::Tab)> {
    let (instance, _) = remote::of_the_id(session)?;
    // The user can move a tab to another window of the same instance.
    let tabs = instance.windows()?.into_iter().flat_map(|one| one.tabs);
    let tab = tabs.into_iter().find(|tab| instance.id_of(tab.id) == id);
    let tab = tab.ok_or_else(|| format!("kitty has no tab `{id}`"))?;
    Ok((instance, tab))
}

fn pane(at: &Look) -> Answer<(Instance, Pane)> {
    let (instance, tab) = tab(&at.session, &at.tab)?;
    let processes = Processes::look();
    let runs_here = |pane: &Pane| {
        processes
            .below(pane.pid)
            .iter()
            .any(|one| one.pid == at.pid)
    };
    let pane = tab.windows.into_iter().find(runs_here);
    let pane = pane.ok_or_else(|| {
        if processes.has_a_gap() {
            format!("the look for the process {} in the tab failed", at.pid)
        } else {
            format!("the process {} does not run in the tab", at.pid)
        }
    })?;
    Ok((instance, pane))
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES places:any-terminal-works
    #[test]
    fn a_list_with_a_failed_look_is_not_complete() {
        let found = |is_complete| Found {
            all: Vec::new(),
            is_complete,
        };
        let whole = Processes::default();
        assert!(sessions_of(&found(true), &whole).complete);
        assert!(!sessions_of(&found(false), &whole).complete);
        assert!(!sessions_of(&found(true), &whole.with_a_gap(7)).complete);
    }
}
