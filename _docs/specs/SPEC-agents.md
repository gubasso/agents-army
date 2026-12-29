# Agents Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`agents:profile-adds-an-agent` — An entry and a file add an agent](#agentsprofile-adds-an-agent--an-entry-and-a-file-add-an-agent)
  - [`agents:command-comes-only-from-the-list` — Only the list says what starts](#agentscommand-comes-only-from-the-list--only-the-list-says-what-starts)
  - [`agents:agents-mix-in-one-chain` — One chain can hold several agents](#agentsagents-mix-in-one-chain--one-chain-can-hold-several-agents)
  - [`agents:session-gets-the-rules-of-its-rank` — Each agent gets the rules of the rank](#agentssession-gets-the-rules-of-its-rank--each-agent-gets-the-rules-of-the-rank)
  - [`agents:command-works-without-an-event` — Every feature has a command](#agentscommand-works-without-an-event--every-feature-has-a-command)
  - [`agents:gap-is-stated` — A missing ability is stated](#agentsgap-is-stated--a-missing-ability-is-stated)
  - [`agents:event-counts-for-its-own-session` — An event counts only for its own session](#agentsevent-counts-for-its-own-session--an-event-counts-only-for-its-own-session)
  - [`agents:missing-events-are-found` — A session without its events is found](#agentsmissing-events-are-found--a-session-without-its-events-is-found)
  - [`agents:settings-are-only-printed` — The settings of an agent are printed](#agentssettings-are-only-printed--the-settings-of-an-agent-are-printed)
  - [`agents:agent-is-tested` — A test shows what an agent can do here](#agentsagent-is-tested--a-test-shows-what-an-agent-can-do-here)
  - [`agents:stuck-session-is-noticed` — A session that waits for the user is noticed](#agentsstuck-session-is-noticed--a-session-that-waits-for-the-user-is-noticed)
  - [`agents:agents-stay-quiet` — The dashboard is the only one that notifies](#agentsagents-stay-quiet--the-dashboard-is-the-only-one-that-notifies)
  - [`agents:broken-profile-stops-only-itself` — A broken profile stops only its own agent](#agentsbroken-profile-stops-only-itself--a-broken-profile-stops-only-its-own-agent)

<!--TOC-->

## Purpose

How the program works with different coding agents in one chain. The configuration lists the agents that the user enabled, each with the command that starts it. A profile, one file for each kind of agent, says how to talk to it. How a session opens belongs to `SPEC-sessions.md`, and what a sandbox around an agent must open belongs to `SPEC-sandbox.md`. The profile, the events, and the commands are in [the interface contract](./SPEC-agents/interface-contract.md).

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

The command can start any tool around the agent, such as a container or a sandbox, and the program does not need to know it. A profile adds only arguments. A key, an option, and a task name only the id of an entry, and the program refuses each other id and names the enabled ones. The program finds the command in the environment of `sessions:environment-is-clean`, never with a value of the caller.

Each session can use each entry of the list. A user who wants no agent outside a tool leaves that entry out.

A session keeps the id of its agent. Each new process of the session, such as after a resume, a restart, or a refresh, uses the present command of that entry. The keys that name an agent count only for a new session: `agents.default`, `ranks.<rank>.agent`, and `agent` of a project. Each other key counts for each new process. If the entry is gone, the program starts nothing, ends no process, and names the id and `agents.list`.

#### Scenario: An agent inside a tool of the user

- GIVEN an entry with the id `codex-safe`, the command `["cage", "run", "codex"]`, and the profile `codex`
- WHEN a captain opens a worker with `--agent codex-safe`
- THEN the program starts `cage run codex` with the arguments of the profile `codex`, and the worker gets its messages as in each other Codex

#### Scenario: A refresh of a session with its own agent

- GIVEN `agents.default` is `claude`, and a worker that opened with `--agent codex-safe`
- WHEN the worker refreshes
- THEN its next generation runs through the command of `codex-safe`

#### Scenario: A session asks for an agent outside the list

- GIVEN a list with only the entry `codex-safe`
- WHEN a captain opens a worker with `--agent claude`, and then starts a task that names `claude`
- THEN no session opens, and both errors name `codex-safe`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::command_comes_only_from_the_list)'`

### `agents:agents-mix-in-one-chain` — One chain can hold several agents

When a session opens, the program MUST take the agent from the option or the task, else from the rank in the project, else from the project, else from the rank, else from `agents.default`. Each of them names an entry of `agents.list`.

#### Scenario: Another agent for one task

- GIVEN a list with `codex` and `claude`, the workers of `shop` use `codex`, and the task `add-login` names `claude`
- WHEN the captain starts `add-login` and `fix-cart`
- THEN the first worker runs in `claude`, and the second one in `codex`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agents_mix_in_one_chain)'`

### `agents:session-gets-the-rules-of-its-rank` — Each agent gets the rules of the rank

When a session starts, resumes, or gets a new rank, the program MUST give its agent the common rules and the rules of its rank, in the way that the profile states, before its first turn.

`agents-army whoami --rules` prints the rules that the session got last, also after the user changed one.

#### Scenario: Two agents, one rank

- GIVEN a worker in `claude` and a worker in `pi`
- WHEN both run `agents-army whoami --rules`
- THEN both print the same rules, and each agent had them before its first message

Verify: `cargo nextest run --test acceptance -E 'test(=agents::session_gets_the_rules_of_its_rank)'`

### `agents:command-works-without-an-event` — Every feature has a command

The program MUST offer each feature that an event of an agent starts also as a command that a session or the user can run.

#### Scenario: An agent without an event at the end of a turn

- GIVEN an agent that reports nothing when its turn ends
- WHEN its session runs `agents-army refresh` after a passed handoff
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

### `agents:event-counts-for-its-own-session` — An event counts only for its own session

When an agent that a session started inside itself sends an event, the program MUST ignore it.

Some programs start the agent as their child. Where `process` of the profile names both programs, an agent directly below another one, with another program, therefore counts as the same agent until the outer one sent an event.

#### Scenario: A worker starts an agent for a small question

- GIVEN a worker whose shell command runs the same agent once, with the same settings
- WHEN that inner agent ends its turn
- THEN the worker is still `working`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::event_counts_for_its_own_session)'`

### `agents:missing-events-are-found` — A session without its events is found

When a process of a session runs for one turn and none of the events in its profile arrived from it, the program MUST list the session as stuck, and name `agents-army agent settings`, and `agents-army restart` for a session that started before its settings.

An event of an earlier process of the session does not count.

#### Scenario: The settings are not installed

- GIVEN an agent whose settings do not call the program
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

When the user or a session tests an agent, the program MUST open a trial session, try each ability that the profile states, print the result of each one, and close the session.

The trial session works in a new empty folder of the program.

#### Scenario: A new version changed an option

- GIVEN an entry `codex`, whose profile has a resume option that no longer exists in the installed agent
- WHEN the user runs `agents-army agent test codex`
- THEN the line for the resume fails and shows the error of the agent, and the other abilities have their own results

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agent_is_tested)'`

### `agents:stuck-session-is-noticed` — A session that waits for the user is noticed

When an agent waits at a permission prompt, a dialog, or a menu, the program MUST list its session as stuck with the kind of wait, and remove the item when the agent goes on.

The next event of the session that is not `needs_user`, or the end of its agent, shows that it goes on. Some agents send no event when the user leaves a prompt, such as with Esc. So where the profile has `status`, the program also asks the agent, and removes the item within 20 seconds after the agent no longer waits. If the agent reports a value of `status.idle`, its turn counts as ended, and its messages arrive as `messages:idle-session-wakes-up` says. With another value, the turn runs on. The program asks in the same way while an accepted refresh, a restart, a retirement, an adoption, or a promotion waits for the end of a turn, and before it refuses a promotion because a turn runs. Without a clear answer of the agent, the item stays, and only an event ends the turn.

#### Scenario: A permission in a hidden tab

- GIVEN a worker whose agent asks for a permission in a tab that nobody sees
- WHEN one second passes
- THEN the item is in the tab for stuck sessions, with the kind `permission`

#### Scenario: The user leaves the prompt with Esc

- GIVEN a worker in Claude Code at a permission prompt, its item, and a message that waits for it
- WHEN the user presses Esc at the prompt and touches nothing more
- THEN the item is gone within 20 seconds, and the worker gets the message

Verify: `cargo nextest run --test acceptance -E 'test(=agents::stuck_session_is_noticed)'`

### `agents:agents-stay-quiet` — The dashboard is the only one that notifies

Where a profile can turn off the notifications of its agent, the program MUST turn them off for a captain, a lieutenant, and a worker, unless the configuration says otherwise.

#### Scenario: Ten workers end their turns

- GIVEN ten workers with the default configuration
- WHEN each one ends its turn
- THEN no agent shows a desktop notification

Verify: `cargo nextest run --test acceptance -E 'test(=agents::agents_stay_quiet)'`

### `agents:broken-profile-stops-only-itself` — A broken profile stops only its own agent

If a profile is not valid or its agent is missing on the host, then the program MUST refuse to open a session with it, name the field or the program, and keep every other agent usable.

#### Scenario: A field with a wrong name

- GIVEN an entry `robin`, and `agents/robin.toml` with the unknown field `processes`
- WHEN a captain opens a worker with `--agent robin`
- THEN no session opens, and the error names the file, the line, and the field `process`

Verify: `cargo nextest run --test acceptance -E 'test(=agents::broken_profile_stops_only_itself)'`
