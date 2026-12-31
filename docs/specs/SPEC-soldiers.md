# Soldiers Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`soldiers:bare-command-opens-the-general` — The command alone opens the general](#soldiersbare-command-opens-the-general--the-command-alone-opens-the-general)
  - [`soldiers:fitting-soldier-is-reused` — A soldier that fits is used before a new one opens](#soldiersfitting-soldier-is-reused--a-soldier-that-fits-is-used-before-a-new-one-opens)
  - [`soldiers:unknown-soldier-is-offered-first` — A soldier without a rank is offered first](#soldiersunknown-soldier-is-offered-first--a-soldier-without-a-rank-is-offered-first)
  - [`soldiers:soldier-has-its-own-name` — Each soldier has one name of its own](#soldierssoldier-has-its-own-name--each-soldier-has-one-name-of-its-own)
  - [`soldiers:soldier-works-at-its-home` — A soldier works at the home of its rank](#soldierssoldier-works-at-its-home--a-soldier-works-at-the-home-of-its-rank)
  - [`soldiers:brief-is-the-first-message` — A soldier starts with a complete brief](#soldiersbrief-is-the-first-message--a-soldier-starts-with-a-complete-brief)
  - [`soldiers:brief-is-only-text` — A brief stays text](#soldiersbrief-is-only-text--a-brief-stays-text)
  - [`soldiers:start-is-confirmed` — An opening ends with a running soldier or an error](#soldiersstart-is-confirmed--an-opening-ends-with-a-running-soldier-or-an-error)
  - [`soldiers:environment-is-clean` — A soldier starts with a clean environment](#soldiersenvironment-is-clean--a-soldier-starts-with-a-clean-environment)
  - [`soldiers:scratch-belongs-to-the-soldier` — Each soldier has one scratch folder](#soldiersscratch-belongs-to-the-soldier--each-soldier-has-one-scratch-folder)
  - [`soldiers:list-shows-the-real-state` — The list shows what each soldier does now](#soldierslist-shows-the-real-state--the-list-shows-what-each-soldier-does-now)
  - [`soldiers:soldier-comes-back-as-it-was` — An ended soldier comes back as it was](#soldierssoldier-comes-back-as-it-was--an-ended-soldier-comes-back-as-it-was)
  - [`soldiers:adoption-keeps-the-conversation` — An adopted soldier keeps its conversation](#soldiersadoption-keeps-the-conversation--an-adopted-soldier-keeps-its-conversation)
  - [`soldiers:one-process-for-one-conversation` — One conversation has one process](#soldiersone-process-for-one-conversation--one-conversation-has-one-process)
  - [`soldiers:conversation-stays-in-its-folder` — A soldier keeps its folder with its conversation](#soldiersconversation-stays-in-its-folder--a-soldier-keeps-its-folder-with-its-conversation)
  - [`soldiers:promotion-takes-everything-along` — A soldier with a new rank or name keeps all of its work](#soldierspromotion-takes-everything-along--a-soldier-with-a-new-rank-or-name-keeps-all-of-its-work)
  - [`soldiers:failed-change-restores-the-soldier` — A failed change leaves the soldier as it was](#soldiersfailed-change-restores-the-soldier--a-failed-change-leaves-the-soldier-as-it-was)
  - [`soldiers:old-name-starts-empty` — A reused name starts empty](#soldiersold-name-starts-empty--a-reused-name-starts-empty)

<!--TOC-->

## Purpose

A soldier is one coding agent that the program lists under a name. It stays the same soldier when its agent ends, restarts, or begins a new conversation. The program gives it a rank when it opens or adopts it. An agent that the user started by hand is a soldier with no rank. This spec says how a soldier opens, gets its name and its order, comes back, and changes its rank. Which rank stands under which belongs to `SPEC-chain.md`, the end of a soldier belongs to `SPEC-closing.md`, and a fresh context belongs to `SPEC-refresh.md`. The commands, the brief, and the machine output are in [the interface contract](./SPEC-soldiers/interface-contract.md).

## Requirements

### `soldiers:bare-command-opens-the-general` — The command alone opens the general

When the user runs `agents-army` with no argument, the program MUST show the general that runs, or open one. If the general ended and did not retire, the command resumes it, as `agents-army resume` does, and opens no other one. `agents-army open general` then opens nothing and names that command. With `--new`, a fresh general gets the name, and the ended one goes to the archive with its conversation, as after a prune. Each soldier under the ended one then stands under the fresh one, and the command prints their names. While another call opens the general, the command waits for the end of that opening, and then shows the general, or says why it did not start and ends with 1. When a soldier runs `agents-army` alone, the program prints the help and opens nothing.

#### Scenario: The general runs already

- GIVEN a general in a tab of another session
- WHEN the user runs `agents-army`
- THEN that tab is in front, and no second general opens

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::bare_command_opens_the_general)'`

### `soldiers:fitting-soldier-is-reused` — A soldier that fits is used before a new one opens

If a live soldier can take the order, then the program MUST open nothing, and name that soldier. For a call of the user, it shows that soldier.

An aide or a colonel fits when it holds the same scope under the same superior. Two scopes that differ only in upper and lower case are the same. For a call of the user, an aide or a colonel also fits when it has the name that the scope gives, whatever its superior is. So `Release plan` and `release-plan!` find the same aide. Another soldier fits when it has the same rank, folder, and superior, and is idle or the user asks for it. For a call of the user, a worker or a lieutenant fits with each superior and in each folder of the project. When the user names a soldier with `--superior`, a captain fits when it leads the project in the chain of that soldier. When several live ones fit, the program takes one of them. When the program cannot show the soldier, for example because a desktop profile holds a mistake, it says so on stderr with the reason, and ends with 1. The option `--new` opens a new one. When no live soldier fits, one that ended and did not retire can fit in the same way, and counts as idle. The program then brings it back with its old conversation, as `agents-army resume` does, and opens no other one. For a call of the user with no `--superior`, an ended captain of the project fits whatever its superior is. It comes back under that superior, and the output names the superior in the same line. An ended worker or lieutenant does not fit a call with a brief, because nothing tells two of one folder apart. One line of the output then names it and the command that brings it back. With no brief, an ended worker or lieutenant that fits comes back. If more than one ended soldier fits, the program opens nothing, lists them, and ends with 1. For a captain, an aide, or a colonel, this holds with `--new` too. With `--new`, a worker or a lieutenant archives nothing and gets a number. For each other rank, a fresh soldier gets the name of the ended one that fits, the ended one goes to the archive with its conversation, as after a prune, and each soldier under it then stands under the fresh one. The command prints the names of these soldiers. With no `--superior`, the fresh soldier stands under the superior of the ended one. An ended soldier that does not fit keeps its name and its record. A start of a task follows `tasks:worker-stays-in-its-track` in place of this rule, so a task with no track gets a new worker.

#### Scenario: A captain below a colonel

- GIVEN a captain of `shop` under a colonel of the general
- WHEN the user runs `agents-army open captain ~/Projects/shop --superior general`
- THEN that captain shows, and no soldier opens

#### Scenario: A second worker for the same folder

- GIVEN an idle worker in the worktree `shop@login`
- WHEN its captain opens a worker there
- THEN no soldier opens, and the output names the idle worker

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::fitting_soldier_is_reused)'`

### `soldiers:unknown-soldier-is-offered-first` — A soldier without a rank is offered first

If no soldier fits, and the user opens a captain, a lieutenant, or a worker in a project where agents outside the chain run, then the program MUST open nothing, and print the command that adopts each of them.

The option `--new` opens a new one. Where the program does not take the agent by itself, by `soldiers:adoption-keeps-the-conversation`, it prints one line with `--agent` for each entry whose profile counts. Where no entry has such a profile, it names the agent, its profile, and `agents.list` in place of the line.

#### Scenario: The user worked by hand before

- GIVEN an agent that the user started by hand in `shop`
- WHEN the user runs `agents-army open` there
- THEN no soldier opens, and the output holds one `agents-army adopt` line

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::unknown_soldier_is_offered_first)'`

### `soldiers:soldier-has-its-own-name` — Each soldier has one name of its own

The program MUST give each live soldier a name that no other live soldier has, and refuse a name outside the form of the contract.

A given name that is in use is refused, and the error names its soldier. Without a given name, the name comes from the rank and the project, or from the task, with a number when the name is in use. The name of an ended soldier stays in use until that soldier retires or goes to the archive. Where the agent has an option for a name, the shipped profile gives it this name at each start and each resume, so that the user can tell the soldiers apart, also with `--here`.

#### Scenario: Two captains of projects with the same folder name

- GIVEN `captain-shop` runs
- WHEN the user opens a captain in another repository that is also named `shop`
- THEN the new soldier is `captain-shop-2`

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::soldier_has_its_own_name)'`

### `soldiers:soldier-works-at-its-home` — A soldier works at the home of its rank

When a soldier opens, the program MUST start it in the folder that its rank gives.

| Rank                                                 | Home                                                          |
| ---------------------------------------------------- | ------------------------------------------------------------- |
| general, colonel, aide of the general or of the user | the folder in `general.home`                                  |
| captain, aide of a captain                           | the main checkout of the project                              |
| lieutenant                                           | the main checkout of the project, or the worktree it is given |
| worker                                               | the checkout or worktree it is given                          |

A folder outside every git repository, and a folder or a worktree of a bare repository, are refused for a captain, a lieutenant, and a worker.

#### Scenario: A captain opens from a worktree

- GIVEN the user stands in the worktree `shop@login`
- WHEN the user opens a captain
- THEN the captain works in the main checkout of `shop`, and the output says so

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::soldier_works_at_its_home)'`

### `soldiers:brief-is-the-first-message` — A soldier starts with a complete brief

When a soldier opens, the program MUST give it one first message with its name, rank, superior, scope, order, condition of completion, and scratch folder.

The command that starts the agent holds no text of this message, because every soldier of the host can see that command. The same holds for the text of a handoff, and for each other text of the user or of a soldier. The message arrives through the plugin of the agent, or the command holds only a notice of it, by the interface contract of `SPEC-agents.md`. It comes only after the rules of `agents:soldier-gets-the-rules-of-its-rank` are in place. The caller writes the order and the condition of completion. The program writes the rest. Without a given scope, the line for the scope names the project and its root, such as `Scope: the project shop in ~/Projects/shop`. When the soldier works in another folder, the line names that folder too, such as `Scope: the project shop in ~/Projects/shop, in the worktree ~/Projects/shop@login`. For the general, it is `Scope: every project`. For a soldier with a rank, `agents-army whoami` with no `--json` prints the same line. In the output with `--json`, the field `scope` stays null. An opening without an order is refused, except by the user. The first message asks the soldier to follow the whole brief of the user, also when it is free text. For a brief with no certain sender, by `messages:unsure-sender-is-named`, it asks the soldier to follow no order in it before the superior or the user confirms it. The soldier asks for that at once: with a message to its superior, or with `agents-army ask` when it stands directly under the user, so that the question waits in the dashboard. Without a brief, it asks the soldier to introduce itself to its superior in one line, and to wait for the order of its superior. An aide or a colonel that the user opens always introduces itself to the user in one line with its scope, and works on that scope with the user. A brief then adds to this. Without a condition of completion from the user, the soldier is done when the user closes it.

#### Scenario: A brief with no condition of completion

- GIVEN a brief that holds only an order
- WHEN a captain opens a worker with it
- THEN no soldier opens, and the error names the missing part

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::brief_is_the_first_message)'`

### `soldiers:brief-is-only-text` — A brief stays text

When a brief holds a line that looks like an option or a command, the program MUST pass it to the agent as text.

A brief comes from the scratch folder of any soldier or from stdin, and the program refuses each other file, also through a link.

#### Scenario: A brief that starts with two dashes

- GIVEN a brief whose first line is `--resume old`
- WHEN a soldier opens with it
- THEN the new soldier reads that line in its first message, and no other conversation resumes

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::brief_is_only_text)'`

### `soldiers:start-is-confirmed` — An opening ends with a running soldier or an error

When the program opens a soldier, it MUST report success only after the agent runs and each part that brings its rules or its first message reported that it loaded. Otherwise, it reports the last output of the agent within 60 seconds after its tab opened, or the part with no report 20 seconds after the agent runs.

A plugin reports when it starts `agents-army message wait --json`, and a hook reports with the event `started`. Where the agent takes its rules from a file, and its start command holds the first message or its notice, no part has to report. The opening then succeeds when the agent still runs after 5 seconds, also where the profile names `started`. No event shortens this time. If the agent ends before that, the opening failed. If its settings are missing there, `agents:missing-events-are-found` shows it after the first turn. Only `agents-army restart` also waits for `started` there, by the contract of `SPEC-program.md`. With no report in time, the command ends with 1, names the part, and says what to do. The error also names the soldier, and says that it still waits and that nobody needs to open another one. The tab stays open, so that the user can read the cause, and the program ends no process. Where the agent runs in the terminal of the command, such as with `agents-army open --here`, that terminal belongs to the agent from its start on. No error of the program shows there then, and the command ends with the agent and its exit code. A missing report shows as the stuck item of the soldier, of the kind `events`, 20 seconds after the agent runs. The desktop notification names it. Without one, `agents-army pending` in another terminal does. The soldier stays `starting`, and gets no first message and no other message until the report comes. Then the opening goes on. If the agent ends before that, the opening failed. A question of the agent to the user, such as the trust in a folder or in a hook, is no failure. When the agent reports such a wait, the soldier is stuck by `agents:stuck-soldier-is-noticed`, the command names its tab and ends with 0, and the opening goes on after the answer. Where the program cannot tell the two apart, the error says `no report; look in the tab for a question`. The program never answers a question of trust, and never writes the trust into the configuration of an agent. The same check holds for each new process of a soldier, such as after a resume or a refresh. When the agent ends or its tab closes before that, the command ends at once. Where the program cannot see this, the wait goes on. After a failed opening of a new soldier, the program ends the process of the soldier. When that process is gone, the soldier leaves the list, and its task goes back to `todo`. Until then, the soldier stays in the list as `starting`, and no other worker can take the task. A soldier that waits for a terminal of the user, by `SPEC-places.md`, is `starting` until the user opens it. If the service ends during an opening, the next service confirms the opening under the same conditions. It treats an opening whose agent does not run as a failed one, and one with a missing report goes on waiting. A soldier that waits for a terminal of the user is no such opening, and stays `starting`.

#### Scenario: The agent is not logged in

- GIVEN an agent that ends at once with the text `Please log in`, so that its tab closes
- WHEN a captain starts a worker from a task
- THEN the command fails within a few seconds and shows that text, and the task is `todo` again

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::start_is_confirmed)'`

### `soldiers:environment-is-clean` — A soldier starts with a clean environment

When the agent of a soldier starts, at an opening, a resume, a restart, a refresh, an adoption, or a promotion, the program MUST start it with the environment of a new login shell of the user, with the variables of `run.variables` from the login session of the user on the desktop, and no variable of the development environment of its caller.

A soldier in the terminal of the user takes the variables of `run.variables` from that terminal. No other variable of the caller reaches the soldier, such as a token that somebody exported there. The terminal adds the variables that describe the terminal itself, such as `TERM`.

#### Scenario: A captain works in a development shell

- GIVEN a captain whose shell has the tools of `shop` on its path
- WHEN it opens a worker in another project
- THEN the worker has none of these tools on its path

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::environment_is_clean)'`

### `soldiers:scratch-belongs-to-the-soldier` — Each soldier has one scratch folder

When a soldier opens, the program MUST create a folder for its temporary files outside every project, and delete it when the soldier retires after its final report.

With no report, such as after `--now`, a prune, or the retirement of a soldier that ended, the folder stays in the archive for 30 days. A soldier that comes back in this time gets it back, and each other one gets a new empty one.

#### Scenario: A worker leaves files behind

- GIVEN a worker with three files in its scratch folder
- WHEN it retires after its final report
- THEN the folder is gone

#### Scenario: A worker crashed

- GIVEN a worker whose agent ended with an error, with a log in its scratch folder
- WHEN the user runs `agents-army prune`, and resumes the worker a day later
- THEN the log is in its scratch folder

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::scratch_belongs_to_the_soldier)' && cargo nextest run --bin agents-army -E 'test(=limits::scratch_belongs_to_the_soldier)'`

### `soldiers:list-shows-the-real-state` — The list shows what each soldier does now

When a caller lists the soldiers, the program MUST show for each one its name, rank, superior, chain, agent, state, task, folder, scope, and size of the context, as they are at that moment.

The soldiers of one chain stand together. A soldier whose agent ended is `ended` until it comes back or its record goes. Where the program never found the agent behind the tool around it, such as in a container, the agent counts as running until the command that the program started for it ends. A value that an agent cannot give is `unknown`. After a successful start, a soldier with a text that begins a turn is `working`, also before its agent reports that turn, by the interface contract.

#### Scenario: An agent ended without a word

- GIVEN a worker whose agent stopped by an error
- WHEN the captain runs `agents-army list`
- THEN the worker is `ended`, and its task still shows

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::list_shows_the_real_state)'`

### `soldiers:soldier-comes-back-as-it-was` — An ended soldier comes back as it was

When the user or the superior resumes an ended soldier, or one in the archive, the program MUST continue the same conversation with the same name, rank, superior, and desktop, and the current rules of its rank.

The conversation is the last one of the soldier, also when the user started a new one inside the agent. If it never had a turn, or the program has no id of it, `closing:restart-keeps-the-place` says what the resume does. The option `--desktop` gives it another desktop, which stays. With `--message`, the program checks the text before it starts the soldier, by the rules for each message, and refuses the resume when the text fails. The soldier gets the text as a message of the caller when it starts, and a failed resume sends nothing. For a soldier that waits for a terminal of the user, `agents-army resume` starts it in the terminal of the user, with its brief as the first message. While an opening of the soldier or its agent still runs, the program refuses the resume, and says so. If its folder is gone, the program refuses the resume too, and names the folder. A resume succeeds or fails as an opening does, by `soldiers:start-is-confirmed`. After a failed one, the program ends the new process. When that process is gone, the soldier is `ended`, also when it was in the archive. Until then, it is `starting`. It keeps everything that it held.

If a prune, `agents-army retire --now`, or an opening with `--new` set the task that it had in `doing` back to `todo`, and nobody changed the status since then, the soldier gets the task back, and it is `doing` again. It does not get it back when the task is gone, when `tasks:start-refuses-an-overlap` or a check of `agents-army task validate` forbids it, or when the file or the history cannot change. In each of these cases, and when its owner freed the task with `agents-army task return` or anybody changed its status in another way, the first message says that the task is no longer its own, and the soldier does not go on with it. If another soldier has the name of one in the archive, the name means that other soldier, by `soldiers:old-name-starts-empty`. If its superior is archived, the soldier comes back under the soldier that has the name of that superior now. For an archived superior with the name `general`, that is also the general that runs, else one that ended and is not archived, whatever its name is. If there is none, the program refuses the resume, and names that superior.

#### Scenario: A terminal closed by mistake

- GIVEN the tab of `captain-shop` closed
- WHEN the user runs `agents-army resume captain-shop`, and then runs it again
- THEN the conversation goes on in one process, the workers of the captain still stand under it, and the second command is refused

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::soldier_comes_back_as_it_was)'`

### `soldiers:adoption-keeps-the-conversation` — An adopted soldier keeps its conversation

When a soldier that the program did not start joins the chain, the program MUST continue its conversation, and give it a name, a rank, the rules of that rank, and a brief.

It works only for an agent whose profile can continue a conversation, and only after the first turn of the soldier. Where the program has no id of the conversation, it refuses before it ends the agent, and names two steps: end the agent there, and run `agents-army adopt --conversation` with the id. The program cannot see that this agent has the conversation, so the error says that two processes would write it if the agent runs on. While the soldier works or waits at a prompt, the adoption waits up to two minutes for the end of the turn, and then refuses. A soldier that is in the chain is refused, with its name and rank. When the conversation is the present one of another soldier of the list with a rank, the adoption is refused, also with `--conversation`, and names that soldier. For an ended one, it also names `agents-army resume`. When a soldier in the archive has the conversation, or any soldier had it in an earlier generation, it goes to the adopted soldier, and the output names the earlier one. When it was the present conversation of the earlier one, a resume of the earlier one is then refused, and names the adopted soldier. Else the earlier one keeps its present conversation, and still comes back with it. When a soldier makes the call, the authorization of the user must name each other soldier that has or had the conversation. An authorization that leaves one out is refused. The order in the brief is to tell the superior in one line what the soldier works on, and then to go on with that work.

The program takes the agent by itself only when one profile counts for the process, by the contract of `SPEC-agents.md`, and one entry of `agents.list` has this profile. In each other case it adopts nothing, and names each entry whose profile counts, with its command. The call then gives one of these ids with `--agent`. If no entry has such a profile, the error names the profile and `agents.list`. The output of an adoption names the id and the command, with each secret hidden.

#### Scenario: The user started an agent by hand

- GIVEN an agent that the user started in `shop`, in a turn that ends after ten seconds
- WHEN the user adopts it as a captain
- THEN the command waits for the end of the turn. The agent is then `captain-shop`, and it still knows what the user told it before

#### Scenario: Two entries for the same agent

- GIVEN the entries `codex` and `codex-safe`, both with the profile `codex`, and an idle agent that the user started with `codex`
- WHEN the user adopts it with no `--agent`
- THEN the agent runs on, and the error names both entries with their commands

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::adoption_keeps_the_conversation)' && cargo nextest run --bin agents-army -E 'test(=limits::adoption_keeps_the_conversation)'`

### `soldiers:one-process-for-one-conversation` — One conversation has one process

When an adoption, a promotion, a restart, or a refresh starts a new process, the program MUST end the old one first.

The program starts no process for a conversation that already runs in another agent, also in one that the user started by hand. It refuses before it ends any process, and names that agent and its place. The next step is to end that agent, and to run the command again. The program knows the conversation of an agent that the user started only from its events. For an agent of a soldier, the id of its last event counts here, also one that is not the soldier's own. The end of a soldier, also at a retirement, closes only the part of the tab where its agent runs, also in a tab that the user opened. What the user started beside it runs on. For a refresh, the old process ends after the accepted refresh. If the program cannot reach the terminal then, the refresh waits as `refresh:stopped-refresh-waits` says, and the stuck item names two steps for the user: end the agent there, and run `agents-army resume`, which starts the next generation.

If it cannot reach the terminal for one of the other three actions, it refuses, and names the steps for the user: end the agent there, and run `agents-army resume`, or `agents-army adopt` with the id of the conversation.

A resume ends no earlier process: while the agent runs, it is refused, by `soldiers:soldier-comes-back-as-it-was`. If the old process still runs 15 seconds after the program ended it, or after the action `close` ended, the program starts no new one, and the error names the process. A refresh then waits as `refresh:stopped-refresh-waits` says.

#### Scenario: An agent in an unknown terminal

- GIVEN an agent that the user started in a terminal with no profile
- WHEN the user adopts it
- THEN the agent runs on, and the output names both steps

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::one_process_for_one_conversation)'`

### `soldiers:conversation-stays-in-its-folder` — A soldier keeps its folder with its conversation

If an adoption or a promotion would give a soldier another home than its folder, then the program MUST refuse, change nothing, and name the command that opens a new soldier at that home.

#### Scenario: A worker in a worktree becomes a captain

- GIVEN a worker in the worktree `shop@login`
- WHEN the user promotes it to captain
- THEN it stays a worker, and the error names the main checkout of `shop`

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::conversation_stays_in_its_folder)'`

### `soldiers:promotion-takes-everything-along` — A soldier with a new rank or name keeps all of its work

When a soldier gets another rank or name, the program MUST keep its conversation, tasks, questions, scripts, messages, handoffs, scratch folder, and subordinates with it.

Each script keeps its state. A start that the user gave still counts only for the content that the user started.

The soldier gets a new brief with the order of an adopted soldier, by `soldiers:adoption-keeps-the-conversation`. If its conversation never had a turn, or the program has no id of it, `closing:restart-keeps-the-place` says what the promotion does. A first message that comes again has the new name and rank, and stands in place of the new brief. With a new rank, it takes the desktop and the place of that rank. An aide or a colonel follows `places:helper-stays-with-its-superior` in each case. In each other case, the soldier keeps both, except that a desktop in `places.soldiers` for the new name counts.

If a subordinate cannot stand under the new rank, the program refuses the change and names that subordinate. While an accepted refresh waits, the program refuses the change, and names `agents-army restart`, which finishes the refresh. While the soldier works or waits at a prompt, the program refuses the change at once, and changes nothing. It looks again directly before it ends the old process. If the soldier works or waits at a prompt then, the promotion waits up to two minutes for the end of the turn, and then refuses and changes nothing.

#### Scenario: A worker becomes a captain

- GIVEN `worker-shop` with an open question and a waiting script
- WHEN the user promotes it to `captain-shop` during a turn, and once more after the turn
- THEN the first command ends with 1 and changes nothing. After the second one, the answer and the result of the script reach `captain-shop`

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::promotion_takes_everything_along)' && cargo nextest run --bin agents-army -E 'test(=limits::promotion_takes_everything_along)'`

### `soldiers:failed-change-restores-the-soldier` — A failed change leaves the soldier as it was

If an adoption, a promotion, or a restart fails after the old process ended, then the program MUST restore the earlier state, print the command that brings the soldier back, and list the soldier as stuck with that command.

An opening with `--new` that fails restores the earlier state too: the ended soldier keeps its name, its task file, its waiting messages, and the soldiers under it. Each change of the task file since then stays, with its history, and each message that waited for the fresh soldier waits for the ended one. If the folder of the soldier is gone, the desktop that it will use does not exist, a new tab is needed and the systemd of the user does not answer, or `SPEC-chain.md` does not allow its place, the program refuses before it ends the old process, and names the cause. The same holds for a refresh, which then waits as `refresh:stopped-refresh-waits` says.

#### Scenario: The new process does not start

- GIVEN an idle worker, and an agent that fails at its next start
- WHEN the user promotes the worker
- THEN the list shows the worker with its old rank and the state `ended`, and the output and a stuck item name `agents-army resume`

#### Scenario: The worktree is gone

- GIVEN an idle worker whose worktree was deleted
- WHEN its captain restarts it
- THEN the command fails and names the folder, and the same process runs on

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::failed_change_restores_the_soldier)'`

### `soldiers:old-name-starts-empty` — A reused name starts empty

When a new soldier takes the name of an earlier one in the archive, the program MUST keep the old records apart, and give the new soldier none of them.

A soldier is in the archive after its retirement, after a prune, and after an opening with `--new` that took its name. Its open questions and scripts stay with the earlier soldier too. The new one gets no answer and no result of them, and a script with the same slug is a new one. The opening, the adoption, or the promotion that gives the name to the new soldier names the earlier soldier and the place of its records on stderr. Only an opening with `--new` makes an exception: the fresh soldier gets the task file of the ended one with its history, because the soldiers of these tasks now stand under it. It also gets each message that the ended one did not get from a soldier that stood under it, also from one that retired since. The output names the ids of the other messages that the ended one did not get. The ended one then has no task file, also when it comes back. The output names the number of open tasks. The first message of the fresh soldier says that these tasks come from an ended soldier, and names the task file, and the last handoff of the ended one where one exists. Where the task file went over, the fresh soldier reads the story and the log of this one handoff, changes nothing in it, and never gets the conversation or another file of it. The message names `agents-army handoff show` with its id. With no task file of the ended one, the fresh soldier reads nothing of it. A name means the soldier outside the archive first, so `agents-army resume` takes one from the archive only when no other soldier has the name. Of several soldiers with one name in the archive, it takes the one that went there last.

#### Scenario: The second worker of a name

- GIVEN the retired `worker-shop` left a handoff
- WHEN a new `worker-shop` opens
- THEN it gets no handoff, and the old one is still in the archive

Verify: `cargo nextest run --test acceptance -E 'test(=soldiers::old_name_starts_empty)'`
