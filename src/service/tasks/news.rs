//! The message to the owner of a task file about a task that waited for a question.

use std::collections::BTreeMap;

use super::{Files, decision};
use crate::adapters::state::StateError;
use crate::config::place;
use crate::domain::message::Form;
use crate::domain::party::{Party, PartyId};
use crate::domain::question::Question;
use crate::domain::soldier::SoldierId;
use crate::domain::task::ready::Tasks;
use crate::protocol::FileProblem;
use crate::service::Service;
use crate::service::messages::Messages;
use crate::service::people::People;

/// Tell each owner once about a task that waited for a question and is ready now. A
/// message that fails stays owed, and the next look tries it again.
pub fn tell_the_owners(service: &Service) {
    let mut owed: BTreeMap<(SoldierId, String), Vec<Question>> = BTreeMap::new();
    for question in service.questions.all().values() {
        if let Some(task) = question.task.as_ref().filter(|task| task.is_owed) {
            let key = (task.owner.clone(), task.id.clone());
            owed.entry(key).or_default().push(question.clone());
        }
    }
    for ((owner, task), questions) in owed {
        if let Err(error) = tell(service, &owner, &task, questions) {
            tracing::error!("nobody heard yet that the task `{task}` is ready: {error}");
        }
    }
}

/// The questions whose owner still has to hear that this task is ready.
pub fn owed(service: &Service, owner: &SoldierId, id: &str) -> Vec<Question> {
    let all = service.questions.all();
    let own = all.values().filter(|question| {
        let mut task = question.task.iter();
        task.any(|task| task.is_owed && task.owner == *owner && task.id == id)
    });
    own.cloned().collect()
}

/// The same questions, with nothing to tell any more.
pub fn settled(mut questions: Vec<Question>) -> Vec<Question> {
    let tasks = questions.iter_mut().filter_map(|one| one.task.as_mut());
    tasks.for_each(|task| task.is_owed = false);
    questions
}

fn tell(
    service: &Service,
    owner: &SoldierId,
    id: &str,
    questions: Vec<Question>,
) -> Result<(), StateError> {
    // With a problem in the file, nobody knows whether the task is ready.
    let right = match Files::of(service, owner).look().file {
        Ok(right) => right,
        Err(faulty) => {
            if let Some(FileProblem { file, line, text }) = faulty.problems.first() {
                let place = place(file, *line);
                tracing::error!("nobody knows if the task `{id}` is ready: {place}: {text}");
            }
            return Ok(());
        }
    };
    let decision = |id: &str| decision(service, id);
    let tasks = Tasks {
        file: &right.saved.file,
        decision: &decision,
    };
    let task = right.saved.file.task(id).filter(|task| task.is_open());
    let is_ready = task.is_some_and(|task| tasks.is_ready(task));
    // A task that is closed or gone starts never, so nobody has to hear of it.
    if task.is_some() && !is_ready {
        return Ok(());
    }
    let people = People::look(service)?;
    let owner = people.soldier(&PartyId::Soldier(owner.clone()));
    let mut changes = Vec::new();
    let told = settled(questions);
    for question in &told {
        changes.extend(service.questions.change(question.number, question)?);
    }
    match owner.filter(|_| is_ready) {
        Some(owner) => {
            let ids: Vec<String> = told.iter().map(|one| format!("`{}`", one.id())).collect();
            let text = format!(
                "info: the task `{id}` is ready now. It waited for {}.",
                ids.join(" and ")
            );
            let to = crate::service::people::of_a_soldier(owner);
            let message = Messages::draw_up(Party::program(), to, Form::Message, text);
            service
                .messages
                .send_with(&service.soldiers, message, changes)?;
        }
        None => service.soldiers.commit(&changes)?,
    }
    for question in told {
        service.questions.set(question.number, question);
    }
    Ok(())
}
