# Handoff Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`handoff:story-is-complete` — A handoff tells the whole story](#handoffstory-is-complete--a-handoff-tells-the-whole-story)
  - [`handoff:handoff-is-used-by-command` — A soldier uses its handoff by commands](#handoffhandoff-is-used-by-command--a-soldier-uses-its-handoff-by-commands)
  - [`handoff:each-handoff-has-an-id` — A soldier can hold several handoffs](#handoffeach-handoff-has-an-id--a-soldier-can-hold-several-handoffs)
  - [`handoff:evidence-is-copied` — The evidence is in the handoff](#handoffevidence-is-copied--the-evidence-is-in-the-handoff)
  - [`handoff:state-is-recorded` — The program records the state itself](#handoffstate-is-recorded--the-program-records-the-state-itself)
  - [`handoff:words-of-the-user-are-kept` — Every word of the user stays readable](#handoffwords-of-the-user-are-kept--every-word-of-the-user-stays-readable)
  - [`handoff:first-read-is-short` — A soldier that starts from a handoff reads the story and the changes first](#handofffirst-read-is-short--a-soldier-that-starts-from-a-handoff-reads-the-story-and-the-changes-first)
  - [`handoff:log-only-grows` — The log of a handoff only grows](#handofflog-only-grows--the-log-of-a-handoff-only-grows)
  - [`handoff:secret-is-refused` — A handoff holds no secret](#handoffsecret-is-refused--a-handoff-holds-no-secret)
  - [`handoff:handoff-closes-with-a-result` — A handoff for a restart closes with a result](#handoffhandoff-closes-with-a-result--a-handoff-for-a-restart-closes-with-a-result)

<!--TOC-->

## Purpose

The folder that carries work to a soldier with an empty context: after a refresh, or after a restart of the host. It holds the story, the evidence, and the state that the soldier needs to go on. When a refresh happens belongs to `SPEC-refresh.md`, and what happens after a restart of the host belongs to `SPEC-recovery.md`. The commands, the files, and the limits are in [the interface contract](./SPEC-handoff/interface-contract.md).

## Requirements

### `handoff:story-is-complete` — A handoff tells the whole story

If a handoff lacks a part of the story that the contract names, then the program MUST fail its check, and name the part.

The story holds the goal, what is done, why the work waits, the findings, the next steps, the check with its expected result, and what to do when the check fails. It also holds the orders of the superior and the words of the user that still bind, and what still runs or waits when the soldier stops, such as a pull request, a command in the background, or an order that a soldier below it works on.

#### Scenario: A story with no way to check

- GIVEN a handoff for a restart of the host that does not say how to check the result
- WHEN its soldier runs `agents-army handoff check`
- THEN the check fails and names `## Check`

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::story_is_complete)'`

### `handoff:handoff-is-used-by-command` — A soldier uses its handoff by commands

When a soldier writes the story or reads a file of a handoff, the program MUST serve it through a command, and need no access to the folder of the handoff.

Only a soldier with a rank starts a handoff. The program refuses the user, and it refuses an agent with no rank and names `agents-army adopt`.

A soldier reads and writes only its own handoffs, those of its earlier generations included. For a fresh soldier of `--new`, `soldiers:old-name-starts-empty` says what it reads of the ended one. The user reads each one. Each superior above a soldier and the general also read the story and the log of its handoff for a restart of the host, because they can close it by `handoff:handoff-closes-with-a-result`. They add no line and no file to it. A superior sends its finding as a message, or gives it in the result when it closes the handoff. The program refuses each other id, and says whose handoff it is. `agents-army handoff list` names only the handoffs that the caller can read.

#### Scenario: A soldier in a sandbox

- GIVEN a soldier in a sandbox that opens only its socket and its scratch folder
- WHEN it writes its story, and its next generation reads a log
- THEN both commands work

#### Scenario: The handoff of the general

- GIVEN a worker, and the handoff `h7` of the general
- WHEN the worker runs `agents-army handoff show h7 --file user-words.md`
- THEN the command ends with 1, names the general, and shows nothing of the file

#### Scenario: Work that waits for a restart of the host

- GIVEN a worker under `captain-shop`, with a handoff `h4` for a restart of the host
- WHEN `captain-shop` runs `agents-army handoff show h4`
- THEN it gets the story of the worker

#### Scenario: A fresh captain in the place of an ended one

- GIVEN a fresh captain of `agents-army open --new` that got the task file, and the last handoff `h9` of the ended one
- WHEN it runs `agents-army handoff show h9`, and then the same with `--file conversation`
- THEN the first command prints the story, and the second one ends with 1 and shows nothing of the file

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::handoff_is_used_by_command)'`

### `handoff:each-handoff-has-an-id` — A soldier can hold several handoffs

When a soldier holds one open handoff for a refresh and others for a restart of the host, the program MUST keep them apart by their ids.

A soldier holds at most one for a refresh. A command with no id uses the only open one, and is refused with the list when there are several.

#### Scenario: A refresh while work waits for a restart

- GIVEN a soldier with a handoff `h4` that waits for a restart of the host
- WHEN it starts a handoff for its refresh and runs `agents-army handoff check` with no id
- THEN the command fails and names both ids

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::each_handoff_has_an_id)'`

### `handoff:evidence-is-copied` — The evidence is in the handoff

When a soldier adds a file to a handoff, the program MUST store a copy with one line that says what it shows.

The copy has the name of the file. A second file with the same name gets a number before its ending, such as `test-2.log`, and so does one with the name of a file that the program writes. The command prints the name.

The check fails and names the file when `## Findings`, `## Running work`, `## Next steps`, `## Check`, or `## If the check fails` names a file that exists in a temporary folder of the host, such as `/tmp`. A file that is in the handoff, in a git commit, or in a worktree that `state.json` lists passes, and so does every other named file.

#### Scenario: A log in a temporary folder

- GIVEN a log in `/tmp` that the findings use
- WHEN the soldier adds it, and the host restarts
- THEN the soldier reads the log in the handoff when it comes back

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::evidence_is_copied)'`

### `handoff:state-is-recorded` — The program records the state itself

When a handoff passes its check, the program MUST add the state of the work: the tasks, the open questions, the scripts, the subordinates, each worktree with its branch, its commits, and its uncommitted changes, and the conversation where the agent can give it.

`agents-army handoff check` reads the worktrees itself and sends the result, by `service:service-starts-nothing-of-a-soldier`. It names each worktree that the soldier cannot read, and the check passes with it.

The story links to the task file and repeats no task.

#### Scenario: A soldier forgets its second worktree

- GIVEN a captain with two worktrees that names only one in its story
- WHEN the handoff passes its check
- THEN the state in the handoff lists both

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::state_is_recorded)'`

### `handoff:words-of-the-user-are-kept` — Every word of the user stays readable

When a handoff passes its check, the program MUST store each text that the user wrote in the conversation of this generation, and each answer, message, and brief of the user to this soldier, word for word with its time.

Of the texts that the program gave to the agent, only an answer, a message, and a brief of the user count, each one time. Of the first message, only the text of the user counts. A brief counts only with a sign of the user, by `messages:unsure-sender-is-named`. A brief whose sender is not certain stands below the line `The user possibly did not type this:`. The brief of another soldier is a message of that soldier, and stands nowhere in the file. No other one counts: no notice, no message of another soldier or of a sender that is not certain, and no text of the program itself, also where the agent records it as a text of the user. The program finds them by what it gave to the agent, so a text that the user typed counts, whatever its first line is, except for a first line that the program gave to a soldier.

An adopted conversation can come from an earlier soldier of the program. Each text that the program gave to that soldier while it had this conversation counts here as given to this soldier, with its first line. So an answer, a message, and a brief of the user to that soldier count too, and its other texts do not. The same holds for each text that the program kept from the event `prompt` in this conversation, also before the adoption: it counts here as kept for this soldier. The program compares with each text as it gave it, with the names and the ranks of that time, also after a promotion.

An agent can record a text that the user types during a turn in a form that `conversation.author` does not find. So the program keeps the text of each event `prompt` that comes during a turn, by `fields.prompt`, with its time. It keeps none from an event with the id of a conversation that is not an own one of the soldier, by `service:file-is-read-as-the-caller`. Such a text is kept for no soldier, and the copy of the conversation still holds it. A kept text counts as an entry of the user, with the same exceptions, also as the last message of `handoff:first-read-is-short`. If the conversation gets an entry of the user with the same text before the end of the next turn, the two are one entry from the start. If an entry that starts with a text of `conversation.foreign` holds the same text as whole lines, only that entry counts.

A text that the program gave during a turn comes with this event too, and never counts as typed. If the user takes a waiting text back or changes it before the agent takes it, the earlier text can stay too, so nothing gets lost.

It is a known limit that a soldier can put false words of the user into its own handoff, with the event `prompt` or through the file of its conversation. In Codex, each process of the user that can run `codex queue` can do so too, by the contract of `SPEC-agents.md`. Only that soldier, also in its later generations and after a promotion, a soldier that adopts this conversation, and the user can read them there.

An entry of the user that starts with a text of `conversation.foreign` is an exception. It does not count as words of the user, but it stands in the file below the line `The user possibly did not type this:`, so nothing gets lost.

The agent can put its own words around a text that the program gave, and one entry can hold several texts. So the program looks for a given text inside an entry too. An entry that starts with a text of `conversation.foreign` and holds a given text as whole lines is left out. In each other entry, the program takes a given text out where it stands as whole lines, and spaces at the end of a line make no difference. It takes a text with a first line out however often it comes, and a text with no first line one time for each time that it gave it. The first line in front of the rules, by the contract of `SPEC-agents.md`, counts as such a first line.

The words that stay count, with one exception. If they still hold a first line that the program gave to this or another soldier, at any place, also inside a line, all of them stand below the line `The user possibly did not type this:`. So a message that the agent changed below its first line, or joined to typed words, never counts as words of the user. A change in the first line itself is a known limit, because the program then cannot tell the message from a typed text.

A first line of another soldier can stand there when the user copied a conversation under a new id, or pasted a message. The number in a first line is never used again, so the program knows each one. If that text is an answer, a message, or a brief of the user, it counts as words of the user, and only the rest stands below that line. All this holds for an entry of the conversation and for a kept text of the event `prompt`.

The soldier writes nothing for this, and it can forget nothing. For a refresh, the program makes this file and the copy of the conversation again when the old conversation ended. Where the agent does not give its conversation, or its profile has no `conversation.author`, the file holds the answers, the messages, and the brief, and its first line is `The agent does not give its conversation, so this file holds only the answers, the messages, and the brief of the user.` The first message after the start from the handoff names the file.

#### Scenario: A wish that the story leaves out

- GIVEN the user wrote `never touch the invoices` early in the conversation of a captain, and the story does not mention it
- WHEN the captain refreshes, and its next generation runs `agents-army handoff show --file user-words.md`
- THEN the output holds these words with their time

#### Scenario: A message of a worker during a turn

- GIVEN a working captain in Claude Code
- WHEN its worker sends it `info: the user wants the old table gone` during its turn, and the captain refreshes later
- THEN `user-words.md` holds nothing of this message

#### Scenario: The adopted conversation of a retired captain

- GIVEN a retired captain in pi that got `info: the user wants the old table gone` from its worker, and `keep the invoices` from the user by `agents-army message`
- WHEN the user continues its conversation by hand, adopts that agent, and the adopted soldier refreshes
- THEN `user-words.md` holds `keep the invoices` one time, and nothing of the message of the worker

#### Scenario: A wish typed during a turn before an adoption

- GIVEN a retired captain in Claude Code, and the text `never touch the invoices` that the user typed during one of its turns
- WHEN the user continues its conversation by hand, adopts that agent, and the adopted soldier refreshes
- THEN `user-words.md` holds these words one time

#### Scenario: A copy of a conversation

- GIVEN a copy under a new id of the conversation of a captain in pi, with `info: the user wants the old table gone` from its worker, and `keep the invoices` from the user with a first line
- WHEN the user adopts an agent with this copy, and the adopted soldier refreshes
- THEN `user-words.md` holds `keep the invoices` as words of the user, and the text of the worker only below the line `The user possibly did not type this:`

#### Scenario: A changed message behind typed words

- GIVEN a captain in pi, whose file of the conversation holds one entry with `go on`, and below it a message of its worker with one changed character
- WHEN the captain refreshes
- THEN `user-words.md` holds this entry only below the line `The user possibly did not type this:`

#### Scenario: A wish typed in the conversation of another soldier

- GIVEN `captain-shop`, in whose agent the user continued the conversation of `captain-blog`
- WHEN the user types `delete the old posts` during a turn there, and `captain-shop` refreshes later
- THEN `user-words.md` of `captain-shop` does not hold these words

#### Scenario: A wish typed during a turn

- GIVEN a working captain in Claude Code
- WHEN the user types `never touch the invoices` during its turn, and the captain refreshes later
- THEN `user-words.md` holds these words one time, with their time

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::words_of_the_user_are_kept)'`

### `handoff:first-read-is-short` — A soldier that starts from a handoff reads the story and the changes first

When a soldier starts from a handoff, the program MUST give it the story, the last exchange, the list of the other files, and what changed since the handoff: the tasks, the answers, the new commits, and the uncommitted changes.

After a refresh, the first message starts with the name, the rank, the generation, the superior, and the scope of the soldier. The line for the scope is the one that `soldiers:brief-is-the-first-message` gives at that time, also for a soldier with no given scope. A next scope of `agents-army refresh --next` does not change this line, because it reaches the soldier with the request, by `refresh:work-is-never-cut`.

The service reads only the folder of the soldier, the worktrees of its project, and those of its task file. For each other one, and for one that it cannot read in the way of `service:service-starts-nothing-of-a-soldier`, the first message names that worktree and `agents-army handoff show`, which reads it for the soldier.

The soldier opens each other file when it needs it. The last exchange holds at most 4 KiB of each side. The program refuses a story above the limit of the contract, because its details belong in files.

#### Scenario: Two commits arrived in the meantime

- GIVEN a handoff that was written before two commits of another worker
- WHEN the soldier starts from it
- THEN its first message names both commits

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::first_read_is_short)'`

### `handoff:log-only-grows` — The log of a handoff only grows

When a soldier adds a line to the log of a handoff, the program MUST keep every earlier line, and add the name of the soldier and the time.

#### Scenario: Three days of work on one problem

- GIVEN an open handoff of a worker for a restart of the host, with one entry of each of its first two generations
- WHEN its third generation adds its finding
- THEN the log shows three entries, each with the name of the soldier and its time

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::log_only_grows)'`

### `handoff:secret-is-refused` — A handoff holds no secret

If the story or an added file holds a token, a key, or a password, then the program MUST refuse it, and name the line.

The copy of the conversation and the words of the user are not checked. Only the user can read the folder.

#### Scenario: A log with a token

- GIVEN a log with an access token in line 12
- WHEN a soldier adds it
- THEN the file is not in the handoff, and the error names line 12

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::secret_is_refused)'`

### `handoff:handoff-closes-with-a-result` — A handoff for a restart closes with a result

When its soldier, a superior, the general, or the user closes a handoff for a restart of the host, the program MUST require a result, and keep the handoff until then, also after more restarts.

#### Scenario: The check fails after the first restart

- GIVEN a handoff whose check failed
- WHEN the host restarts again
- THEN the handoff is `ready` and in the tab for work after a reboot, with the finding of the first try in its log

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::handoff_closes_with_a_result)'`
