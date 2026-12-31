//! The files of the items, and the versions that wait for their place in the
//! history.
//!
//! The file and its version are one change of the state. git works after that, so no
//! caller waits for it, and a crash leaves the version to the next start.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::time::sleep;

use super::Service;
use super::records::Records;
use super::soldiers::Soldiers;
use crate::adapters::history::{History, Version, git};
use crate::adapters::state::{Change, StateError};
use crate::protocol::{Exit, Failure};

pub const FOLDER: &str = "items";

/// The pause after a git that failed.
const AFTER_A_FAILURE: Duration = Duration::from_secs(30);

/// One version of the file of an item.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewVersion {
    /// The id of the item.
    pub id: String,
    /// The text of the file, or `None` where the file goes away.
    pub content: Option<String>,
    /// The name of who changed it.
    pub by: String,
    pub at: String,
    pub what: String,
}

pub struct Items {
    versions: Records<NewVersion>,
    wake: Notify,
}

/// A version whose change is not made yet.
pub struct Drawn {
    number: u64,
    version: NewVersion,
    pub changes: Vec<Change>,
}

impl Items {
    pub fn load(soldiers: &Soldiers) -> Result<Self, StateError> {
        Ok(Self {
            versions: Records::load(soldiers, "item-versions")?,
            wake: Notify::new(),
        })
    }

    /// The change that writes the file of an item, or removes it.
    pub fn draw_up(&self, version: NewVersion) -> Result<Drawn, StateError> {
        let number = self.versions.new_number();
        let file = Path::new(FOLDER).join(format!("{}.md", version.id));
        let mut changes = vec![match version.content.clone() {
            Some(content) => Change::Write(file, content.into()),
            None => Change::Remove(file),
        }];
        changes.extend(self.versions.change(number, &version)?);
        Ok(Drawn {
            number,
            version,
            changes,
        })
    }

    /// Take a version whose change was made.
    pub fn take(&self, drawn: Drawn) {
        self.versions.set(drawn.number, drawn.version);
        self.wake.notify_one();
    }
}

/// The history needs git.
pub fn must_have_git(what: &str) -> Result<(), Failure> {
    let why = "the program `git` is missing, and it keeps the history of the items";
    let missing = || Failure::new(Exit::Failed, "program/missing-tool", what, why);
    let git = git().map(drop);
    git.ok_or_else(|| missing().next("Install `git`, and put it on the `PATH` of the service."))
}

/// Put each version into the history, in the order of the changes.
pub async fn keep_the_history(service: Rc<Service>) {
    let history = History::new(service.folders.state.join(FOLDER));
    let versions = &service.items.versions;
    loop {
        let first = {
            let all = versions.all();
            let first = all.first_key_value();
            first.map(|(number, version)| (*number, version.clone()))
        };
        let Some((number, version)) = first else {
            service.items.wake.notified().await;
            continue;
        };
        let file = format!("{}.md", version.id);
        let new = Version {
            file: &file,
            content: version.content.as_deref(),
            by: &version.by,
            at: &version.at,
            what: &version.what,
        };
        let kept = history.keep(&new).await.map_err(|error| error.to_string());
        let removed = kept.and_then(|()| {
            let removed = versions.remove(&service.soldiers, number);
            removed.map_err(|error| error.to_string())
        });
        if let Err(why) = removed {
            tracing::error!("the history of `{}` waits: {why}", version.id);
            sleep(AFTER_A_FAILURE).await;
        }
    }
}
