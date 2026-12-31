//! The records of the soldiers in the state, and the socket of each one.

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
use crate::adapters::folders::soldier_socket;
use crate::adapters::patience::Patience;
use crate::adapters::state::{Change, State, StateError};
use crate::adapters::{files, socket};
use crate::config::nearest;
use crate::domain::id::number_in_the_record;
use crate::domain::item::Item;
use crate::domain::name::{NoName, SoldierName};
use crate::domain::soldier::{Soldier, SoldierId};
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure};

/// The folder of the state with one folder for each soldier.
pub const FOLDER: &str = "soldiers";

/// The pause after a caller that could not connect.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Every soldier. No method waits, so each one sees and leaves whole records.
pub struct Soldiers {
    state: RefCell<State>,
    /// The folder of the sockets.
    runtime: PathBuf,
    sender: mpsc::Sender<Connection>,
    listeners: RefCell<BTreeMap<SoldierId, AbortHandle>>,
    /// Tells each change to who waits for one.
    changes: watch::Sender<()>,
}

impl Soldiers {
    pub fn new(state: State, runtime: &Path, sender: mpsc::Sender<Connection>) -> Self {
        Self {
            state: RefCell::new(state),
            runtime: runtime.to_owned(),
            sender,
            listeners: RefCell::default(),
            changes: watch::Sender::default(),
        }
    }

    /// Every soldier, from the oldest to the newest. A record that cannot be read
    /// stops only its own soldier.
    pub fn all(&self) -> Result<Vec<Soldier>, StateError> {
        let mut state = self.state.borrow_mut();
        let mut all = Vec::new();
        for id in state.names_in(Path::new(FOLDER))? {
            let file = file_of(&SoldierId(id));
            // The names came from a state that works, so an error belongs to the file.
            let soldier = state.read(&file).map_err(|error| error.to_string());
            let soldier = soldier.and_then(|text| {
                let soldier = text.map(|text| serde_json::from_slice(&text)).transpose();
                soldier.map_err(|error| format!("`{}` is damaged: {error}", file.display()))
            });
            match soldier {
                Ok(soldier) => all.extend(soldier),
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

    /// Give a number to the first wait of a soldier that has none.
    pub fn number_one(&self, number: u64) -> Result<Option<Numbered>, StateError> {
        for mut soldier in self.all()? {
            let (name, agent) = (soldier.name.to_string(), soldier.agent.clone());
            let wait = soldier.wait.as_mut();
            let item = wait.filter(|one| one.number.is_none()).and_then(|wait| {
                wait.number = Some(number);
                Item::stuck(&name, &agent, wait)
            });
            if let Some(item) = item {
                let changes = vec![Self::change_of(&soldier)?];
                return Ok(Some(Numbered {
                    item,
                    holder: Holder::Soldier,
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

    /// Whether the socket of a soldier is open.
    pub fn is_open(&self, soldier: &Soldier) -> bool {
        self.listeners.borrow().contains_key(&soldier.id)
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

    /// One soldier as it is now.
    pub fn one(&self, id: &SoldierId) -> Result<Option<Soldier>, StateError> {
        self.read(&file_of(id).display().to_string())
    }

    fn save(&self, soldier: &Soldier) -> Result<(), StateError> {
        self.commit(&[Self::change_of(soldier)?])
    }

    /// The change that writes the record of a soldier.
    pub fn change_of(soldier: &Soldier) -> Result<Change, StateError> {
        write(file_of(&soldier.id), soldier)
    }

    /// Change the record as it is now, where the soldier still exists.
    pub fn change(&self, id: &SoldierId, change: impl FnOnce(&mut Soldier)) -> Result<(), Failure> {
        let not_kept = |error: StateError| failed("The change was not kept.", &error);
        let mut all = self.all().map_err(not_kept)?.into_iter();
        let Some(old) = all.find(|soldier| soldier.id == *id) else {
            return Ok(());
        };
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return Ok(());
        }
        self.save(&new).map_err(not_kept)
    }

    /// Forget a soldier that never ran.
    pub fn remove(&self, soldier: &Soldier) -> Result<(), StateError> {
        if let Some(listener) = self.listeners.borrow_mut().remove(&soldier.id) {
            listener.abort();
        }
        let socket = self.socket_of(soldier);
        let folder = socket.parent().unwrap_or(&socket);
        if let Err(error) = files::remove_folder(folder) {
            tracing::warn!("`{}` stays: {error}", folder.display());
        }
        self.commit(&[Change::Remove(file_of(&soldier.id))])
    }

    /// An id that no soldier has, greater than each other one.
    pub fn new_id(soldiers: &[Soldier]) -> SoldierId {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |time| u64::try_from(time.as_millis()).unwrap_or(0));
        let last = soldiers.iter().map(|soldier| &soldier.id.0).max();
        let last = last.and_then(|last| u64::from_str_radix(last, 16).ok());
        let number = last.map_or(now, |last| now.max(last + 1));
        SoldierId(format!("{number:016x}"))
    }

    pub fn socket_of(&self, soldier: &Soldier) -> PathBuf {
        soldier_socket(&self.runtime, soldier.name.as_str())
    }

    /// Open the socket of a soldier. Who connects there is that soldier.
    pub fn listen(&self, soldier: &Soldier) -> std::io::Result<()> {
        let listener = socket::listen_for_a_soldier(&self.socket_of(soldier))?;
        let (id, sender) = (soldier.id.clone(), self.sender.clone());
        let work = async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let caller = Caller::Soldier(id.clone());
                        if sender.send((caller, stream)).await.is_err() {
                            // The service stops.
                            return;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("a soldier did not connect: {error}");
                        sleep(AFTER_A_FAILURE).await;
                    }
                }
            }
        };
        let handle = spawn_local(work).abort_handle();
        self.listeners
            .borrow_mut()
            .insert(soldier.id.clone(), handle);
        Ok(())
    }

    /// Open the socket of each soldier, after a start of the service.
    pub fn listen_for_each(&self, patience: Patience) {
        let all = self.all().unwrap_or_else(|error| {
            tracing::error!("{error}");
            Vec::new()
        });
        for soldier in all {
            if let Err(error) = patience.with(|| self.listen(&soldier), socket::is_in_use) {
                tracing::error!("the socket of `{}` does not open: {error}", soldier.name);
            }
        }
    }
}

fn file_of(id: &SoldierId) -> PathBuf {
    folder_of(id).join("soldier.json")
}

/// The folder of the state with the files of one soldier.
pub fn folder_of(id: &SoldierId) -> PathBuf {
    Path::new(FOLDER).join(&id.0)
}

/// The failure of an action that the state did not take.
pub fn failed(what: &str, error: &StateError) -> Failure {
    Failure::new(Exit::Failed, "service/state", what, error.to_string())
        .next("Make sure that this user can read and write there, and that the disk has space.")
}

/// The failure of a name that no soldier has.
pub fn unknown(name: &str, names: &[String], what: &str) -> Failure {
    if let Err(error @ NoName::Form(_)) = SoldierName::parse(name) {
        let why = format!("`{}` is no name of a soldier: {error}", visible(name));
        return Failure::new(Exit::WrongUse, "soldiers/name", what, why)
            .next("Run `agents-army list`, which shows each soldier.");
    }
    let why = format!("no soldier has the name `{}`", visible(name));
    let failure = Failure::new(Exit::Failed, "soldiers/unknown", what, why);
    failure.next(nearest(names, name).map_or_else(
        || "Run `agents-army list`, which shows each soldier.".to_owned(),
        |near| format!("Use `{near}`, if you mean that soldier."),
    ))
}
