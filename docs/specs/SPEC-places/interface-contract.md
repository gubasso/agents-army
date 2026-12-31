# Places interface contract

The public interface of `SPEC-places.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                  | Flag or argument | Value                 | Default                | Rule                                           |
| ---------------------------------------- | ---------------- | --------------------- | ---------------------- | ---------------------------------------------- |
| `agents-army focus <soldier>`            | none             | none                  | none                   | `places:focus-command-moves-only-for-the-user` |
| `agents-army open`, `agents-army resume` | `--desktop`      | the name of a desktop | from the configuration | `places:desktop-by-the-first-match`            |

An aide and a colonel take no `--desktop`. They open beside their superior, and one that opens as each other soldier does takes its desktop from the configuration. For a soldier in the terminal of the user, `--desktop` has no effect at once, and the program keeps it for a later start in a tab. For each other soldier, it ends with 1 when no desktop profile is set.

The program looks up the name of a desktop when a soldier opens, and before a change ends the old process of a soldier, not when it reads the configuration. An unknown name stops only that soldier, with the exit code 78 when the configuration gives it, and 1 when `--desktop` or the earlier desktop of a resumed soldier gives it.

## File formats

### A terminal profile, `terminals/<terminal>.toml`, and a desktop profile, `desktops/<desktop>.toml`

- Encoding and syntax: UTF-8 TOML, with one table `actions`, whose values are commands
- Rule: `places:profile-adds-a-terminal`

The program starts the command of an action, gives it one JSON object on stdin, and reads one JSON object from its stdout. An action that a profile leaves out is an ability that the program does not use.

| Action     | Of the profile | Gets                                                                | Gives                              |
| ---------- | -------------- | ------------------------------------------------------------------- | ---------------------------------- |
| `list`     | terminal       | nothing more                                                        | `sessions`, `complete`             |
| `open`     | terminal       | `session`, `position`, `title`, `soldier`, `dir`, `commands`, `env` | `session`, `tab`, `desktop_window` |
| `focus`    | terminal       | `session`, `tab`                                                    | nothing                            |
| `close`    | terminal       | `session`, `tab`, `pid`                                             | nothing                            |
| `screen`   | terminal       | `session`, `tab`, `pid`                                             | `text`                             |
| `desktops` | desktop        | nothing more                                                        | `desktops`, `windows`              |
| `place`    | desktop        | `window`, `desktop`                                                 | nothing                            |
| `focus`    | desktop        | `window`                                                            | nothing                            |

Each object that an action gets also holds `schema_version`, which is 1. An action that gives nothing can print nothing.

| Field            | Type                     | Meaning                                                                                                                                                                                                                                                                        |
| ---------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `window`         | string                   | only in a desktop profile: the id that the desktop knows for a window                                                                                                                                                                                                          |
| `session`        | string or null           | the id of a session. In `open`, null asks for a new session                                                                                                                                                                                                                    |
| `tab`            | string                   | the id of a tab                                                                                                                                                                                                                                                                |
| `desktop_window` | string or null           | the id that the desktop knows for the window that holds this session, or null where the terminal cannot tell it                                                                                                                                                                |
| `position`       | integer or null          | the place of the new tab, counted from 0, or null for the end. A terminal that cannot order its tabs ignores it                                                                                                                                                                |
| `title`          | string                   | the title of the tab. It stays when a program in the tab sets another one                                                                                                                                                                                                      |
| `soldier`        | string or null           | the name that `open` got for the tab, or null for each other tab, and for what stays of a tab after `close` ended the part of its agent                                                                                                                                        |
| `dir`            | string                   | the full path of the folder where each command starts                                                                                                                                                                                                                          |
| `commands`       | list of commands         | each command is a list of strings, the program and its arguments. The first one is the main program of the tab, and each other one opens beside it in the same tab. A tab of a soldier has one command                                                                         |
| `processes`      | list of objects          | each program that runs in the tab, with `pid`, an integer, and `command`, a list of strings                                                                                                                                                                                    |
| `program_title`  | string or null, optional | in an object of `processes`: the title that a program in this part of the tab set last. It is never the `title` that `open` got. Null and a missing field mean that the terminal cannot tell it                                                                                |
| `pid`            | integer or null          | one process of `processes`. The action works on the part of the tab where this process runs. Only `close` can get null                                                                                                                                                         |
| `env`            | object                   | the complete environment of each command. The terminal adds only the variables that describe the terminal itself, such as `TERM`                                                                                                                                               |
| `complete`       | boolean, optional        | `false` when a part of the terminal runs and did not answer, so that sessions can be missing. Without it, the list is complete. From a list that is not complete, the program never takes a missing tab or session as closed. An opening uses the sessions that the list shows |
| `text`           | string                   | the text on the screen of that part of the tab                                                                                                                                                                                                                                 |
| `desktops`       | list of strings          | the names of the desktops, in their order                                                                                                                                                                                                                                      |
| `desktop`        | string or null           | the name of a desktop. For a window on several desktops, it is the first one, and for a window on every desktop, it is null                                                                                                                                                    |

The list `sessions` of `list` and the list `windows` of `desktops` have these forms, in this order. The sessions and the windows stand from the oldest to the newest, and the tabs from the first to the last:

```json
{
  "sessions": [
    {
      "session": "s1",
      "desktop_window": "71303175",
      "tabs": [
        {
          "tab": "t1",
          "title": "editor",
          "soldier": null,
          "processes": [{ "pid": 4101, "command": ["nvim"] }, { "pid": 4102, "command": ["bash"] }]
        },
        {
          "tab": "t2",
          "title": "captain-shop",
          "soldier": "captain-shop",
          "processes": [{ "pid": 4120, "command": ["robin", "--name=captain-shop"] }]
        }
      ]
    }
  ]
}
```

```json
{
  "desktops": ["1", "2"],
  "windows": [{ "window": "71303175", "desktop": "1" }]
}
```

While the terminal does not run, `list` ends with 0 and gives an empty list `sessions`, and it starts nothing. `open` with null for `session` then starts the terminal. `list` ends with another exit code only where the terminal cannot open a window, such as where its program is missing or no window system runs.

The program waits 10 seconds for the answer of `list`, and then ends its command. Such a terminal gave no answer, and the program does not know whether it runs. So an opening in a tab opens nothing and ends with 1, and no other profile takes its place, also without `places.terminal`. The error names the profile and the 10 seconds, and never says that no terminal runs. The next step is to run the command again. Without `places.terminal`, the error also names this key, for a user who does not use that terminal. For a running soldier, the program cannot reach such a terminal, so a restart, for example, is refused before the old process ends. There too, the first next step is to run the command again, and for a refresh that waits, `agents-army restart`. The steps that end the agent by hand come only after that. The program never takes a tab or a session as closed, or a session as empty, because `list` gave no answer.

Each other action has 20 seconds. Then the program ends its command, and the action failed, with its name and the 20 seconds as the cause. This ends no terminal and no session. A look of `agents-army doctor` keeps its own 10 seconds. After each failure of an action, also one with an exit code, the action possibly did its work, or does it later. So the program counts only what it sees:

- `screen`: the text is unknown. That never means an empty input line, and never that an unsent text is gone. Before a close, the program asks the user, by `closing:unsent-text-stops-a-close`. The editor of an empty session counts as in use.
- `close` with a `pid`: the process decides. When it is gone, the close did its work. The 15 seconds of `soldiers:one-process-for-one-conversation` begin when the command of `close` ended. If the process still runs after them, the error names it and says that it can still end. No new process starts, and a retirement ends with `closing/no-terminal`. If the process ends later, the soldier is `ended`, and `agents-army resume` brings it back, or `agents-army adopt` with the id of the conversation for an agent that is no soldier yet, or the same retirement archives it.
- `close` with null: the output, or the item of the question, names the session and says that its tabs can still close. An opening that waited asks `list` again, and goes on with what it shows. A late close ends only these tabs, and never the new tab of a soldier.
- `open`: the opening failed. A tab of a soldier that comes later starts no agent, and its command ends at once. An agent that already started there ends, also after a resume, a restart, an adoption, a promotion, or a refresh. While it runs, no other process starts for its conversation, and no other worker takes its task. The error says that a late tab starts no agent. The next step is the same command again, or, where an old process ended before, the command that `soldiers:failed-change-restores-the-soldier` names. A late first tab of a session has the programs of `places.first_tab` and stays. The error also says that the user can close each late tab that stays. A tab with no agent is never the place of a soldier, whatever its field `soldier` says.
- `desktops`: the program checks no name of a desktop, and an opening of a soldier with a desktop uses a new session, as after each other failure of `desktops`. The opening prints a warning with the cause.
- `place`: the opening goes on, and its warning names the desktop. The session stays where the desktop put it, or moves later.
- `focus`, of the terminal or the desktop: the command ends with 1, and says that the tab is possibly in front. No second soldier opens because of it.

The 5 and the 20 seconds of `soldiers:start-is-confirmed` begin when the agent runs, and its 60 seconds when `open` gave its answer for the tab of the soldier. In the terminal of the user, there is no such tab, and the 60 seconds begin with the start of the agent. So no action takes time from the start of the agent.

`open` keeps the name of the soldier with the tab, so that `list` can give it back. For a soldier that the user started in a terminal, the program finds the tab through the process of its agent in `processes`. The same field shows what runs in an empty session, for `closing:empty-session-is-kept`. A shell is idle when each of its arguments is an option, and none of them gives it a command, such as `-c`. A shell that runs a script or a command counts as a program. The editor of the program counts as empty only while its `screen` shows the same text as after its start. In each other case, and where the profile has no action `screen`, it counts as in use. With `pid`, `close` ends only the part of the tab where this process runs, and each other part stays with its programs. A tab with no other part closes. With null, `close` ends the whole tab. The program uses `close` for each soldier in a tab, also when the user opened that tab, always with the `pid` of its agent. It uses `close` with null only for the tabs of an empty session that the user agreed to close. The part of the agent closes with the shell from which the user started it. The new tab takes the place of the old one, by `places:tabs-follow-the-ranks`. When another part of the old tab stays, such as an editor that the user opened beside the agent, the new tab stands directly before that part. An aide and a colonel go to the session of their superior instead, by `places:helper-stays-with-its-superior`.

`open` and `place` leave the focus of the user where it is, and each session that exists shows the same tab as before. An action that fails ends with another exit code than 0, and the program shows its stderr as the cause. Where the systemd of the user does not answer, the program does not run `open`, by `service:failure-loses-nothing`. A session whose `desktop_window` is null is not placed, and `agents-army doctor places` says so. Where the desktop cannot tell where its windows are, `desktops` ends with another exit code than 0. For a soldier with a desktop, the program then finds no session of the project there, so its opening prints a warning with the cause and uses a new session. A soldier with no desktop uses the session of its project as always.

The program ships the terminal profile `kitty` and the desktop profile `dwm`. With `kitty`, `open` gives the `title` only to the tab, and never to the part inside it, because that would hide the `program_title`. So the window on the desktop shows the title of the agent. Each session that the program opens is a window with a `kitty` of its own, so the end of one ends no other session. Each such `kitty` has a control socket of its own in the folder `$XDG_RUNTIME_DIR/kitty/`. `list` asks each socket in this folder, and gives the sessions of all of them in one list, from the oldest to the newest. So it also finds a session in a window that the user opened, when its `kitty` listens there. A socket where no program listens, such as one that a crash left behind, adds no session and is no failure. When a program listens and gives no answer, `list` still ends with 0 within these 10 seconds and gives the other sessions, with `complete` set to `false`. Each `session` and each `tab` in the list has an id that no other program of `kitty` gives, and each other action reaches the right program by this id. A late first tab ends at once when it comes after more than 10 minutes, or after the service ran again, because its file is gone then, by the contract of `SPEC-service.md`.

Each advice of the program on the control socket of a terminal names a path in `$XDG_RUNTIME_DIR`, because the permissions of a file protect a path and not an abstract socket. An agent of the user can still reach the socket, unless its sandbox closes the folder. It can then read each tab, also a text that nobody sent, and type there as if it were the user. This is a known limit, and the documentation says it.

## Configuration keys

| Key                         | Type            | Default                                                                                                                                                | Allowed values                                                   | Rule                                |
| --------------------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------- | ----------------------------------- |
| `places.terminal`           | string          | the first profile, in the order of the alphabet, whose action `list` ends with 0, else none. A profile before it that gives no answer stops the search | the name of a profile                                            | `places:any-terminal-works`         |
| `places.desktop`            | string          | none                                                                                                                                                   | the name of a profile                                            | `places:desktop-by-the-first-match` |
| `places.first_tab`          | list of strings | `editor`, `shell`                                                                                                                                      | `editor`, `shell`, or a command. An empty list opens no such tab | `places:first-tab-is-the-users`     |
| `places.default`            | string          | none                                                                                                                                                   | the name of a desktop                                            | `places:desktop-by-the-first-match` |
| `places.soldiers.<soldier>` | string          | none                                                                                                                                                   | the name of a desktop                                            | `places:desktop-by-the-first-match` |
| `places.ranks.<rank>`       | string          | none                                                                                                                                                   | the name of a desktop                                            | `places:desktop-by-the-first-match` |
| `places.projects."<path>"`  | string          | none                                                                                                                                                   | the name of a desktop. The path can hold `*`                     | `places:desktop-by-the-first-match` |
