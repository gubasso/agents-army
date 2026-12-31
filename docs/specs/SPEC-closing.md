# Closing Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`closing:retirement-waits-for-the-report` — A soldier retires after its final report](#closingretirement-waits-for-the-report--a-soldier-retires-after-its-final-report)
  - [`closing:report-carries-the-work` — The final report says where the work is](#closingreport-carries-the-work--the-final-report-says-where-the-work-is)
  - [`closing:open-work-stops-a-retirement` — Open work stops a retirement](#closingopen-work-stops-a-retirement--open-work-stops-a-retirement)
  - [`closing:go-before-a-close` — The user agrees before a soldier that they work with closes](#closinggo-before-a-close--the-user-agrees-before-a-soldier-that-they-work-with-closes)
  - [`closing:unsent-text-stops-a-close` — Text that the user did not send stops a close](#closingunsent-text-stops-a-close--text-that-the-user-did-not-send-stops-a-close)
  - [`closing:close-waits-for-the-turn` — A close waits for the turn](#closingclose-waits-for-the-turn--a-close-waits-for-the-turn)
  - [`closing:restart-keeps-the-place` — A restart keeps the conversation and the place](#closingrestart-keeps-the-place--a-restart-keeps-the-conversation-and-the-place)
  - [`closing:each-close-is-recorded` — Each close leaves one line](#closingeach-close-is-recorded--each-close-leaves-one-line)
  - [`closing:prune-archives-ended-soldiers` — A prune archives the soldiers that ended](#closingprune-archives-ended-soldiers--a-prune-archives-the-soldiers-that-ended)
  - [`closing:empty-session-is-kept` — An empty session closes only on a choice of the user](#closingempty-session-is-kept--an-empty-session-closes-only-on-a-choice-of-the-user)

<!--TOC-->

## Purpose

How a soldier ends or restarts without a loss: the final report, the work that stops an end, the go of the user, and the text that the user typed and did not send. How a soldier opens and comes back belongs to `SPEC-soldiers.md`. The commands and the reasons of a refusal are in [the interface contract](./SPEC-closing/interface-contract.md). A session is the group of tabs of a project, by `SPEC-places.md`.

## Requirements

### `closing:retirement-waits-for-the-report` — A soldier retires after its final report

When a superior or the user retires a soldier, the program MUST ask it for a final report, wait until the report is sent and the turn ended, and then close it.

One command does all of it. The soldier sends the report with a message to its superior that starts with `done:`. If no report comes in the time of `--wait`, the soldier runs on, and the command ends with `closing/no-report`. The report goes to the superior. A soldier that ended and holds no open work is archived at once, with no report. If the program cannot reach the terminal of the soldier, the soldier runs on after its report. The error names two steps for the user: end the agent there, and run the same command again, which then archives the soldier. With `--now`, the program then refuses, changes nothing, and names the same two steps. The option `--now` skips the report, sets a task in `doing` back to `todo`, except with a damaged history, by `tasks:history-keeps-each-change`, or with a task file that cannot change, by the interface contract of `SPEC-tasks.md`, and ends a turn that goes on after the time of `--wait`.

#### Scenario: A worker finished its work

- GIVEN an idle worker with no open work
- WHEN its captain runs `agents-army retire worker-login`
- THEN the captain gets the report of the worker, and then the worker is out of the list

Verify: `cargo nextest run --test acceptance -E 'test(=closing::retirement_waits_for_the_report)'`

### `closing:report-carries-the-work` — The final report says where the work is

When a soldier sends its final report, the program MUST add each worktree that the soldier works in, with its branch, its commits since the default branch, and its uncommitted changes.

The request for the report names the parts of the contract. It says that the program deletes the scratch folder when the soldier retires, and that each command that the soldier still runs in the background ends with the soldier, possibly half done. So it tells the soldier to wait for such a command first, or to stop it at a safe point, and then to send the report. The program refuses no report for a missing part. The command that sends the report reads the worktrees, as `handoff:state-is-recorded` says. Uncommitted changes stop no retirement, because the superior sees them.

#### Scenario: A worker forgets a file

- GIVEN a worker with one uncommitted file, whose report does not mention it
- WHEN its captain retires it
- THEN the report that the captain gets names the worktree and the file

Verify: `cargo nextest run --test acceptance -E 'test(=closing::report_carries_the_work)'`

### `closing:open-work-stops-a-retirement` — Open work stops a retirement

If a soldier still holds open work, then the program MUST refuse to retire it, and name each piece.

Open work is a live subordinate, a question that is not closed, also when it has its answer, a script that did not end, a task in `review`, a task in `doing` except with `--now`, a task file with open tasks, and an open handoff for a reboot. A task file with a problem, by `tasks:validate-names-each-problem`, counts as one with open tasks, because nobody can tell what it holds.

#### Scenario: A captain with one live worker

- GIVEN a captain with a live worker and an open question
- WHEN the general retires the captain
- THEN the captain runs on, and the error names the worker and the question

Verify: `cargo nextest run --test acceptance -E 'test(=closing::open_work_stops_a_retirement)'`

### `closing:go-before-a-close` — The user agrees before a soldier that they work with closes

If a soldier asks to retire, restart, adopt, or promote a soldier that the user works with, then the program MUST refuse unless the call names an authorization of the user for that action.

The user works with the general, each colonel, captain, and aide, each soldier directly under the user, and each soldier that the program did not start. A refresh and a call of the user need no authorization. If a call names an id that does not permit its action, such as one with the answer 2, the program refuses the call for each soldier, also where the action needs no authorization.

#### Scenario: The general closes a captain

- GIVEN an idle captain with no open work
- WHEN the general retires it with no authorization
- THEN the captain runs on, and the error names `agents-army ask --authorize`

Verify: `cargo nextest run --test acceptance -E 'test(=closing::go_before_a_close)'`

### `closing:unsent-text-stops-a-close` — Text that the user did not send stops a close

If the input line of a soldier holds text that nobody sent, then the program MUST close nothing, show the text in the dashboard, and list the soldier as stuck.

No option closes over it. The error names the soldier and its item, and says what to do: go to the tab, send or clear the text, and run the command again. It never holds the text, because the caller can be another soldier, or a script whose output is kept. The interface contract of `SPEC-inbox.md` says where the text can stand. Where the agent cannot show its input line, or the terminal does not give the screen, the program asks the user before the close, with one decision of the program itself. Its options are 1, close, and 2, keep. This holds for a retirement, a restart, an adoption, a promotion, and a refresh.

The command waits for the answer up to the time in `--wait`, and an adoption or a promotion waits 10 minutes. A 2 or no answer refuses the close, and the program then withdraws its question. A refresh keeps the old conversation until the answer 1. After a 2, the refresh waits, by `refresh:stopped-refresh-waits`. Until the next restart, each message reaches the soldier as usual. If a text of the user, a message, or an answer reaches the soldier in this time, the program asks it for its story again, as `refresh:stopped-refresh-waits` does after a sent text, before the refresh goes on. The next restart finishes it after the same question. While the question is open, it is the only item for this refresh.

#### Scenario: A half-written message

- GIVEN the user typed `please also check` in the tab of a captain, and did not send it
- WHEN an authorized restart of that captain starts
- THEN the captain runs on, and the stuck item shows `please also check`

#### Scenario: A refused close keeps no copy of the text

- GIVEN a worker, and the text `blue harbor 42` that the user typed in its tab and did not send
- WHEN its captain retires it, and the user then clears the input line
- THEN the error named the worker and its item and not the text, and no file of the state and no commit in the history of the items holds the text

#### Scenario: A terminal that does not show the screen

- GIVEN an idle captain, and a terminal whose action `screen` gives no answer
- WHEN an authorized restart of that captain starts
- THEN the captain runs on, and the program asks the user whether to close it

Verify: `cargo nextest run --test acceptance -E 'test(=closing::unsent_text_stops_a_close)' && cargo nextest run --bin agents-army -E 'test(=limits::unsent_text_stops_a_close)'`

### `closing:close-waits-for-the-turn` — A close waits for the turn

While a soldier works, the program MUST wait with a restart or a retirement until its turn ends, up to the time in `--wait`, and then refuse, except for a retirement with `--now`.

The event `interrupted` ends a turn too. Where the agent sends no event after an interrupt, such as with Esc, the state that it reports shows the end, by `agents:stuck-soldier-is-noticed`.

The program waits for the turn, and not for a command that the agent still runs in the background. Such a command ends with the agent, possibly half done. The help of `agents-army restart` and `agents-army retire` says so. A refresh, an adoption, and a promotion end such a command in the same way.

#### Scenario: A command in the background

- GIVEN an idle worker whose agent still runs a command in the background
- WHEN its captain restarts it
- THEN the restart does not wait for this command, and `agents-army restart --help` says that it ends with the agent

#### Scenario: A restart during a long turn

- GIVEN a worker in the middle of a turn
- WHEN the user restarts it
- THEN the turn ends first, and the same conversation goes on in the new process

Verify: `cargo nextest run --test acceptance -E 'test(=closing::close_waits_for_the_turn)'`

### `closing:restart-keeps-the-place` — A restart keeps the conversation and the place

When a soldier restarts, the program MUST continue the same conversation in the same place, with the current rules and configuration.

A conversation that never had a turn cannot go on. The restart then starts a new one in the same place, with the first message that did not arrive, and the log keeps the id of the earlier one. This counts for the present conversation and not for the soldier, so it also holds for a new generation. A conversation never had a turn only when all of these hold:

- The program started it, and did not adopt or resume it.
- Its first message did not arrive.
- No event but `started`, `needs_user`, and `ended` came from it.
- The program can read the folder of `conversation.files`, and finds no text of the conversation there.

When the program cannot see one of them, it continues the conversation. If that fails, the error says that possibly no turn took place. It names `agents-army message show` with the id of the first message, and the command that gives the work again:

| The soldier                     | The command                                                                |
| ------------------------------- | -------------------------------------------------------------------------- |
| has a task                      | `agents-army task return <id>`, and then `agents-army task start <id>`     |
| is another worker or lieutenant | `agents-army open` with a brief                                            |
| has another rank                | `agents-army open` with `--new`, and with a brief where the caller has one |

Where no event and no start gave the program the id of the conversation, it has nothing to continue. The same holds where the profile has no `resume`. If the program never gave the text of the first message away, and no event showed a turn, the restart starts a new conversation with that message, and the output says that the earlier one does not go on. A notice gives no text away. In each other case, the program refuses the restart before it ends the agent, and the error names the same commands. Two soldiers with nothing to continue still start a new conversation, because they go on from a handoff, which is then the first message: one whose refresh waits, and one with a ready handoff for a restart of the host that it did not get yet.

#### Scenario: The user trusts the hook too late

- GIVEN a worker in Codex whose user went on with no trust in the hook
- WHEN the user trusts the hook and restarts the worker
- THEN a new conversation starts in the same tab, and the worker gets its rules and then its brief

#### Scenario: Nobody knows the conversation of a worker

- GIVEN a worker whose agent gives no id of its conversation, and to which the program gave its brief
- WHEN the user restarts it
- THEN the command is refused, the agent runs on, and the error names the commands that give the work again

#### Scenario: A soldier that never got its brief

- GIVEN a worker whose plugin did not report, and that never had a turn
- WHEN the user corrects the cause and restarts the worker
- THEN a new conversation starts in the same tab, and the worker gets its brief

#### Scenario: Nothing shows whether a turn took place

- GIVEN a worker whose profile has no `conversation.files`, and whose agent ended in the middle of its first turn
- WHEN the user restarts it
- THEN the program continues the same conversation, and starts no new one

#### Scenario: The rules of a rank changed

- GIVEN the user changed a rule of the rank captain
- WHEN the user restarts `captain-shop`
- THEN it has the new rule, and its tab is where it was

#### Scenario: An editor beside the agent

- GIVEN an editor with unsaved text that the user opened beside `captain-shop`, in the same tab
- WHEN the user restarts `captain-shop`
- THEN the captain runs again, and the editor runs on with its text

Verify: `cargo nextest run --test acceptance -E 'test(=closing::restart_keeps_the_place)'`

### `closing:each-close-is-recorded` — Each close leaves one line

When a soldier closes, the program MUST record its name, the action, the caller, the reason, the authorization, and the time, and print that line.

The line of a refresh stands in the first message of the next generation.

#### Scenario: A soldier disappeared from the list

- GIVEN the general retired `captain-shop` yesterday
- WHEN the user runs `agents-army list --closed`
- THEN the line names the general, the authorization, and the time

Verify: `cargo nextest run --test acceptance -E 'test(=closing::each_close_is_recorded)'`

### `closing:prune-archives-ended-soldiers` — A prune archives the soldiers that ended

When the user or the general runs `agents-army prune`, the program MUST archive each soldier whose agent no longer runs, and print one line for each.

It also prints one line for each soldier that moves, by `chain:orphan-moves-to-allowed-superior`, with its new superior. With `--dry-run`, it prints the same lines as a preview and changes nothing.

| What the soldier held                                  | After the prune                                                                                                                                                         |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a question with its answer, not closed                 | stays in the sent box, and the soldier finds it there after `agents-army resume`                                                                                        |
| a question with no answer                              | stays in the inbox, and its answer waits until `agents-army resume`                                                                                                     |
| a script that waits, is queued, is held, or is blocked | stays in its state, the user can start one that waits, and its result waits until `agents-army resume`                                                                  |
| a script that ended                                    | stays until its soldier cleans it up                                                                                                                                    |
| a script that runs                                     | runs on, and its result waits until `agents-army resume`                                                                                                                |
| a task in `doing`                                      | `todo` again, except with a damaged history, by `tasks:history-keeps-each-change`, or with a task file that cannot change, by the interface contract of `SPEC-tasks.md` |
| a task in `review`                                     | stays for its owner                                                                                                                                                     |
| a task file                                            | stays in the archive, where its superior reads it with `--owner`                                                                                                        |
| a handoff for a restart of the host                    | stays, and the recovery brings the soldier back, by `recovery:user-starts-the-recovery`                                                                                 |

Every soldier can run the preview. A prune by another soldier than the general is refused, and the error names the user, the general, and the preview. An archived soldier can come back with `agents-army resume`, with its task file.

#### Scenario: Three terminals closed last week

- GIVEN three ended workers with tasks in `doing`, one of which also has an open question, and one a handoff for a restart of the host
- WHEN the user runs `agents-army prune`
- THEN all three are archived, their tasks are `todo`, and the dashboard still shows the question and the handoff

#### Scenario: A captain looks first

- GIVEN a captain, and an ended worker of another captain
- WHEN the captain runs `agents-army prune --dry-run`, and then `agents-army prune`
- THEN the first command names the worker, the second one is refused, and nothing changes

Verify: `cargo nextest run --test acceptance -E 'test(=closing::prune_archives_ended_soldiers)'`

### `closing:empty-session-is-kept` — An empty session closes only on a choice of the user

When the last soldier of a session closes and the session is empty, the program MUST keep the session, and ask the user with one decision of the program itself whether to close it.

A session is empty when nothing runs there except an idle shell or the empty editor of the program. Where something else runs, no question comes, and the output of the close names it. The question comes only after the close, never before it. The decision has the options 1, close, and 2, keep. The question names the project, and the desktop where a desktop profile is set. At the answer 1, the program looks at the session again. If something runs there now, it closes nothing and names it. No soldier opens in the session between this look and the close: an opening that comes then waits, and gets a new session when this one closed. A prune that archives the last soldier of the session counts as such a close.

The user can also close such a session with a command, by the same check, and no question about it stays open or comes later:

- `agents-army retire <soldier> --session` retires the soldier and then closes its session.
- `agents-army session close <soldier>` closes only the session, also after the soldier ended or retired.

If the session is not empty, it stays, and the output names each soldier and each other program that keeps it open. A soldier can use neither of the two.

#### Scenario: An editor with a file

- GIVEN the question about an empty session, and a file that the user opened in its editor since then
- WHEN the user answers that the session can close
- THEN it stays, and the item names the editor

#### Scenario: A server runs in the session

- GIVEN a session with one soldier, and a web server that the user started in the first tab
- WHEN the soldier retires
- THEN no question comes, and the output names the web server

#### Scenario: The user closes both at once

- GIVEN a session with one idle soldier and an idle shell
- WHEN the user runs `agents-army retire captain-shop --session`
- THEN the soldier retires after its report, the session closes, and no question comes

Verify: `cargo nextest run --test acceptance -E 'test(=closing::empty_session_is_kept)'`
