//! The windows and the desktops of an X display, through the messages of EWMH.

use std::thread;
use std::time::{Duration, Instant};

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask};
use x11rb::rust_connection::RustConnection;

/// How long the window manager can take for one message.
const LIMIT: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(20);

/// The desktop number of a window on every desktop.
const EVERY: u32 = u32::MAX;

/// The source of a message is a program that acts for the user, such as a pager.
const FOR_THE_USER: u32 = 2;

type Answer<T> = Result<T, String>;

pub struct Display {
    connection: RustConnection,
    root: u32,
}

fn text(error: impl std::fmt::Display) -> String {
    format!("the X display gave an error: {error}")
}

impl Display {
    /// The display that `DISPLAY` names.
    pub fn connect() -> Answer<Self> {
        let (connection, screen) = RustConnection::connect(None)
            .map_err(|error| format!("the X display cannot be reached: {error}"))?;
        let root = connection.setup().roots.get(screen);
        let root = root.ok_or("the X display has no screen")?.root;
        Ok(Self { connection, root })
    }

    fn atom(&self, name: &str) -> Answer<Atom> {
        let asked = self.connection.intern_atom(false, name.as_bytes());
        Ok(asked.map_err(text)?.reply().map_err(text)?.atom)
    }

    /// A property in units of 32 bits, or nothing where the window has none.
    fn numbers(&self, window: u32, name: &str) -> Answer<Vec<u32>> {
        let reply = self.property(window, name)?;
        Ok(reply.value32().into_iter().flatten().collect())
    }

    fn property(
        &self,
        window: u32,
        name: &str,
    ) -> Answer<x11rb::protocol::xproto::GetPropertyReply> {
        let name = self.atom(name)?;
        let asked =
            self.connection
                .get_property(false, window, name, AtomEnum::ANY, 0, u32::MAX / 4);
        asked.map_err(text)?.reply().map_err(text)
    }

    fn must_know(&self, name: &str) -> Answer<()> {
        let own = self.atom(name)?;
        if self.numbers(self.root, "_NET_SUPPORTED")?.contains(&own) {
            Ok(())
        } else {
            Err(format!("the window manager does not support `{name}`"))
        }
    }

    pub fn must_tell_the_desktops_of_windows(&self) -> Answer<()> {
        self.must_know("_NET_WM_DESKTOP")
    }

    /// The names of the desktops. One without a name has its number, from 1.
    pub fn desktops(&self) -> Answer<Vec<String>> {
        let names = self.property(self.root, "_NET_DESKTOP_NAMES")?.value;
        let count = self.numbers(self.root, "_NET_NUMBER_OF_DESKTOPS")?;
        let count = count.first().ok_or("the window manager has no desktops")?;
        Ok(names_of(&names, usize::try_from(*count).unwrap_or(0)))
    }

    /// Each window from the oldest to the newest, with the number of its desktop.
    pub fn windows(&self) -> Answer<Vec<(u32, Option<usize>)>> {
        let mut all = Vec::new();
        for window in self.numbers(self.root, "_NET_CLIENT_LIST")? {
            // A window can close during the look.
            let Ok(desktop) = self.desktop_of(window) else {
                continue;
            };
            all.push((window, desktop));
        }
        Ok(all)
    }

    fn desktop_of(&self, window: u32) -> Answer<Option<usize>> {
        let desktop = self.numbers(window, "_NET_WM_DESKTOP")?;
        let desktop = desktop.first().filter(|desktop| **desktop != EVERY);
        Ok(desktop.and_then(|desktop| usize::try_from(*desktop).ok()))
    }

    /// Move a window to a desktop, counted from 0.
    pub fn place(&self, window: u32, desktop: usize) -> Answer<()> {
        self.must_exist(window)?;
        self.must_know("_NET_WM_DESKTOP")?;
        let number = u32::try_from(desktop).map_err(text)?;
        self.send(window, "_NET_WM_DESKTOP", [number, FOR_THE_USER, 0, 0, 0])?;
        let is_there = || Ok(self.desktop_of(window)? == Some(desktop));
        if wait_for(is_there)? {
            Ok(())
        } else {
            Err("the window manager did not move the window".to_owned())
        }
    }

    /// The window that has the focus.
    pub fn active(&self) -> Answer<Option<u32>> {
        let active = self.numbers(self.root, "_NET_ACTIVE_WINDOW")?;
        Ok(active.first().copied().filter(|window| *window != 0))
    }

    /// Show a window with its desktop, and give it the focus.
    pub fn activate(&self, window: u32) -> Answer<()> {
        self.must_exist(window)?;
        self.must_know("_NET_ACTIVE_WINDOW")?;
        self.send(window, "_NET_ACTIVE_WINDOW", [FOR_THE_USER, 0, 0, 0, 0])?;
        if wait_for(|| Ok(self.active()? == Some(window)))? {
            Ok(())
        } else {
            Err("the window manager did not show the window".to_owned())
        }
    }

    fn must_exist(&self, window: u32) -> Answer<()> {
        if self
            .numbers(self.root, "_NET_CLIENT_LIST")?
            .contains(&window)
        {
            Ok(())
        } else {
            Err(format!("the desktop has no window `{window}`"))
        }
    }

    fn send(&self, window: u32, name: &str, data: [u32; 5]) -> Answer<()> {
        let message = ClientMessageEvent::new(32, window, self.atom(name)?, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let sent = self.connection.send_event(false, self.root, mask, message);
        sent.map_err(text)?.check().map_err(text)
    }
}

/// Whether this becomes true in time.
pub fn wait_for(is_true: impl Fn() -> Answer<bool>) -> Answer<bool> {
    let start = Instant::now();
    loop {
        if is_true()? {
            return Ok(true);
        }
        if start.elapsed() > LIMIT {
            return Ok(false);
        }
        thread::sleep(PAUSE);
    }
}

/// The names in a property, where each one ends with a NUL character.
fn names_of(property: &[u8], count: usize) -> Vec<String> {
    let mut names = property.split(|byte| *byte == 0);
    let name = |number: usize| {
        let own = names.next().filter(|name| !name.is_empty());
        own.map_or_else(
            || number.to_string(),
            |name| String::from_utf8_lossy(name).into_owned(),
        )
    };
    (1..=count).map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_without_a_name_has_its_number() {
        assert_eq!(names_of(b"web\0\0mail\0", 4), ["web", "2", "mail", "4"]);
        assert_eq!(names_of(b"web\0mail\0", 1), ["web"]);
        assert_eq!(names_of(b"", 2), ["1", "2"]);
    }
}
