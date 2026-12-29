# Questions Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`questions:answer-goes-to-the-asker` — An answer goes only to the session that asked](#questionsanswer-goes-to-the-asker--an-answer-goes-only-to-the-session-that-asked)
  - [`questions:only-the-user-answers` — Only the user answers](#questionsonly-the-user-answers--only-the-user-answers)
  - [`questions:question-carries-its-context` — A question carries its context](#questionsquestion-carries-its-context--a-question-carries-its-context)
  - [`questions:session-corrects-its-question` — A session corrects its open question](#questionssession-corrects-its-question--a-session-corrects-its-open-question)
  - [`questions:waiting-task-is-blocked` — A question can block a task](#questionswaiting-task-is-blocked--a-question-can-block-a-task)
  - [`questions:authorization-names-one-action` — An authorization is for one action](#questionsauthorization-names-one-action--an-authorization-is-for-one-action)
  - [`questions:asker-closes-its-question` — The session closes its question after its work](#questionsasker-closes-its-question--the-session-closes-its-question-after-its-work)
  - [`questions:helper-takes-a-question` — An aide can take over a question](#questionshelper-takes-a-question--an-aide-can-take-over-a-question)
  - [`questions:menus-only-where-the-user-works` — A menu opens only where the user works](#questionsmenus-only-where-the-user-works--a-menu-opens-only-where-the-user-works)
  - [`questions:reminder-is-short` — A session shows only a short reminder](#questionsreminder-is-short--a-session-shows-only-a-short-reminder)

<!--TOC-->

## Purpose

How a session asks the user for a decision or an authorization, and how the answer comes back. The screen where the user reads and answers belongs to `SPEC-inbox.md`. What an authorization permits belongs to `SPEC-chain.md` and `SPEC-sessions.md`. The commands and the file of a question are in [the interface contract](./SPEC-questions/interface-contract.md).

## Requirements

### `questions:answer-goes-to-the-asker` — An answer goes only to the session that asked

When the user answers a question, the program MUST send the answer to the session that asked, once, and to no other session.

That session decides, by its orders, whether its superior needs a report.

#### Scenario: A worker under two superiors asks

- GIVEN a worker under a captain under the general, with an open question
- WHEN the user answers it
- THEN the worker gets the answer, and neither the captain nor the general gets a message

Verify: `cargo nextest run --test acceptance -E 'test(=questions::answer_goes_to_the_asker)'`

### `questions:only-the-user-answers` — Only the user answers

If a session tries to answer a question, then the program MUST refuse and leave the question open.

The first answer counts. A second one is refused, with the first one and its time. An answer with no sign of the user, by `messages:unsure-sender-is-named`, is refused too. The question stays open, and the error names the dashboard.

#### Scenario: A session answers itself

- GIVEN a captain with an open question
- WHEN it runs `agents-army answer d12 "1"`
- THEN the command fails, and the question still waits for the user

Verify: `cargo nextest run --test acceptance -E 'test(=questions::only_the_user_answers)'`

### `questions:question-carries-its-context` — A question carries its context

When a session asks a question, the program MUST require the question, its context, and at least two options or the mark `open`, and refuse a question without them.

Only a session with a rank can ask. The program refuses the user, and it refuses an agent with no rank and names `agents-army adopt`. One option can be the recommended one. The context stands alone: the user reads it without the conversation of the session.

#### Scenario: A question that nobody can answer later

- GIVEN a session that sends only `Which one?`
- WHEN it runs `agents-army ask`
- THEN no question is created, and the error names the missing context

Verify: `cargo nextest run --test acceptance -E 'test(=questions::question_carries_its_context)'`

### `questions:session-corrects-its-question` — A session corrects its open question

When a session changes the context or the options of its open question, the program MUST replace that part, keep the earlier one in the history, and keep the notes and each unsent edit of the user.

A draft of the user stays as it is, and the item shows the new version of the session beside it.

#### Scenario: The user needs a number first

- GIVEN the question `d12`, and the message `What does option 1 cost?` of the user
- WHEN the session replies with the price and changes option 1
- THEN the item is in the inbox again, with the new option, and the history shows the old one

Verify: `cargo nextest run --test acceptance -E 'test(=questions::session_corrects_its_question)'`

### `questions:waiting-task-is-blocked` — A question can block a task

When a question names a task, the program MUST add it to `waits_for` of that task, and tell the owner of the task file once when the task is ready.

A worker names only its own task. A task in `doing` stays there, and shows in `agents-army task list` that it waits for the question.

#### Scenario: A login method is open

- GIVEN the `todo` task `add-login`, and the question `d12` of its owner that names it
- WHEN the user answers `d12`
- THEN `agents-army task ready` lists `add-login`, if nothing else blocks it

Verify: `cargo nextest run --test acceptance -E 'test(=questions::waiting_task_is_blocked)'`

### `questions:authorization-names-one-action` — An authorization is for one action

When a session asks for an authorization, the program MUST offer only `1` for yes and `2` for no, with the action and the session in the question, and with the new superior for a move, an adoption, or a promotion.

One authorization serves one successful action.

#### Scenario: Words in place of a choice

- GIVEN the authorization question to retire `captain-shop`
- WHEN the user answers with the text `later`
- THEN the program refuses the answer, names both choices, and the question stays open

Verify: `cargo nextest run --test acceptance -E 'test(=questions::authorization_names_one_action)'`

### `questions:asker-closes-its-question` — The session closes its question after its work

When the session that asked has done the work of the answer, the program MUST let it close the question with a result, and move the item to the done box.

The user and each superior above that session can close a question that has its answer, too, for example when the session no longer reacts. Only the session that asked can take back a question that has no answer yet. The reason is then the result, and the done box shows it.

#### Scenario: The answer needs an hour of work

- GIVEN an answered question
- WHEN its session works on the answer
- THEN the item is in the sent box, and it moves to the done box when the session closes it

Verify: `cargo nextest run --test acceptance -E 'test(=questions::asker_closes_its_question)'`

### `questions:helper-takes-a-question` — An aide can take over a question

When the user or a session gives a question to an aide, the program MUST send the aide the whole item, and still send the answer to the session that asked.

A second aide gets it beside the first one. If the program cannot deliver the item, `agents-army assign` says so as `messages:ended-receiver-is-reported` says, and the assignment stays recorded.

#### Scenario: A long discussion about one decision

- GIVEN a question of a worker, given to `aide-login`
- WHEN the user decides it with the aide and answers
- THEN the worker gets the answer

Verify: `cargo nextest run --test acceptance -E 'test(=questions::helper_takes_a_question)'`

### `questions:menus-only-where-the-user-works` — A menu opens only where the user works

If a session opens a menu of its agent, and it is not the general, an aide or a colonel of the general, or a session directly under the user, then the program MUST deny it and name `agents-army ask`.

The profile of an agent says how its menu is denied.

#### Scenario: A worker opens a menu that nobody sees

- GIVEN a worker under a captain
- WHEN its agent asks to open a menu with choices
- THEN the menu does not open, and the worker reads how to ask

Verify: `cargo nextest run --test acceptance -E 'test(=questions::menus_only_where_the_user_works)'`

### `questions:reminder-is-short` — A session shows only a short reminder

When the user writes to a session that they work with and items wait, the program MUST give that session one line with the count and the command that opens the dashboard, and no question text.

The general gets the count of all items. Each other session gets the count of its own items, of those of the sessions below it, and of the questions that it got as an aide. With a count of 0, no line comes.

#### Scenario: Four items wait

- GIVEN four waiting items of three sessions
- WHEN the user writes to the general
- THEN the context of the general holds one line with the number 4 and `agents-army inbox`

Verify: `cargo nextest run --test acceptance -E 'test(=questions::reminder_is_short)'`
