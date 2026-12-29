//! `task list`, `task ready`, and `task validate`.

use super::client;
use crate::cli::tasks::TaskCommand;
use crate::domain::task::ready::Filter;
use crate::protocol::{Exit, Failure, FileProblem, Reply, Request, TaskView};
use crate::ui;

const NOT_SHOWN: &str = "The tasks were not shown.";
const NOT_CHECKED: &str = "The task file was not checked.";

pub fn run(command: TaskCommand) -> Result<Exit, Failure> {
    match command {
        TaskCommand::List {
            statuses,
            track,
            domain,
            owner,
            json,
        } => {
            let filter = Filter {
                statuses,
                track,
                domain,
            };
            match ask(owner.owner, TaskView::List(filter), NOT_SHOWN)? {
                Reply::Tasks(tasks) => ui::tasks::list(&tasks, json)?,
                reply => return Err(no_tasks(reply)),
            }
            Ok(Exit::Done)
        }
        TaskCommand::Ready { owner, json } => {
            match ask(owner.owner, TaskView::Ready, NOT_SHOWN)? {
                Reply::Ready(ready) => ui::tasks::ready(&ready, json)?,
                reply => return Err(no_tasks(reply)),
            }
            Ok(Exit::Done)
        }
        TaskCommand::Validate { owner, json } => {
            let reply = ask(owner.owner, TaskView::Problems, NOT_CHECKED)?;
            let Reply::TaskProblems(problems) = reply else {
                return Err(client::wrong_answer(NOT_CHECKED));
            };
            ui::tasks::problems(&problems, json)?;
            Ok(if problems.is_empty() {
                Exit::Done
            } else {
                Exit::Failed
            })
        }
    }
}

fn ask(owner: Option<String>, view: TaskView, what: &str) -> Result<Reply, Failure> {
    let socket = client::socket_of_the_caller(what)?;
    client::call(&socket, &Request::Tasks { owner, view }, None, what)
}

/// Name each problem of a file whose tasks nobody can trust.
fn no_tasks(reply: Reply) -> Failure {
    let Reply::TaskProblems(problems) = reply else {
        return client::wrong_answer(NOT_SHOWN);
    };
    ui::tasks::warn_of(&problems);
    let file = problems.first().map_or("", |one: &FileProblem| &one.file);
    let count = match problems.len() {
        1 => "a problem".to_owned(),
        count => format!("{count} problems"),
    };
    let why = format!("the task file `{file}` holds {count}");
    Failure::new(Exit::Failed, "tasks/problem", NOT_SHOWN, why)
        .next("Correct each line in the file. `agents-army task validate` checks it again.")
}
