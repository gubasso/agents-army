# Chain Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`chain:coordinators-delegate` — A captain and a lieutenant only coordinate](#chaincoordinators-delegate--a-captain-and-a-lieutenant-only-coordinate)
  - [`chain:rank-has-allowed-superiors` — A rank stands only under an allowed superior](#chainrank-has-allowed-superiors--a-rank-stands-only-under-an-allowed-superior)
  - [`chain:tree-stays-valid` — The tree stays valid](#chaintree-stays-valid--the-tree-stays-valid)
  - [`chain:orphan-moves-to-allowed-superior` — A soldier without its superior moves up to an allowed one](#chainorphan-moves-to-allowed-superior--a-soldier-without-its-superior-moves-up-to-an-allowed-one)
  - [`chain:direct-superior-commands` — Only the user and the direct superior command a soldier](#chaindirect-superior-commands--only-the-user-and-the-direct-superior-command-a-soldier)
  - [`chain:user-decides-a-move` — A move needs the decision of the user](#chainuser-decides-a-move--a-move-needs-the-decision-of-the-user)
  - [`chain:one-captain-per-project` — One captain leads a project in each chain](#chainone-captain-per-project--one-captain-leads-a-project-in-each-chain)
  - [`chain:captain-of-another-chain-warns` — A captain in another chain is only a warning](#chaincaptain-of-another-chain-warns--a-captain-in-another-chain-is-only-a-warning)
  - [`chain:unknown-soldier-stands-under-user` — A soldier that the program did not start stands under the user](#chainunknown-soldier-stands-under-user--a-soldier-that-the-program-did-not-start-stands-under-the-user)
  - [`chain:caller-is-soldier-or-user` — A caller is a soldier or the user](#chaincaller-is-soldier-or-user--a-caller-is-a-soldier-or-the-user)
  - [`chain:open-questions-follow-the-soldier` — Open questions stay with a moved soldier](#chainopen-questions-follow-the-soldier--open-questions-stay-with-a-moved-soldier)

<!--TOC-->

## Purpose

The tree of soldiers: the ranks, which rank stands under which, who commands a soldier, and what a coordinator leaves to its workers. How a soldier opens and closes belongs to `SPEC-soldiers.md`, and the tasks that a coordinator delegates belong to `SPEC-tasks.md`. The commands and the fields are in [the interface contract](./SPEC-chain/interface-contract.md).

## Requirements

### `chain:coordinators-delegate` — A captain and a lieutenant only coordinate

When a soldier of rank captain or lieutenant asks to edit a file of its project through a tool of its agent, and the configuration does not allow it, the program MUST deny the edit and name `agents-army task start`.

The two ranks read, run checks, merge branches, and check results. The user can allow the edits for one of the two ranks, for every project or for one, and a change counts from the next edit. The rule text of the rank stays as it is, until the user changes it by `SPEC-rules.md`. The denial covers only the edit tools that the profile of the agent names, and no shell command, so it is a guide and no lock. A profile names them in `tools.edit` only when its agent reports an edit with the path of the file before it runs. Where it does not, such as in Codex, the rule text of the rank is the only guard, and `agents-army doctor agents` says so.

#### Scenario: A captain fixes a typing error itself

- GIVEN a captain of `shop`, whose agent reports each edit with its path before it runs
- WHEN the captain edits `src/cart.rs` with the edit tool of its agent
- THEN the file is unchanged, and the captain reads that a worker does this, with the command that starts one

Verify: `cargo nextest run --test acceptance -E 'test(=chain::coordinators_delegate)'`

### `chain:rank-has-allowed-superiors` — A rank stands only under an allowed superior

If a command would put a soldier under a superior that the table does not allow, then the program MUST refuse, change nothing, and name the allowed superiors.

| Rank         | Allowed superiors                      |
| ------------ | -------------------------------------- |
| `general`    | the user                               |
| `colonel`    | general                                |
| `captain`    | general, colonel, the user             |
| `lieutenant` | captain, the user                      |
| `aide`       | general, captain, the user             |
| `worker`     | captain, lieutenant, general, the user |

#### Scenario: A lieutenant opens a lieutenant

- GIVEN a lieutenant under a captain
- WHEN it opens a soldier of rank lieutenant under itself
- THEN no soldier opens, and the error names a captain and the user as the allowed superiors

Verify: `cargo nextest run --test acceptance -E 'test(=chain::rank_has_allowed_superiors)'`

### `chain:tree-stays-valid` — The tree stays valid

If a command would create a cycle, a second general, or a soldier under a superior that does not exist, then the program MUST refuse and change nothing.

A soldier that ended still counts as a superior, because it can come back. One in the archive does not. A colonel opens only while a general runs.

#### Scenario: An earlier general comes back

- GIVEN a general runs, and an earlier general is retired
- WHEN the user resumes the earlier one
- THEN the command fails, and the running general stays the only one

Verify: `cargo nextest run --test acceptance -E 'test(=chain::tree_stays_valid)'`

### `chain:orphan-moves-to-allowed-superior` — A soldier without its superior moves up to an allowed one

When a superior is retired by a prune and a live soldier stands under it, the program MUST move that soldier to the nearest superior above that runs and that the table allows, or to the user.

When a superior retires, each ended soldier under it moves to the nearest superior above that the table allows, also when that one ended, or to the user. Until a prune, a soldier keeps a superior that ended, because that superior can come back. A colonel stands only under a general, so it keeps its place until a general runs again.

#### Scenario: A captain under a colonel ends without a retirement

- GIVEN a worker under a captain, the captain under a colonel, and the captain no longer runs
- WHEN the user runs `agents-army prune`
- THEN the worker stands under the general, because a worker cannot stand under a colonel

Verify: `cargo nextest run --test acceptance -E 'test(=chain::orphan_moves_to_allowed_superior)'`

### `chain:direct-superior-commands` — Only the user and the direct superior command a soldier

If a soldier asks to retire, restart, resume, or promote a soldier of the chain that does not stand directly under it, or to open one under another superior than itself, then the program MUST refuse and name the superior that can do it.

#### Scenario: The general reaches for a worker of a captain

- GIVEN a worker under a captain, and the captain under the general
- WHEN the general runs `agents-army retire` on the worker
- THEN the worker runs on, and the error names its captain

Verify: `cargo nextest run --test acceptance -E 'test(=chain::direct_superior_commands)'`

### `chain:user-decides-a-move` — A move needs the decision of the user

If a soldier asks for a move, an adoption, or a promotion that changes a superior, then the program MUST refuse unless the call names an authorization of the user for that action, that soldier, and that superior.

One authorization serves one successful action. A call of the user needs none.

#### Scenario: An authorization is used for another soldier

- GIVEN the user authorized the move of `captain-shop` to the general
- WHEN the general uses that authorization to move `captain-blog`
- THEN `captain-blog` stays in its place, and the authorization stays usable

Verify: `cargo nextest run --test acceptance -E 'test(=chain::user_decides_a_move)'`

### `chain:one-captain-per-project` — One captain leads a project in each chain

If a command would put a second live captain of one git repository, all its worktrees included, into one chain, then the program MUST refuse and name the first captain and its chain.

This holds for each caller, for each superior in that chain, and with the option `--new`. An open of the user with no `--new` shows a captain that fits, by `soldiers:fitting-soldier-is-reused`, in place of the refusal.

#### Scenario: A captain opens in a linked worktree

- GIVEN a captain of `shop` under the general
- WHEN the general opens a captain in the worktree `shop@fix`
- THEN no soldier opens, and the error names the captain of `shop`

Verify: `cargo nextest run --test acceptance -E 'test(=chain::one_captain_per_project)'`

### `chain:captain-of-another-chain-warns` — A captain in another chain is only a warning

When a command opens, resumes, restarts, adopts, promotes, or moves a captain while another captain of its project runs in another chain, the program MUST do it and print a warning that names the other captain and its chain.

Each soldier directly under the user is the top of a chain of its own, so two captains under the user stand in two chains. The captain of another chain never takes the place of the new one, for each caller. A move takes the captains below the moved soldier along, and warns for each of them too.

#### Scenario: A captain stands directly under the user

- GIVEN a captain of `shop` under the user
- WHEN the general opens a captain of `shop`
- THEN the new captain runs under the general, and the warning names the first one

Verify: `cargo nextest run --test acceptance -E 'test(=chain::captain_of_another_chain_warns)'`

### `chain:unknown-soldier-stands-under-user` — A soldier that the program did not start stands under the user

The program MUST list each live soldier of a known agent that it did not start, under the user and with no rank.

The commands `retire`, `restart`, `move`, and `refresh` refuse such a soldier, also for the user, and name `agents-army adopt`.

#### Scenario: The user starts an agent by hand

- GIVEN the user started an agent in a terminal, outside the program
- WHEN the general runs `agents-army list`
- THEN the soldier is in the list under the user, and the general cannot retire it

Verify: `cargo nextest run --test acceptance -E 'test(=chain::unknown_soldier_stands_under_user)'`

### `chain:caller-is-soldier-or-user` — A caller is a soldier or the user

When a call arrives, the program MUST treat it as a call of a soldier if it comes on the socket of that soldier or from a process inside a known agent, as a call of nobody if the program cannot look at a process above the caller, and otherwise as a call of the user.

An agent that the user started by hand counts as a soldier with no rank. A process that hides its agent, outside a sandbox, still counts as the user, except for a message and an answer, by `messages:unsure-sender-is-named`. The rule prevents mistakes there, and no attack. An agent that goes on after its soldier ended counts as a new soldier with no rank, and so does an agent that belongs to no soldier of this service. An agent that the program knew stays one until its process ends, also when its profile goes.

A call of nobody changes nothing. Each command that depends on the caller ends with 1. Its error says that the program could not look at a process above it, and names the cause that the program knows, such as too many open files. The next step is the same command again, and `agents-army doctor service` where that fails too. Only a message still arrives, by `messages:unsure-sender-is-named`, and `agents-army event` ends with 0 as always. A process that ended, or that the host hides, is no such case, and a call on the socket of a soldier never is. An open dashboard stays the one of the user. `agents-army doctor` does not depend on the caller, and `agents-army service restart` looks itself, so both work while the service cannot look.

#### Scenario: An agent that the user started by hand

- GIVEN an agent outside the chain, and a waiting script
- WHEN the agent runs `agents-army run --yes`
- THEN the command fails, because no soldier starts a script

#### Scenario: The service cannot look at a process

- GIVEN a waiting script, an agent that the user started by hand, and a service with too many open files to look at a process
- WHEN the agent runs `agents-army run --yes`, and the user runs `agents-army list` and then `agents-army doctor`
- THEN the first two commands end with 1 and name the cause, the same command again, and `agents-army doctor service`, the script still waits, and `doctor` shows its checks
- WHEN the service can look again, and the user runs `agents-army run --yes` in a terminal
- THEN the script starts

#### Scenario: A soldier in a sandbox

- GIVEN a soldier in a sandbox
- WHEN it runs `agents-army answer d12`
- THEN the command fails, because no soldier answers for the user

Verify: `cargo nextest run --test acceptance -E 'test(=chain::caller_is_soldier_or_user)'`

### `chain:open-questions-follow-the-soldier` — Open questions stay with a moved soldier

When a soldier moves, the program MUST keep each open question of that soldier with it.

#### Scenario: A worker moves while it waits for an answer

- GIVEN a worker with an open question
- WHEN the user moves the worker to another captain and then answers
- THEN the answer reaches the worker

Verify: `cargo nextest run --test acceptance -E 'test(=chain::open_questions_follow_the_soldier)'`
