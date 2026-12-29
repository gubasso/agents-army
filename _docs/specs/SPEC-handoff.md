# Handoff Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`handoff:story-is-complete` — A handoff tells the whole story](#handoffstory-is-complete--a-handoff-tells-the-whole-story)
  - [`handoff:handoff-is-used-by-command` — A session uses its handoff by commands](#handoffhandoff-is-used-by-command--a-session-uses-its-handoff-by-commands)
  - [`handoff:each-handoff-has-an-id` — A session can hold several handoffs](#handoffeach-handoff-has-an-id--a-session-can-hold-several-handoffs)
  - [`handoff:evidence-is-copied` — The evidence is in the handoff](#handoffevidence-is-copied--the-evidence-is-in-the-handoff)
  - [`handoff:state-is-recorded` — The program records the state itself](#handoffstate-is-recorded--the-program-records-the-state-itself)
  - [`handoff:words-of-the-user-are-kept` — Every word of the user stays readable](#handoffwords-of-the-user-are-kept--every-word-of-the-user-stays-readable)
  - [`handoff:first-read-is-short` — The next session reads the story and the changes first](#handofffirst-read-is-short--the-next-session-reads-the-story-and-the-changes-first)
  - [`handoff:log-only-grows` — The log of a handoff only grows](#handofflog-only-grows--the-log-of-a-handoff-only-grows)
  - [`handoff:secret-is-refused` — A handoff holds no secret](#handoffsecret-is-refused--a-handoff-holds-no-secret)
  - [`handoff:handoff-closes-with-a-result` — A handoff for a restart closes with a result](#handoffhandoff-closes-with-a-result--a-handoff-for-a-restart-closes-with-a-result)

<!--TOC-->

## Purpose

The folder that carries work to a session with an empty context: after a refresh, or after a restart of the host. It holds the story, the evidence, and the state that the next session needs. When a refresh happens belongs to `SPEC-refresh.md`, and what happens after a restart of the host belongs to `SPEC-recovery.md`. The commands, the files, and the limits are in [the interface contract](./SPEC-handoff/interface-contract.md).

## Requirements

### `handoff:story-is-complete` — A handoff tells the whole story

If a handoff lacks a part of the story that the contract names, then the program MUST fail its check, and name the part.

The story holds the goal, what is done, why the work waits, the findings, the next steps, the check with its expected result, and what to do when the check fails. It also holds the orders of the superior and the words of the user that still bind, and what runs or waits outside the session, such as a pull request, a command in the background, or an order that a session below it works on.

#### Scenario: A story with no way to check

- GIVEN a handoff for a restart of the host that does not say how to check the result
- WHEN its session runs `agents-army handoff check`
- THEN the check fails and names `## Check`

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::story_is_complete)'`

### `handoff:handoff-is-used-by-command` — A session uses its handoff by commands

When a session writes the story or reads a file of a handoff, the program MUST serve it through a command, and need no access to the folder of the handoff.

Only a session with a rank starts a handoff. The program refuses the user, and it refuses an agent with no rank and names `agents-army adopt`.

#### Scenario: A session in a sandbox

- GIVEN a session in a sandbox that opens only its socket and its scratch folder
- WHEN it writes its story, and its next generation reads a log
- THEN both commands work

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::handoff_is_used_by_command)'`

### `handoff:each-handoff-has-an-id` — A session can hold several handoffs

When a session holds one open handoff for a refresh and others for a restart of the host, the program MUST keep them apart by their ids.

A session holds at most one for a refresh. A command with no id uses the only open one, and is refused with the list when there are several.

#### Scenario: A refresh while work waits for a restart

- GIVEN a session with a handoff `h4` that waits for a restart of the host
- WHEN it starts a handoff for its refresh and runs `agents-army handoff check` with no id
- THEN the command fails and names both ids

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::each_handoff_has_an_id)'`

### `handoff:evidence-is-copied` — The evidence is in the handoff

When a session adds a file to a handoff, the program MUST store a copy with one line that says what it shows.

The check fails and names the file when `## Findings`, `## Running work`, `## Next steps`, `## Check`, or `## If the check fails` names a file that exists in a temporary folder of the host, such as `/tmp`. A file that is in the handoff, in a git commit, or in a worktree that `state.json` lists passes, and so does every other named file.

#### Scenario: A log in a temporary folder

- GIVEN a log in `/tmp` that the findings use
- WHEN the session adds it, and the host restarts
- THEN the next session reads the log in the handoff

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::evidence_is_copied)'`

### `handoff:state-is-recorded` — The program records the state itself

When a handoff passes its check, the program MUST add the state of the work: the tasks, the open questions, the scripts, the subordinates, each worktree with its branch, its commits, and its uncommitted changes, and the conversation where the agent can give it.

`agents-army handoff check` reads the worktrees itself and sends the result, by `service:service-starts-nothing-of-a-session`. It names each worktree that the session cannot read, and the check passes with it.

The story links to the task file and repeats no task.

#### Scenario: A session forgets its second worktree

- GIVEN a captain with two worktrees that names only one in its story
- WHEN the handoff passes its check
- THEN the state in the handoff lists both

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::state_is_recorded)'`

### `handoff:words-of-the-user-are-kept` — Every word of the user stays readable

When a handoff passes its check, the program MUST store each text that the user wrote in the conversation of this generation, and each answer and message of the user to this session, word for word with its time.

The session writes nothing for this, and it can forget nothing. For a refresh, the program makes this file and the copy of the conversation again when the old conversation ended. Where the agent does not give its conversation, or its profile has no `conversation.author`, the file holds the answers and the messages, and its first line is `The agent does not give its conversation, so this file holds only the answers and the messages of the user.` The first message of the next session names the file.

#### Scenario: A wish that the story leaves out

- GIVEN the user wrote `never touch the invoices` early in the conversation of a captain, and the story does not mention it
- WHEN the captain refreshes, and its next generation runs `agents-army handoff show --file user-words.md`
- THEN the output holds these words with their time

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::words_of_the_user_are_kept)'`

### `handoff:first-read-is-short` — The next session reads the story and the changes first

When a session starts from a handoff, the program MUST give it the story, the last exchange, the list of the other files, and what changed since the handoff: the tasks, the answers, the new commits, and the uncommitted changes.

After a refresh, the first message starts with the name, the rank, the generation, the superior, and the scope of the session.

If the program cannot read a worktree in the way of `service:service-starts-nothing-of-a-session`, the first message names that worktree and `agents-army handoff show`, which reads it for the session.

The session opens each other file when it needs it. The last exchange holds at most 4 KiB of each side. The program refuses a story above the limit of the contract, because its details belong in files.

#### Scenario: Two commits arrived in the meantime

- GIVEN a handoff that was written before two commits of another worker
- WHEN the next session starts from it
- THEN its first message names both commits

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::first_read_is_short)'`

### `handoff:log-only-grows` — The log of a handoff only grows

When a session adds a line to the log of a handoff, the program MUST keep every earlier line, and add the name of the session and the time.

#### Scenario: Three days of work on one problem

- GIVEN a handoff with entries of two sessions
- WHEN a third session adds its finding
- THEN the log shows three entries with their sessions and times

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::log_only_grows)'`

### `handoff:secret-is-refused` — A handoff holds no secret

If the story or an added file holds a token, a key, or a password, then the program MUST refuse it, and name the line.

The copy of the conversation and the words of the user are not checked. Only the user can read the folder.

#### Scenario: A log with a token

- GIVEN a log with an access token in line 12
- WHEN a session adds it
- THEN the file is not in the handoff, and the error names line 12

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::secret_is_refused)'`

### `handoff:handoff-closes-with-a-result` — A handoff for a restart closes with a result

When its session, a superior, the general, or the user closes a handoff for a restart of the host, the program MUST require a result, and keep the handoff until then, also after more restarts.

#### Scenario: The check fails after the first restart

- GIVEN a handoff whose check failed
- WHEN the host restarts again
- THEN the handoff is `ready` and in the tab for work after a reboot, with the finding of the first try in its log

Verify: `cargo nextest run --test acceptance -E 'test(=handoff::handoff_closes_with_a_result)'`
