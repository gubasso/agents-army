# Places Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`places:one-session-per-project` — One session holds a project on each desktop](#placesone-session-per-project--one-session-holds-a-project-on-each-desktop)
  - [`places:caller-gives-the-place` — The caller gives the place](#placescaller-gives-the-place--the-caller-gives-the-place)
  - [`places:tabs-follow-the-ranks` — The tabs stand in the order of the ranks](#placestabs-follow-the-ranks--the-tabs-stand-in-the-order-of-the-ranks)
  - [`places:helper-stays-with-its-superior` — A helper opens beside its superior](#placeshelper-stays-with-its-superior--a-helper-opens-beside-its-superior)
  - [`places:first-tab-is-the-users` — The first tab belongs to the user](#placesfirst-tab-is-the-users--the-first-tab-belongs-to-the-user)
  - [`places:desktop-by-the-first-match` — The desktop comes from the first match](#placesdesktop-by-the-first-match--the-desktop-comes-from-the-first-match)
  - [`places:unknown-desktop-opens-nothing` — An unknown desktop opens nothing](#placesunknown-desktop-opens-nothing--an-unknown-desktop-opens-nothing)
  - [`places:any-terminal-works` — A soldier opens in any terminal](#placesany-terminal-works--a-soldier-opens-in-any-terminal)
  - [`places:profile-adds-a-terminal` — A file adds a terminal or a desktop](#placesprofile-adds-a-terminal--a-file-adds-a-terminal-or-a-desktop)
  - [`places:focus-command-moves-only-for-the-user` — Only the user moves the focus](#placesfocus-command-moves-only-for-the-user--only-the-user-moves-the-focus)
  - [`places:tab-carries-the-name` — The tab carries the name of the soldier](#placestab-carries-the-name--the-tab-carries-the-name-of-the-soldier)

<!--TOC-->

## Purpose

Where a soldier shows on the screen: the session, the tab, and the desktop. A session is a group of tabs that belongs to one project. The terminal profile decides what holds it, such as a window of its own on the desktop. A terminal profile and a desktop profile hold what one program alone needs. The commands, the profiles, and the keys of the configuration are in [the interface contract](./SPEC-places/interface-contract.md).

## Requirements

### `places:one-session-per-project` — One session holds a project on each desktop

When a soldier opens in a tab, the program MUST use the session of its project on the desktop of that soldier, or open one.

All worktrees of a repository belong to one project. Of two sessions of the project there, the one with the superior of the soldier wins, else the older one. The older one also wins when the superior is the user, or stands in the session of another project.

#### Scenario: Two workers in two worktrees

- GIVEN the session of `shop` with its captain
- WHEN two workers open in `shop@login` and `shop@cart`
- THEN both are tabs of that session

Verify: `cargo nextest run --test acceptance -E 'test(=places::one_session_per_project)'`

### `places:caller-gives-the-place` — The caller gives the place

When the user opens or resumes a soldier in a terminal, the program MUST run it in that terminal, and otherwise in a tab.

A call is in a terminal when its stdin and its stdout are both one.

The options `--here` and `--tab` choose the other place. An aide and a colonel that open in a tab follow `places:helper-stays-with-its-superior`. The rules about sessions, tabs, and desktops hold for a soldier in a tab.

#### Scenario: The user and a captain open a worker

- GIVEN the user in a terminal, and a captain in its tab
- WHEN each one opens a worker
- THEN the worker of the user runs in that terminal, and the other one in a new tab

Verify: `cargo nextest run --test acceptance -E 'test(=places::caller_gives_the_place)'`

### `places:tabs-follow-the-ranks` — The tabs stand in the order of the ranks

Where the terminal can order its tabs, the program MUST place a new or a resumed soldier by its rank: general, colonel, aide, captain, lieutenant, worker.

The new tab stands directly before the first tab of a soldier with a lower rank, and at the end where none exists. So it stands after the tabs of its own rank. Each tab with no soldier keeps its place, and does not count.

A restart, a refresh, an adoption, or a promotion that keeps the rank keeps the place, also in a tab that the user opened. Such a soldier also stays in the session of its old tab, also when its project has another session. An aide and a colonel go to the session of their superior.

#### Scenario: A captain refreshes

- GIVEN a session with the tabs of a captain and two workers, in this order
- WHEN the captain refreshes
- THEN its new tab is before both workers

#### Scenario: A tab that the user opened

- GIVEN an agent that the user started by hand in the second of three tabs
- WHEN the user adopts it as a worker
- THEN its old tab is gone, and the worker runs in the second of three tabs

Verify: `cargo nextest run --test acceptance -E 'test(=places::tabs_follow_the_ranks)'`

### `places:helper-stays-with-its-superior` — A helper opens beside its superior

When an aide or a colonel opens, resumes, joins the chain, or is promoted in a tab, the program MUST put it in the session of its superior.

If the superior is the user, or no session shows the superior, the soldier opens as each other soldier does.

#### Scenario: An aide of a captain

- GIVEN the captain of `shop` in a session on the second desktop
- WHEN it opens an aide
- THEN the aide is a tab of that session

Verify: `cargo nextest run --test acceptance -E 'test(=places::helper_stays_with_its_superior)'`

### `places:first-tab-is-the-users` — The first tab belongs to the user

When the program opens a session for a project, it MUST open the first tab with the programs in `places.first_tab`, in the main checkout, before the tab of the soldier.

By default, these are the editor of the user and a shell. The editor is `$EDITOR` of the login shell. Without it, a shell takes its place, and the opening prints a warning. When the editor ends, a shell takes its place too.

#### Scenario: A new project

- GIVEN no session of `shop`
- WHEN a captain of `shop` opens
- THEN the session has a tab with the editor and a shell, and then the tab of the captain

Verify: `cargo nextest run --test acceptance -E 'test(=places::first_tab_is_the_users)'`

### `places:desktop-by-the-first-match` — The desktop comes from the first match

Where a desktop profile is set, the program MUST take the desktop of a soldier from the option, else from its name, else from its rank, else from its project, else from `places.default`.

For an aide and a colonel, `places.soldiers` does not count. When several paths in `places.projects` match the project, the winning path gives the desktop, by the interface contract of `SPEC-config.md`. Without a match, the session opens where the desktop puts it.

#### Scenario: The rank wins over the project

- GIVEN the rank `captain` on desktop `1`, and the project `shop` on desktop `5`
- WHEN a captain of `shop` opens in a tab
- THEN the session of `shop` with this captain is on desktop `1`

Verify: `cargo nextest run --test acceptance -E 'test(=places::desktop_by_the_first_match)'`

### `places:unknown-desktop-opens-nothing` — An unknown desktop opens nothing

If the desktop of a soldier does not exist, then the program MUST open nothing, and name the desktops that exist.

Where the desktop profile gives no names, the program does not check the name, prints a warning, and goes on. A change that ends the old process of a running soldier, such as a promotion, is refused before that, by `soldiers:failed-change-restores-the-soldier`.

#### Scenario: A typing error in the configuration

- GIVEN the rank `worker` on desktop `11`, and nine desktops
- WHEN a worker opens
- THEN no soldier opens, and the error names the nine desktops and the key

#### Scenario: A promotion to a rank with a typing error

- GIVEN the rank `captain` on desktop `11`, nine desktops, and an idle worker in a tab, in the main checkout of `shop`
- WHEN the user promotes the worker to captain
- THEN the command ends with 78, the error names the nine desktops and the key, and the same process of the worker runs on

Verify: `cargo nextest run --test acceptance -E 'test(=places::unknown_desktop_opens_nothing)'`

### `places:any-terminal-works` — A soldier opens in any terminal

Where no terminal profile fits, the program MUST open the soldier in the terminal of the user, and name the command for a soldier that another soldier opens.

If the user makes the call with no terminal, the program opens nothing, ends with 1, and names `places.terminal` and `--here`.

A terminal that does not run yet still fits. The program then starts it with the first session. A terminal that gives no answer in time stops the opening, by the interface contract.

#### Scenario: The first opening of the day

- GIVEN a desktop with `kitty`, where no terminal runs
- WHEN the user opens `captain-shop` with an entry of the desktop menu
- THEN a session of `shop` opens with its first tab and the tab of the captain

#### Scenario: A slow terminal

- GIVEN no `places.terminal`, a profile `finch` whose `list` gives no answer for a minute, and a profile `lark` that answers
- WHEN a captain opens a worker
- THEN nothing opens, also not in `lark`, and the error names `finch` and the 10 seconds

#### Scenario: A captain on a server

- GIVEN a user on a remote host with no window system
- WHEN a captain starts a worker from a task
- THEN the worker waits as `starting`, and a stuck item of the kind `terminal` names `agents-army resume` with its name

#### Scenario: A container with no systemd of the user

- GIVEN a container with `kitty`, where no systemd of the user answers, and a service that the user started with `agents-army service run`
- WHEN the user opens `captain-shop` in a tab, and then with `--here`
- THEN the first command opens nothing, ends with 1, and names the systemd of the user and `--here`, not the terminal profile. The second one opens the captain in this terminal

Verify: `cargo nextest run --test acceptance -E 'test(=places::any_terminal_works)'`

### `places:profile-adds-a-terminal` — A file adds a terminal or a desktop

When the user adds or replaces a terminal profile or a desktop profile in the configuration folder, the program MUST use it with no other change than its name in `places.terminal` or `places.desktop`.

Each action has a limit of time, and the interface contract says what follows when it gives no answer.

#### Scenario: A terminal that nobody knew

- GIVEN a terminal `lark`, and `terminals/lark.toml` with a command for each action
- WHEN the user sets `places.terminal` to `lark`, and a captain opens a worker
- THEN the worker runs in a new tab of `lark`

#### Scenario: A tab that comes too late

- GIVEN a profile whose `open` shows its tab only after 30 seconds
- WHEN a captain starts a worker from a task
- THEN the command ends with 1 and names `open` and the 20 seconds, the task is `todo`, and no agent starts in the late tab

Verify: `cargo nextest run --test acceptance -E 'test(=places::profile_adds_a_terminal)'`

### `places:focus-command-moves-only-for-the-user` — Only the user moves the focus

When the user runs `agents-army focus`, the program MUST bring the tab of the soldier to the front. When a soldier runs it, the program prints the place and moves nothing. The place is the session, the tab, and the desktop where one is known.

#### Scenario: An aide looks for a worker

- GIVEN the user types in a browser
- WHEN an aide runs `agents-army focus worker-login`
- THEN the aide reads the session, the tab, and the desktop, and the browser keeps the focus

Verify: `cargo nextest run --test acceptance -E 'test(=places::focus_command_moves_only_for_the_user)'`

### `places:tab-carries-the-name` — The tab carries the name of the soldier

While a soldier runs in a tab, the program MUST show the name of the soldier as the title of that tab.

#### Scenario: An agent that sets its own title

- GIVEN an agent that changes the title of its terminal
- WHEN it works on a task
- THEN the tab still shows `worker-login`

Verify: `cargo nextest run --test acceptance -E 'test(=places::tab_carries_the_name)'`
