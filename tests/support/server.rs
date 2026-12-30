//! The place where every fake program reports, in the process of the test.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;

use serde_json::Value;

use super::protocol::{AgentState, Answer, Doing, Hello, Order, Plan, Role, ToFake, ToWorld};
use super::wait::SOON;

/// A fake program that started, and the way to it.
#[derive(Clone)]
pub struct Fake {
    pub hello: Arc<Hello>,
    stream: Arc<Mutex<UnixStream>>,
    pub(super) shared: Arc<Mutex<Shared>>,
}

#[derive(Default)]
pub struct Shared {
    pub agent: Option<AgentState>,
    pub notified: u32,
    pub gone: bool,
    /// What a program that only asks sent on its stdin.
    pub stdin: Option<String>,
    waiting: BTreeMap<u64, mpsc::Sender<Value>>,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

impl Fake {
    pub(super) fn shared(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    /// Whether the program still has its connection.
    #[must_use]
    pub fn runs(&self) -> bool {
        !self.shared().gone
    }

    /// Give an order, and get the way to its result.
    #[track_caller]
    pub(super) fn send(&self, order: Order) -> mpsc::Receiver<Value> {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        // Look before the write: an order to end can be done right after it.
        let mut shared = self.shared();
        let runs = !shared.gone;
        shared.waiting.insert(id, sender);
        drop(shared);
        assert!(
            runs && write(&self.stream, &ToFake::Do { id, order }).is_ok(),
            "`{}` ended before this order",
            self.hello.argv.join(" ")
        );
        receiver
    }

    /// Give an order, and wait until it is done.
    #[track_caller]
    pub(super) fn order(&self, order: Order) -> Value {
        let what = format!("{order:?}");
        self.send(order).recv_timeout(SOON).unwrap_or_else(|_| {
            panic!(
                "`{}` did not do this in time: {what}",
                self.hello.argv.join(" ")
            )
        })
    }
}

type Answers = dyn Fn(&Hello, &str) -> Answer + Send + Sync;

/// Every fake program that started since the start of the test.
#[derive(Default)]
pub struct Registry {
    fakes: Mutex<Vec<Fake>>,
    plans: Mutex<BTreeMap<String, Plan>>,
    answers: Mutex<BTreeMap<String, Arc<Answers>>>,
}

impl Registry {
    pub(super) fn listen(root: &Path) -> std::io::Result<Arc<Self>> {
        let registry = Arc::new(Self::default());
        let listener = UnixListener::bind(root.join("world.sock"))?;
        let accepting = Arc::clone(&registry);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let registry = Arc::clone(&accepting);
                // A program that ends in the middle of a line needs no answer.
                thread::spawn(move || registry.serve(stream).ok());
            }
        });
        Ok(registry)
    }

    fn serve(&self, stream: UnixStream) -> std::io::Result<()> {
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let Some(first) = lines.next() else {
            return Ok(());
        };
        let ToWorld::Hello(hello) = serde_json::from_str(&first?)? else {
            return Err(std::io::Error::other("the first line is no hello"));
        };
        let plan = lock(&self.plans)
            .get(&hello.name)
            .cloned()
            .unwrap_or_default();
        let fake = Fake {
            hello: Arc::new(*hello),
            stream: Arc::new(Mutex::new(stream)),
            shared: Arc::default(),
        };
        // A test can give an order as soon as the program is in the list. The order
        // waits for the stream, so it never comes before the welcome.
        let mut stream = lock(&fake.stream);
        lock(&self.fakes).push(fake.clone());
        // A program that ended already leaves its line in the list.
        let _ = write_to(&mut stream, &ToFake::Welcome(plan));
        drop(stream);
        for line in lines {
            let Ok(line) = line else { break };
            match serde_json::from_str(&line)? {
                ToWorld::Hello(_) => break,
                ToWorld::Call { stdin } => {
                    // A test can read it while it holds the answer back.
                    fake.shared().stdin = Some(stdin.clone());
                    let answers = lock(&self.answers).get(&fake.hello.name).cloned();
                    let answer = answers.map_or_else(
                        || Answer {
                            code: 1,
                            stdout: String::new(),
                            stderr: format!("{}: the test knows no answer\n", fake.hello.name),
                        },
                        |answers| answers(&fake.hello, &stdin),
                    );
                    write(&fake.stream, &ToFake::Answer(answer))?;
                }
                ToWorld::Agent(state) => fake.shared().agent = Some(state),
                ToWorld::Notified => fake.shared().notified += 1,
                ToWorld::Done { id, result } => {
                    let waiting = fake.shared().waiting.remove(&id);
                    if let Some(waiting) = waiting {
                        // The test can have stopped to wait.
                        let _ = waiting.send(result);
                    }
                }
            }
        }
        let mut shared = fake.shared();
        shared.gone = true;
        shared.waiting.clear();
        drop(shared);
        Ok(())
    }

    /// Whether the test saw the end of each program that started.
    pub(super) fn none_runs(&self) -> bool {
        !lock(&self.fakes).iter().any(Fake::runs)
    }

    /// The programs that started with this role, from the oldest to the newest.
    pub(super) fn all(&self, role: Role) -> Vec<Fake> {
        lock(&self.fakes)
            .iter()
            .filter(|fake| fake.hello.role == role)
            .cloned()
            .collect()
    }

    pub(super) fn answer_with(
        &self,
        name: &str,
        answers: impl Fn(&Hello, &str) -> Answer + Send + Sync + 'static,
    ) {
        lock(&self.answers).insert(name.to_owned(), Arc::new(answers));
    }

    pub(super) fn plan(&self, name: &str, change: impl FnOnce(&mut Plan)) {
        change(lock(&self.plans).entry(name.to_owned()).or_default());
    }

    /// The agent that runs a conversation now.
    pub(super) fn agent_with(&self, conversation: &str) -> Option<Fake> {
        self.all(Role::Agent).into_iter().rev().find(|fake| {
            let shared = fake.shared();
            !shared.gone
                && shared.agent.as_ref().is_some_and(|state| {
                    state.conversation == conversation && state.doing != Doing::Starting
                })
        })
    }
}

fn write(stream: &Mutex<UnixStream>, message: &ToFake) -> std::io::Result<()> {
    write_to(&mut lock(stream), message)
}

fn write_to(stream: &mut UnixStream, message: &ToFake) -> std::io::Result<()> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
