# Sessions interface contract

The public interface of `SPEC-sessions.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                         | Flag or argument    | Value                                                      | Default                                                                                                                                                             | Rule                                        |
| ------------------------------- | ------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| `agents-army`                   | none                | none                                                       | none                                                                                                                                                                | `sessions:bare-command-opens-the-general`   |
| `agents-army open <rank>`       | `<rank>`            | a rank                                                     | `captain`, for the user                                                                                                                                             | `sessions:fitting-session-is-reused`        |
| `agents-army open <rank>`       | `<dir>`             | a folder of the project                                    | the current folder                                                                                                                                                  | `sessions:session-works-at-its-home`        |
| `agents-army open <rank>`       | `--name`            | a session name                                             | from the rank and the project                                                                                                                                       | `sessions:session-has-its-own-name`         |
| `agents-army open <rank>`       | `--brief`           | a file, or `-` for stdin                                   | none, only for the user                                                                                                                                             | `sessions:brief-is-the-first-message`       |
| `agents-army open <rank>`       | `--scope`           | one line                                                   | required for an aide and a colonel                                                                                                                                  | `sessions:brief-is-the-first-message`       |
| `agents-army open <rank>`       | `--superior`        | a session name, or `user`, for the user only               | the caller. For a colonel, and for an aide that the user opens, the general. With an ended session that fits, its superior, by `sessions:fitting-session-is-reused` | `chain:rank-has-allowed-superiors`          |
| `agents-army open <rank>`       | `--agent`           | the id of an agent in `agents.list`                        | the agent of the rank                                                                                                                                               | `agents:agents-mix-in-one-chain`            |
| `agents-army open <rank>`       | `--new`             | none                                                       | off                                                                                                                                                                 | `sessions:fitting-session-is-reused`        |
| `agents-army open <rank>`       | `--here`, `--tab`   | none                                                       | `--here` for the user when stdin and stdout are a terminal, else `--tab`                                                                                            | `places:caller-gives-the-place`             |
| `agents-army resume <session>`  | `--here`, `--tab`   | none                                                       | as for `open`                                                                                                                                                       | `places:caller-gives-the-place`             |
| `agents-army resume <session>`  | `--message`         | text, or `-` for stdin                                     | none                                                                                                                                                                | `sessions:session-comes-back-as-it-was`     |
| `agents-army adopt <session>`   | `--name`, `--scope` | as for `open`                                              | as for `open`                                                                                                                                                       | `sessions:adoption-keeps-the-conversation`  |
| `agents-army adopt`             | `--conversation`    | the id of an ended conversation, in place of `<session>`   | none                                                                                                                                                                | `sessions:one-process-for-one-conversation` |
| `agents-army adopt`             | `--agent`           | the id of an agent in `agents.list`                        | required with `--conversation`                                                                                                                                      | `sessions:one-process-for-one-conversation` |
| `agents-army adopt`             | `--dir`             | the folder where the conversation ran                      | the current folder                                                                                                                                                  | `sessions:one-process-for-one-conversation` |
| `agents-army promote <session>` | `--name`            | as for `open`                                              | unchanged. Required for a session with the name `general` that gets another rank                                                                                    | `sessions:promotion-takes-everything-along` |
| `agents-army promote <session>` | `--scope`           | as for `open`                                              | unchanged. Required for an aide and a colonel when the session has no scope                                                                                         | `sessions:promotion-takes-everything-along` |
| `agents-army promote <session>` | `--superior`        | as for `open`                                              | unchanged. For an aide, the captain that makes the call, else the general. For a general, the user                                                                  | `sessions:promotion-takes-everything-along` |
| `agents-army whoami`            | `--json`            | none                                                       | off                                                                                                                                                                 | `sessions:list-shows-the-real-state`        |
| `agents-army list`              | `--live`            | none                                                       | off                                                                                                                                                                 | `sessions:list-shows-the-real-state`        |
| `agents-army list`              | `--dir`             | a folder, which stands for its project with every worktree | every project                                                                                                                                                       | `sessions:list-shows-the-real-state`        |

As the value of `--superior`, `general` means the general, whatever its name is.

For the user, a general, a colonel, and an aide take no `<dir>`, because the program gives their home. With one, `open` ends with 2 and opens nothing. When a session opens a colonel or an aide with a `<dir>`, the new session works at its home, and the output names it as `home`.

With `--live`, the list holds only the sessions whose agent runs. It leaves out each `ended` one, and each `starting` one whose agent does not run yet.

Where `open` starts nothing, its exit code tells whether an order got lost. A call of a session with no brief is refused with 1 in each case. For a fitting session, the exit code is 0 when the program shows it and the user gives no brief, and 1 when the call has one, because nobody got that brief. The same holds when `open` brings an ended session back. For example, the agent of `captain-shop` crashed, and the user opens a captain in `shop`. Then `captain-shop` runs again with its old conversation, no `captain-shop-2` exists, and the exit code is 0 with no brief. When it stood under the general, it comes back there. With a `--superior` outside its chain, such as `user`, it does not fit, so `captain-shop-2` opens. An open never gives it another superior. The user does that with `agents-army move`. For a call of a session, an ended aide with another scope does not fit, so when the new scope gives the same name, the new aide gets a number, such as `aide-shop-2`. For agents outside the chain, the exit code is 1. With the exit code 1, the name of the session and each `agents-army adopt` line stand on stderr.

| The session comes from     | Its name                                                                             |
| -------------------------- | ------------------------------------------------------------------------------------ |
| a task                     | `worker-<task id>`, or `lieutenant-<task id>`                                        |
| the rank general           | `general`                                                                            |
| a scope                    | `aide-<scope>`, `aide-<captain>-<scope>`, or `colonel-<scope>`                       |
| a project                  | `<rank>-<folder of the checkout or worktree where it works>`                         |
| an agent outside the chain | `agent-<folder of the main checkout>`, or `agent-<its folder>` outside every project |

In a name from a folder or a scope, each letter becomes its small and plain Latin form, so `Ç` gives `c`, `ß` gives `ss`, `ø` gives `o`, `ł` gives `l`, and `æ` gives `ae`. A letter of another script becomes the Latin letters of its usual transcription, so the folder `Проект` gives `proekt`. A letter that the transcription leaves out, such as `ь`, gives nothing. A letter with no such transcription counts as another character. Each run of other characters becomes one dash. This part has at most 40 characters, and no dash at its start or its end, also after the cut. So a worker in the worktree `shop@login` is `worker-shop-login`, and one in the folder `Configuração_` is `worker-configuracao`. A scope that leaves no letter and no digit ends with 2. For such a folder and no `--name`, the command ends with 1 and names `--name`. A number, such as `-2`, follows a name in use. When the whole name would have more than 64 characters, the command ends with 1 and names `--name`. The start of a task has no such option, so there the error names the id of the task and the longest id that fits, as a number of characters. The task stays as it was. A session name has 1 to 64 characters of `a-z` and `0-9`, with one dash between two words and none at its start or its end. Another name ends with 2, and the error shows the right form, unless the name holds no letter and no digit. `user`, `agents-army`, `list`, `show`, and `wait` are no session names. `agents-army` is the sender of the messages of the program itself, and `agents-army message` takes the other four words itself. The words `colonel`, `captain`, `lieutenant`, `aide`, and `worker` alone are no session names either. Only the general has the name `general`. A command that would give one of these eleven names to another session ends with 2. So a session with the name `general` that gets another rank needs `--name`, else the command ends with 2. An aide that opens under a captain has a name that starts with `aide-<captain>-`. A move of an aide to a captain, and a promotion with no `--name`, change no name.

For a session outside the chain, `agents-army promote` does the same as `agents-army adopt`, with the same conditions, the same defaults, and the same wait for the end of a turn. A session that makes this call names an authorization of a promotion, not of an adoption. The line of the close names the action `promote`. Where an adoption needs `--agent`, `promote` changes nothing, and the error names each fitting entry with an `agents-army adopt` line that holds its `--agent`. A session then needs an authorization of that adoption.

## File formats

### A brief

- Encoding and syntax: UTF-8 Markdown, with the headings below
- Rule: `sessions:brief-is-the-first-message`

| Heading        | Required                 | Holds                                                 |
| -------------- | ------------------------ | ----------------------------------------------------- |
| `## Order`     | yes, except for the user | what the session does                                 |
| `## Done when` | yes, except for the user | the condition of completion                           |
| `## Report`    | no                       | what the report holds                                 |
| `## Context`   | no                       | what the session needs to know, and the files to read |

A brief of the user needs none of these headings, and the session follows its whole text. A brief with only spaces and line ends counts as none.

## Configuration keys

| Key            | Type | Default                           | Allowed values | Rule                                 |
| -------------- | ---- | --------------------------------- | -------------- | ------------------------------------ |
| `general.home` | path | `$XDG_DATA_HOME/agents-army/home` | a folder       | `sessions:session-works-at-its-home` |

The program makes the default folder when a session needs it. It does not make a folder that the configuration names. If that folder does not exist, each session that needs it does not open, with 78, and `agents-army doctor config` names the key and the folder.

## Machine output

### The fields of `agents-army list --json` that this spec adds

- Stream: stdout
- Format: members of each object in `sessions`
- Rule: `sessions:list-shows-the-real-state`

| Field            | Type            | Always present | Meaning                                                                                                                                                                                                                                                             |
| ---------------- | --------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `agent`          | string          | yes            | the id of the agent in `agents.list`. For a session that the program did not start, it is the id of the one entry with the profile of the session, or the name of that profile where no entry or several entries have it, or `unknown` where several profiles count |
| `conversation`   | string or null  | yes            | the id of the conversation, also one that the program made for the start, or null while the program knows none                                                                                                                                                      |
| `state`          | string          | yes            | `starting`, `working`, `idle`, `stuck`, `refreshing`, `retiring`, `ended`, or `unknown`                                                                                                                                                                             |
| `dir`            | string          | yes            | the folder of the session                                                                                                                                                                                                                                           |
| `scope`          | string or null  | yes            | the scope                                                                                                                                                                                                                                                           |
| `generation`     | integer         | yes            | 1 for the first conversation, and one more after each refresh                                                                                                                                                                                                       |
| `context_tokens` | integer or null | yes            | the size of its context, or null when the agent does not tell it                                                                                                                                                                                                    |
| `chain`          | string          | yes            | the session directly under the user at the top of its chain                                                                                                                                                                                                         |
| `older_rules`    | boolean         | yes            | whether a new session of its rank would get other rules                                                                                                                                                                                                             |

`agents-army whoami` prints the entry of the session, and its order: the text of the last brief that the session got. With no brief, `order` is null.
