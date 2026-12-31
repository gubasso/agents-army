//! The session bus of the user, with a server of desktop notifications.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use zbus::OwnedVariant;
use zbus::connection::Builder;
use zbus::object_server::ResponseDispatchNotifier;
use zbus::{Connection, block_on};

use super::wait::wait_for;

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

/// One notification on the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: u32,
    pub title: String,
    pub text: String,
    /// The key and the label of each button.
    pub buttons: Vec<(String, String)>,
    /// 0 is low, 1 is normal, and 2 is critical. A program that names none gets 1.
    pub urgency: u8,
    /// The milliseconds until it goes away. 0 is never, and -1 leaves it to the
    /// desktop.
    pub expire_timeout: i32,
}

#[derive(Default)]
struct State {
    shown: Vec<Notification>,
    /// The ids that their programs do not know yet.
    unanswered: Vec<u32>,
    next: u32,
}

struct Server(Arc<Mutex<State>>);

// The macro reads the name of each argument, also of one that nothing uses.
#[allow(clippy::needless_pass_by_value, unused_variables)]
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[expect(clippy::too_many_arguments, reason = "the desktop standard gives them")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
        #[zbus(connection)] connection: &Connection,
    ) -> ResponseDispatchNotifier<u32> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let id = if replaces_id == 0 {
            state.next += 1;
            state.next
        } else {
            replaces_id
        };
        state.shown.retain(|shown| shown.id != id);
        state.shown.push(Notification {
            id,
            title: summary.to_owned(),
            text: body.to_owned(),
            buttons: actions
                .as_chunks()
                .0
                .iter()
                .map(|[key, label]| (key.clone(), label.clone()))
                .collect(),
            urgency: hints
                .get("urgency")
                .and_then(|urgency| u8::try_from(urgency).ok())
                .unwrap_or(1),
            expire_timeout,
        });
        state.unanswered.push(id);
        drop(state);
        let state = Arc::clone(&self.0);
        ResponseDispatchNotifier::followed_by(id, connection, async move {
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            let place = state.unanswered.iter().position(|other| *other == id);
            place.map(|place| state.unanswered.swap_remove(place));
        })
    }

    #[zbus(name = "CloseNotification")]
    async fn close_notification(
        &self,
        id: u32,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shown
            .retain(|shown| shown.id != id);
        // 3: a call closed it.
        Self::notification_closed(&emitter, id, 3).await?;
        Ok(())
    }

    #[expect(clippy::unused_self, reason = "the interface wants a method")]
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".to_owned(),
            "actions".to_owned(),
            "persistence".to_owned(),
        ]
    }

    #[expect(clippy::unused_self, reason = "the interface wants a method")]
    fn get_server_information(&self) -> (String, String, String, String) {
        let word = |word: &str| word.to_owned();
        (word("roost"), word("tests"), word("1.0"), word("1.2"))
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

/// The notifications that the user sees.
pub struct Notifications {
    state: Arc<Mutex<State>>,
    connection: Connection,
    daemon: Child,
}

impl Notifications {
    /// Start a session bus of its own at a socket.
    pub(super) fn start(root: &Path) -> Self {
        let socket = root.join("bus");
        let configuration = root.join("bus.conf");
        let text = format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\"\n \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig>\n<type>soldier</type>\n<listen>unix:path={}</listen>\n\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy>\n</busconfig>\n",
            socket.display()
        );
        std::fs::write(&configuration, text).unwrap_or_else(|error| panic!("bus.conf: {error}"));
        let daemon = Command::new("dbus-daemon")
            .env_clear()
            .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
            .arg("--nofork")
            .arg(format!("--config-file={}", configuration.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("dbus-daemon: {error}"));
        let state = Arc::<Mutex<State>>::default();
        wait_for("session bus", || socket.exists().then_some(()));
        let address = format!("unix:path={}", socket.display());
        let connection = block_on(
            Builder::address(address.as_str())
                .serve_at(PATH, Server(Arc::clone(&state)))
                .name(NAME)
                .build(),
        )
        .unwrap_or_else(|error| panic!("the session bus: {error}"));
        Self {
            state,
            connection,
            daemon,
        }
    }

    /// Every notification on the desktop now.
    #[must_use]
    pub fn shown(&self) -> Vec<Notification> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shown
            .clone()
    }

    /// Wait until the program got the id of a notification.
    #[track_caller]
    fn wait_until_known(&self, id: u32) {
        wait_for("answer with the id of the notification", || {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            (!state.unanswered.contains(&id)).then_some(())
        });
    }

    /// The user closes a notification.
    #[track_caller]
    pub fn close(&self, id: u32) {
        self.wait_until_known(id);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.shown.retain(|shown| shown.id != id);
        drop(state);
        // 2: the user closed it.
        let words = (id, 2_u32);
        let signal =
            self.connection
                .emit_signal(None::<&str>, PATH, NAME, "NotificationClosed", &words);
        block_on(signal).unwrap_or_else(|error| panic!("NotificationClosed: {error}"));
    }

    /// The user presses a button of a notification. The program gets its id
    /// first.
    #[track_caller]
    pub fn press(&self, id: u32, key: &str) {
        self.wait_until_known(id);
        let words = (id, key);
        let signal = self
            .connection
            .emit_signal(None::<&str>, PATH, NAME, "ActionInvoked", &words);
        block_on(signal).unwrap_or_else(|error| panic!("ActionInvoked: {error}"));
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
