//! The records of the sessions in the state, and the socket of each one.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::sleep;

use super::records::{counter, write};
use super::waits::{Holder, Numbered};
use super::{Caller, Connection};
use crate::adapters::folders::session_socket;
use crate::adapters::patience::Patience;
use crate::adapters::state::{Change, State, StateError};
use crate::adapters::{files, socket};
use crate::config::nearest;
use crate::domain::id::number_in_the_record;
use crate::domain::item::Item;
use crate::domain::name::{NoName, SessionName};
use crate::domain::session::{Session, SessionId};
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure};

/// The folder of the state with one folder for each session.
pub const FOLDER: &str = "sessions";

/// The pause after a caller that could not connect.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Every session. No method waits, so each one sees and leaves whole records.
pub struct Sessions {
    state: RefCell<State>,
    /// The folder of the sockets.
    runtime: PathBuf,
    sender: mpsc::Sender<Connection>,
    listeners: RefCell<BTreeMap<SessionId, AbortHandle>>,
    /// Tells each change to who waits for one.
    changes: watch::Sender<()>,
}

impl Sessions {
    pub fn new(state: State, runtime: &Path, sender: mpsc::Sender<Connection>) -> Self {
        Self {
            state: RefCell::new(state),
            runtime: runtime.to_owned(),
            sender,
            listeners: RefCell::default(),
            changes: watch::Sender::default(),
        }
    }

    /// Every session, from the oldest to the newest. A record that cannot be read
    /// stops only its own session.
    pub fn all(&self) -> Result<Vec<Session>, StateError> {
        let mut state = self.state.borrow_mut();
        let mut all = Vec::new();
        for id in state.names_in(Path::new(FOLDER))? {
            let file = file_of(&SessionId(id));
            // The names came from a state that works, so an error belongs to the file.
            let session = state.read(&file).map_err(|error| error.to_string());
            let session = session.and_then(|text| {
                let session = text.map(|text| serde_json::from_slice(&text)).transpose();
                session.map_err(|error| format!("`{}` is damaged: {error}", file.display()))
            });
            match session {
                Ok(session) => all.extend(session),
                Err(why) => tracing::error!("{why}"),
            }
        }
        Ok(all)
    }

    /// A value in a file of the state, or `None` where no file is.
    pub fn read<T: DeserializeOwned>(&self, file: &str) -> Result<Option<T>, StateError> {
        let file = Path::new(file);
        let text = self.state.borrow_mut().read(file)?;
        let value = text.map(|text| serde_json::from_slice(&text)).transpose();
        value.map_err(|error| StateError::Damaged(file.to_owned(), error))
    }

    /// The last number of a folder of the state, or `None` where no record is.
    pub fn last_number(&self, folder: &str) -> Result<Option<u64>, StateError> {
        let file = PathBuf::from(counter(folder));
        let text = self.state.borrow_mut().read(&file)?;
        let number = text.map(|text| number_in_the_record(&text).ok_or(file));
        number.transpose().map_err(StateError::NoNumber)
    }

    /// Give a number to the first wait or unsent text of a session that has none.
    pub fn number_one(&self, number: u64) -> Result<Option<Numbered>, StateError> {
        for mut session in self.all()? {
            let (name, agent) = (session.name.to_string(), session.agent.clone());
            let item = if let Some(wait) = session.wait.as_mut().filter(|one| one.number.is_none())
            {
                wait.number = Some(number);
                Item::stuck(&name, &agent, wait)
            } else {
                let draft = session.draft.as_mut();
                draft.filter(|one| one.number.is_none()).and_then(|draft| {
                    draft.number = Some(number);
                    Item::draft(&name, draft)
                })
            };
            if let Some(item) = item {
                let changes = vec![Self::change_of(&session)?];
                return Ok(Some(Numbered {
                    item,
                    holder: Holder::Session,
                    changes,
                }));
            }
        }
        Ok(None)
    }

    /// The text of a file of the state, with the time of its last change.
    pub fn text(
        &self,
        file: &str,
        limit: u64,
    ) -> Result<Option<(Vec<u8>, SystemTime)>, StateError> {
        let mut state = self.state.borrow_mut();
        state.read_with_its_time(Path::new(file), limit)
    }

    /// Whether the socket of a session is open.
    pub fn is_open(&self, session: &Session) -> bool {
        self.listeners.borrow().contains_key(&session.id)
    }

    pub fn write(&self, file: &str, value: &impl Serialize) -> Result<(), StateError> {
        self.commit(&[write(file.into(), value)?])
    }

    /// The names in a folder of the state.
    pub fn names_in(&self, folder: &str) -> Result<Vec<String>, StateError> {
        self.state.borrow_mut().names_in(Path::new(folder))
    }

    /// Give a file that nobody can read another name, and tell that name.
    pub fn keep_aside(&self, file: &str) -> Result<Option<PathBuf>, StateError> {
        self.state.borrow_mut().keep_aside(Path::new(file))
    }

    /// Make all of these changes, or none of them.
    pub fn commit(&self, changes: &[Change]) -> Result<(), StateError> {
        let done = self.state.borrow_mut().commit(changes);
        self.tell_a_change();
        done
    }

    /// Each change from now on. A look at the state after it sees the change.
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    /// Tell a change that no file of the state holds.
    pub fn tell_a_change(&self) {
        self.changes.send_replace(());
    }

    /// One session as it is now.
    pub fn one(&self, id: &SessionId) -> Result<Option<Session>, StateError> {
        self.read(&file_of(id).display().to_string())
    }

    fn save(&self, session: &Session) -> Result<(), StateError> {
        self.commit(&[Self::change_of(session)?])
    }

    /// The change that writes the record of a session.
    pub fn change_of(session: &Session) -> Result<Change, StateError> {
        write(file_of(&session.id), session)
    }

    /// Change the record as it is now, where the session still exists.
    pub fn change(&self, id: &SessionId, change: impl FnOnce(&mut Session)) -> Result<(), Failure> {
        let not_kept = |error: StateError| failed("The change was not kept.", &error);
        let mut all = self.all().map_err(not_kept)?.into_iter();
        let Some(old) = all.find(|session| session.id == *id) else {
            return Ok(());
        };
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return Ok(());
        }
        self.save(&new).map_err(not_kept)
    }

    /// Forget a session that never ran.
    pub fn remove(&self, session: &Session) -> Result<(), StateError> {
        if let Some(listener) = self.listeners.borrow_mut().remove(&session.id) {
            listener.abort();
        }
        let socket = self.socket_of(session);
        let folder = socket.parent().unwrap_or(&socket);
        if let Err(error) = files::remove_folder(folder) {
            tracing::warn!("`{}` stays: {error}", folder.display());
        }
        self.commit(&[Change::Remove(file_of(&session.id))])
    }

    /// An id that no session has, greater than each other one.
    pub fn new_id(sessions: &[Session]) -> SessionId {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |time| u64::try_from(time.as_millis()).unwrap_or(0));
        let last = sessions.iter().map(|session| &session.id.0).max();
        let last = last.and_then(|last| u64::from_str_radix(last, 16).ok());
        let number = last.map_or(now, |last| now.max(last + 1));
        SessionId(format!("{number:016x}"))
    }

    pub fn socket_of(&self, session: &Session) -> PathBuf {
        session_socket(&self.runtime, session.name.as_str())
    }

    /// Open the socket of a session. Who connects there is that session.
    pub fn listen(&self, session: &Session) -> std::io::Result<()> {
        let listener = socket::listen_for_a_session(&self.socket_of(session))?;
        let (id, sender) = (session.id.clone(), self.sender.clone());
        let work = async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let caller = Caller::Session(id.clone());
                        if sender.send((caller, stream)).await.is_err() {
                            // The service stops.
                            return;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("a session did not connect: {error}");
                        sleep(AFTER_A_FAILURE).await;
                    }
                }
            }
        };
        let handle = spawn_local(work).abort_handle();
        self.listeners
            .borrow_mut()
            .insert(session.id.clone(), handle);
        Ok(())
    }

    /// Open the socket of each session, after a start of the service.
    pub fn listen_for_each(&self, patience: Patience) {
        let all = self.all().unwrap_or_else(|error| {
            tracing::error!("{error}");
            Vec::new()
        });
        for session in all {
            if let Err(error) = patience.with(|| self.listen(&session), socket::is_in_use) {
                tracing::error!("the socket of `{}` does not open: {error}", session.name);
            }
        }
    }
}

fn file_of(id: &SessionId) -> PathBuf {
    folder_of(id).join("session.json")
}

/// The folder of the state with the files of one session.
pub fn folder_of(id: &SessionId) -> PathBuf {
    Path::new(FOLDER).join(&id.0)
}

/// The failure of an action that the state did not take.
pub fn failed(what: &str, error: &StateError) -> Failure {
    Failure::new(Exit::Failed, "service/state", what, error.to_string())
        .next("Make sure that this user can read and write there, and that the disk has space.")
}

/// The failure of a name that no session has.
pub fn unknown(name: &str, names: &[String], what: &str) -> Failure {
    if let Err(error @ NoName::Form(_)) = SessionName::parse(name) {
        let why = format!("`{}` is no name of a session: {error}", visible(name));
        return Failure::new(Exit::WrongUse, "sessions/name", what, why)
            .next("Run `agents-army list`, which shows each session.");
    }
    let why = format!("no session has the name `{}`", visible(name));
    let failure = Failure::new(Exit::Failed, "sessions/unknown", what, why);
    failure.next(nearest(names, name).map_or_else(
        || "Run `agents-army list`, which shows each session.".to_owned(),
        |near| format!("Use `{near}`, if you mean that session."),
    ))
}
