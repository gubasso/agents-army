# Agents Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`agents:profile-adds-an-agent` — An entry and a file add an agent](#agentsprofile-adds-an-agent--an-entry-and-a-file-add-an-agent)
  - [`agents:command-comes-only-from-the-list` — Only the list says what starts](#agentscommand-comes-only-from-the-list--only-the-list-says-what-starts)
  - [`agents:agents-mix-in-one-chain` — One chain can hold several agents](#agentsagents-mix-in-one-chain--one-chain-can-hold-several-agents)
  - [`agents:soldier-gets-the-rules-of-its-rank` — Each agent gets the rules of the rank](#agentssoldier-gets-the-rules-of-its-rank--each-agent-gets-the-rules-of-the-rank)
  - [`agents:own-sandbox-is-tested` — An agent starts only when its commands reach the service](#agentsown-sandbox-is-tested--an-agent-starts-only-when-its-commands-reach-the-service)
  - [`agents:command-works-without-an-event` — Every feature has a command](#agentscommand-works-without-an-event--every-feature-has-a-command)
  - [`agents:gap-is-stated` — A missing ability is stated](#agentsgap-is-stated--a-missing-ability-is-stated)
  - [`agents:event-counts-for-its-own-soldier` — An event counts only for its own soldier](#agentsevent-counts-for-its-own-soldier--an-event-counts-only-for-its-own-soldier)
  - [`agents:missing-events-are-found` — A soldier without its events is found](#agentsmissing-events-are-found--a-soldier-without-its-events-is-found)
  - [`agents:settings-are-only-printed` — The settings of an agent are printed](#agentssettings-are-only-printed--the-settings-of-an-agent-are-printed)
  - [`agents:agent-is-tested` — A test shows what an agent can do here](#agentsagent-is-tested--a-test-shows-what-an-agent-can-do-here)
  - [`agents:stuck-soldier-is-noticed` — A soldier that waits for the user is noticed](#agentsstuck-soldier-is-noticed--a-soldier-that-waits-for-the-user-is-noticed)
  - [`agents:agents-stay-quiet` — The dashboard is the only one that notifies](#agentsagents-stay-quiet--the-dashboard-is-the-only-one-that-notifies)
  - [`agents:broken-profile-stops-only-itself` — A broken profile stops only its own agent](#agentsbroken-profile-stops-only-itself--a-broken-profile-stops-only-its-own-agent)

<!--TOC-->

## Purpose

How the program works with different coding agents in one chain. The configuration lists the agents that the user enabled, each with the command that starts it. A profile, one file for each kind of agent, says how to talk to it. What the program sets and checks of an agent has its limit in `program:agent-stays-as-configured`. How a soldier opens belongs to `SPEC-soldiers.md`, and what a sandbox around an agent must open belongs to `SPEC-sandbox.md`. The profile, the events, and the commands are in [the interface contract](./SPEC-agents/interface-contract.md).

## Requirements

### `agents:profile-adds-an-agent` — An entry and a file add an agent

When the user adds an agent to `agents.list`, or adds or replaces a profile in the configuration folder, the program MUST use it with no other change.

The program ships profiles for Claude Code, claude-session, Codex, codex-session, and pi. With no list, the only agent is `claude`, with the command `claude`.

#### Scenario: An agent that nobody knew

- GIVEN a new agent `robin` with arguments to start and to resume, and the name of its process
- WHEN the user writes `agents/robin.toml`, adds an entry with the id `robin` and the command `robin`, and opens a worker with `--agent robin`
- THEN the worker runs in `robin`, under its captain, with its brief

Verify: `cargo nextest run --test acceptance -E 'test(=agents::profile_adds_an_agent)'`

### `agents:command-comes-only-from-the-list` — Only the list says what starts

When the program starts an agent, it MUST take the command from the entry of that agent in `agents.list`, and from nowhere else.

The command can start any tool around the agent, such as a container or a sandbox, and the program does not need to know it. A profile adds only arguments, and the `args` of the entry are the arguments of the user for this agent. A key, an option, and a task name only the id of an entry, and the program refuses each other id and names the enabled ones. The program finds the command in the environment of `soldiers:environment-is-clean`, never with a value of the caller. Each soldier that can open another one can use each entry of the list, in each repository of the user. So a soldier in a sandbox can give work to an agent that reaches more than itself, and only the commands in the list limit that. A user who wants no agent outside a tool leaves that entry out.

A soldier keeps the id of its agent. Each new process of the soldier, such as after a resume, a restart, or a refresh, uses the present command of that entry. The keys that name an agent count only for a new soldier: `agents.default`, `ranks.<rank>.agent`, and `agent` of a project. Each other key counts for each new process. If the entry is gone, the program starts nothing, ends no process, and names the id and `agents.list`.

#### Scenario: An agent inside a tool of the user

- GIVEN an entry with the id `codex-safe`, the command `["cage", "run", "codex"]`, and the profile `codex`
- WHEN a captain opens a worker with `--agent codex-safe`
- THEN the program starts `cage run codex` with the arguments of the profile `codex`, and the worker gets its messages as in each other Codex

#### Scenario: A refresh of a soldier with its own agent

- GIVEN `agents.default` is `claude`, and a worker that opened with `--agent codex-safe`
- WHEN the worker refreshes
- THEN its next generation runs through the command of `codex-safe`

#### Scenario: A soldier asks for an agent outside the list

- GIVEN a list with only the entry `codex-safe`
- WHEN a captain opens a worker with `--agent claude`, and then starts a task that names `claude`
- THEN no soldier opens, and both errors name `codex-safe`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::command_comes_only_from_the_list)'`

### `agents:agents-mix-in-one-chain` — One chain can hold several agents

When a soldier opens, the program MUST take the agent from the option or the task, else from the rank in the project, else from the project, else from the rank, else from `agents.default`. Each of them names an entry of `agents.list`.

#### Scenario: Another agent for one task

- GIVEN a list with `codex` and `claude`, the workers of `shop` use `codex`, and the task `add-login` names `claude`
- WHEN the captain starts `add-login` and `fix-cart`
- THEN the first worker runs in `claude`, and the second one in `codex`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agents_mix_in_one_chain)'`

### `agents:soldier-gets-the-rules-of-its-rank` — Each agent gets the rules of the rank

When a soldier starts, resumes, or gets a new rank, the program MUST give its agent the common rules and the rules of its rank, in the way that the profile states, before its first turn.

No text of a rule stands in the command that starts the agent, as for the first message by `soldiers:brief-is-the-first-message`. The agent takes them from a file by an option, or a hook gives them at the start. Only the user can read this file. Where an answer of the hook cannot take the whole rules, their start arrives, and the soldier reads all of them with `agents-army whoami --rules` before it gets its first message. For a shipped profile whose hook gives the rules, the shipped rules of each rank always fit whole into one answer, with the two lines in front of them. A profile whose agent takes the rules from a file, such as the one of Claude Code or pi, has no such limit for them. The same way and the check of `soldiers:start-is-confirmed` hold after a resume, a restart, and a refresh. Each agent that got its rules from a hook has them in its conversation. So after a promotion, or after the user changed a rule or turned one off, the earlier rules stand there too. The first line in front of the present ones says that only these rules of the program count now, and no earlier one, also not one that is missing. A compaction can drop the rules. After each compaction, the program tells such an agent to read them again, by `refresh:compaction-gives-the-story-back`. `agents-army whoami --rules` prints the rules that the soldier got last, also after the user changed one.

#### Scenario: Two agents, one rank

- GIVEN a worker in `claude` and a worker in `pi`
- WHEN both run `agents-army whoami --rules`
- THEN both print the same rules, and each agent had them before its first message

#### Scenario: A new rank in the same conversation

- GIVEN a worker in Codex
- WHEN the user promotes it to a captain
- THEN the text with the rules of a captain starts with the line that says that its earlier rules no longer count

#### Scenario: A rule that the user turned off

- GIVEN a soldier in Codex, and a rule that the user turned off after its start
- WHEN the user restarts the soldier
- THEN the text of its rules does not hold this rule, and its first line says that a missing rule no longer counts

#### Scenario: Rules that are too long for a hook

- GIVEN an agent whose hook gives the rules, with a `message.longest` that is shorter than the rules of a captain
- WHEN the user opens a captain with that agent
- THEN the first line of the rules says how much is missing and names `agents-army whoami --rules`, and `agents-army message show` gives the first message only after that command

#### Scenario: An agent that reports only with a turn

- GIVEN a worker in Codex that ended in the middle of its work
- WHEN the user resumes it, and types nothing
- THEN the command succeeds, the worker has its rules, and it does not go on with its work until a message arrives

#### Scenario: The shipped rules grow

- GIVEN a change that makes the shipped rules of a captain longer than `message.longest` of the shipped profile `codex`
- WHEN the checks of the project run
- THEN a test fails, and names the rank, the profile, and both lengths

#### Scenario: Long rules and a plugin

- GIVEN an agent whose hook gives the start of rules that are too long, and whose plugin gives the first message
- WHEN a captain opens a worker with that agent, and nobody types anything
- THEN the plugin first gives a notice that names `agents-army whoami --rules`, and the first message comes after the worker ran it

#### Scenario: The plugin did not load

- GIVEN an agent that gets its first message through a plugin, and a plugin that does not load
- WHEN a captain opens a worker with that agent
- THEN the command ends with 1 and names the plugin, the tab stays open, and the worker has no first message

Verify: `cargo nextest run --test acceptance -E 'test(=agents::soldier_gets_the_rules_of_its_rank)'`

### `agents:own-sandbox-is-tested` — An agent starts only when its commands reach the service

Where a profile can run one command in the own sandbox of its agent, the program MUST test, before each start of that agent, that such a command reaches the service, and start nothing without a yes.

Each command of a soldier needs the service, so a soldier whose sandbox closes it can do no work. The test never looks at the name of a mode or at a file. A report of a hook is no proof, because a hook can run outside the sandbox. An opening without a yes ends with 1, opens no tab, and its task stays `todo`. The error keeps a no apart from a test with no answer, by the interface contract. `agents-army doctor agents` runs the same test with no start.

The test can say yes for a sandbox that a turn does not have. So where the agent gets only a notice of its first message, and the turn that began with this notice, or a later one, ends before the soldier read that message, the program lists the soldier as stuck, with the cause `this soldier did not read its brief: possibly its commands do not reach the service`. A turn that the user interrupted, or one that still waits for the user, does not count as ended. The item goes when the soldier reads the message, and when its process ends.

The same test runs before a resume, a restart, a refresh, an adoption, and a promotion, and before the old process ends. So a changed entry never costs a running soldier. Without a yes, the command is refused and the soldier runs on, and an accepted refresh waits as `refresh:stopped-refresh-waits` says. Until the next restart, each message reaches the soldier as usual, also one that the refresh kept until then. If a text of the user, a message, or an answer reaches the soldier in this time, the program asks it for its story again, as `refresh:stopped-refresh-waits` does after a sent text, before the refresh goes on.

#### Scenario: A Codex with its default sandbox

- GIVEN an entry `codex` with no `args`, and a Codex with its default sandbox
- WHEN a captain starts a worker with it from a task
- THEN no soldier opens, the task is `todo`, and the error names the setting that the test does not see in a file of Codex, and then the question on the commit with the setting for each answer

#### Scenario: A brief that nobody read

- GIVEN a Codex whose test said yes, and whose wrapper closes the service for each command of a turn
- WHEN a worker in it ends its first turn, and `agents-army message show` failed in that turn
- THEN the stuck item of the worker says that it did not read its brief, and it goes when the worker reads the brief later

#### Scenario: An adopted Codex reads its brief in its second turn

- GIVEN a Codex that the user started by hand
- WHEN the user adopts it, its first turn ends, and it reads its brief in the turn that began with the notice
- THEN no stuck item shows

#### Scenario: A changed entry does not cost a running soldier

- GIVEN an idle worker in Codex, and an entry that the user changed so that its sandbox closes the service
- WHEN the user restarts the worker
- THEN the command is refused with the same error, and the same process of the worker runs on

#### Scenario: A message while a refresh waits for the entry

- GIVEN a captain whose accepted refresh waits, because the test of its entry says no
- WHEN the user sends it `use the blue design`, corrects the entry, and restarts the captain
- THEN the captain gets the text at once and writes its story again, and the next generation starts from the new story

#### Scenario: A wrapper that does not know the word

- GIVEN an entry whose command is a wrapper that refuses the word `sandbox` with the exit code 2
- WHEN the user opens a captain with it
- THEN no soldier opens, and the error says that the command of the entry possibly does not pass `sandbox` on, with 2 and the last line of the wrapper

Verify: `cargo nextest run --test acceptance -E 'test(=agents::own_sandbox_is_tested)'`

### `agents:command-works-without-an-event` — Every feature has a command

The program MUST offer each feature that an event of an agent starts also as a command that a soldier or the user can run.

#### Scenario: An agent without an event at the end of a turn

- GIVEN an agent that reports nothing when its turn ends
- WHEN its soldier runs `agents-army refresh` after a passed handoff
- THEN the refresh goes on

Verify: `cargo nextest run --test acceptance -E 'test(=agents::command_works_without_an_event)'`

### `agents:gap-is-stated` — A missing ability is stated

Where an agent cannot do something that the program uses, the program MUST show it in `agents-army doctor agents`, with what happens in its place.

A value that the agent cannot give shows as `unknown`, and never as a guess.

#### Scenario: An agent that hides its context size

- GIVEN a profile with no way to read the context size
- WHEN the user runs `agents-army doctor agents`
- THEN the line names the missing size, and says that the notice about a large context does not come

Verify: `cargo nextest run --test acceptance -E 'test(=agents::gap_is_stated)'`

### `agents:event-counts-for-its-own-soldier` — An event counts only for its own soldier

When an agent that a soldier started inside its own work sends an event, the program MUST ignore it.

Some programs start the agent as their child. Where `process` of the profile names both programs, an agent directly below another one, with another program, therefore counts as the same agent until the outer one sent an event.

#### Scenario: A worker starts an agent for a small question

- GIVEN a worker whose shell command runs the same agent once, with the same settings
- WHEN that inner agent ends its turn
- THEN the worker is still `working`

#### Scenario: A soldier sends the start again

- GIVEN a worker whose profile holds `message.args` and a name in `message.variables`, and whose agent sent the event `started`
- WHEN the worker runs `agents-army event started` with another value of that variable, ends its turn, and then gets a message
- THEN the command of `message.args` runs with the first value

Verify: `cargo nextest run --test acceptance -E 'test(=agents::event_counts_for_its_own_soldier)'`

### `agents:missing-events-are-found` — A soldier without its events is found

When a process of a soldier runs for one turn and none of the events in its profile arrived from it, the program MUST list the soldier as stuck, and name `agents-army agent settings`, and `agents-army restart` for a soldier that started before its settings.

An event of an earlier process of the soldier does not count.

#### Scenario: The settings are not installed

- GIVEN an agent that takes its rules from a file and its first message from its start command, and whose settings do not call the program
- WHEN a worker in that agent ends its first turn
- THEN the stuck item names the agent and the command that prints the settings

Verify: `cargo nextest run --test acceptance -E 'test(=agents::missing_events_are_found)'`

### `agents:settings-are-only-printed` — The settings of an agent are printed

When a caller asks for the settings that an agent needs, the program MUST print them with the file where they belong, and change no file of the agent.

#### Scenario: A user with another configuration tool

- GIVEN a user who manages the files of the home folder with a tool
- WHEN the user runs `agents-army agent settings claude`
- THEN the output holds the text and the path, and the file is unchanged

Verify: `cargo nextest run --test acceptance -E 'test(=agents::settings_are_only_printed)'`

### `agents:agent-is-tested` — A test shows what an agent can do here

When the user or a soldier tests an agent, the program MUST open a trial soldier, try each ability that the profile states, print the result of each one, and close the soldier.

The trial soldier works in a new empty folder of the program. It opens in a tab, as each other soldier does, so the user can answer a dialog of the agent, such as a login. The tab closes at the end. The check of `soldiers:start-is-confirmed` holds for this soldier too, and a part with no report has the result `failed`.

#### Scenario: A new version changed an option

- GIVEN an entry `codex`, whose profile has a resume option that no longer exists in the installed agent
- WHEN the user runs `agents-army agent test codex`
- THEN the line for the resume fails and shows the error of the agent, and the other abilities have their own results

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agent_is_tested)'`

### `agents:stuck-soldier-is-noticed` — A soldier that waits for the user is noticed

When an agent waits at a permission prompt, a dialog, or a menu, the program MUST list its soldier as stuck with the kind of wait, and remove the item when the agent goes on.

The next event of the soldier that is not `needs_user`, or the end of its agent, shows that it goes on. Some agents send no event when the user leaves a prompt, such as with Esc. So where the profile has `status`, the program also asks the agent, and removes the item within 20 seconds after the agent no longer waits. If the agent reports a value of `status.idle`, its turn counts as ended, and its messages arrive as `messages:idle-soldier-wakes-up` says. With another value, the turn runs on. The program asks in the same way while an accepted refresh, a restart, a retirement, an adoption, or a promotion waits for the end of a turn, and before it refuses a promotion because a turn runs. Before one of these five ends an agent whose state shows as `unknown` after a start of the service, the program asks once too, where the profile has `status.idle`, and another value then counts as a running turn. It also asks in the same way while a report of `soldiers:start-is-confirmed` is missing, and there an idle agent still gets no message. Without a clear answer of the agent, the item stays, and only an event ends the turn.

#### Scenario: A permission in a hidden tab

- GIVEN a worker whose agent asks for a permission in a tab that nobody sees
- WHEN one second passes
- THEN the item is in the tab for stuck soldiers, with the kind `permission`

#### Scenario: The user leaves the prompt with Esc

- GIVEN a worker in Claude Code at a permission prompt, its item, and a message that waits for it
- WHEN the user presses Esc at the prompt and touches nothing more
- THEN the item is gone within 20 seconds, and the worker gets the message

Verify: `cargo nextest run --test acceptance -E 'test(=agents::stuck_soldier_is_noticed)'`

### `agents:agents-stay-quiet` — The dashboard is the only one that notifies

Where a profile can turn off the notifications of its agent, the program MUST turn them off for a captain, a lieutenant, and a worker, unless the configuration says otherwise.

#### Scenario: Ten workers end their turns

- GIVEN ten workers with the default configuration
- WHEN each one ends its turn
- THEN no agent shows a desktop notification

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agents_stay_quiet)'`

### `agents:broken-profile-stops-only-itself` — A broken profile stops only its own agent

If a profile is not valid or its agent is missing on the host, then the program MUST refuse to open a soldier with it, name the field or the program, and keep every other agent usable.

For a value that a field does not allow, such as another one than `wait` in `message.after_stop`, the error names the file, the line, the field, and the allowed values.

#### Scenario: A field with a wrong name

- GIVEN an entry `robin`, and `agents/robin.toml` with the unknown field `processes`
- WHEN a captain opens a worker with `--agent robin`
- THEN no soldier opens, and the error names the file, the line, and the field `process`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::broken_profile_stops_only_itself)'`
