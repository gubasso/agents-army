# Handoff interface contract

The public interface of `SPEC-handoff.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                                           | Flag or argument | Value                             | Default                             | Rule                                   |
| --------------------------------------------------------------------------------- | ---------------- | --------------------------------- | ----------------------------------- | -------------------------------------- |
| `agents-army handoff new`                                                         | `--for`          | `refresh`, `reboot`               | `refresh`                           | `handoff:story-is-complete`            |
| `agents-army handoff story`                                                       | `<file>`         | a file, or `-` for stdin          | required                            | `handoff:handoff-is-used-by-command`   |
| `agents-army handoff add <file>`                                                  | `--shows`        | one line                          | required                            | `handoff:evidence-is-copied`           |
| `agents-army handoff log`                                                         | `<text>`         | text, or `-` for stdin            | required                            | `handoff:log-only-grows`               |
| `agents-army handoff story`, `agents-army handoff add`, `agents-army handoff log` | `--id`           | an id                             | the only open handoff of the caller | `handoff:each-handoff-has-an-id`       |
| `agents-army handoff check`                                                       | `<id>`           | an id                             | the only open handoff of the caller | `handoff:story-is-complete`            |
| `agents-army handoff show`                                                        | `<id>`           | an id                             | the only open handoff of the caller | `handoff:first-read-is-short`          |
| `agents-army handoff show`                                                        | `--file`         | the name of a file of the handoff | the story                           | `handoff:handoff-is-used-by-command`   |
| `agents-army handoff list`                                                        | `--json`         | none                              | off                                 | `handoff:first-read-is-short`          |
| `agents-army handoff close <id>`                                                  | `--result`       | text                              | required                            | `handoff:handoff-closes-with-a-result` |

## File formats

### The folder of a handoff

- Encoding and syntax: the files below
- Rule: `handoff:evidence-is-copied`

| File            | Written by      | Holds                                                           |
| --------------- | --------------- | --------------------------------------------------------------- |
| `story.md`      | `handoff story` | the story, at most 24 KiB                                       |
| `files/`        | `handoff add`   | the copies of the evidence                                      |
| `files.md`      | the program     | one line for each file, with what it shows                      |
| `state.json`    | the program     | the state of the work                                           |
| `conversation`  | the program     | the conversation in the form of the agent, where it can give it |
| `user-words.md` | the program     | the words of the user, by `handoff:words-of-the-user-are-kept`  |
| `log.md`        | `handoff log`   | the dated log                                                   |

The last exchange of `handoff:first-read-is-short` is the last message that the session got from the user or from another session, and each text of the agent after it. If another session wrote that message, it stands with its first line that names the sender, and the last text of the user stands in front of it. A text that the program itself gave to the session is no text of the user. If neither the user nor another session wrote to the session since its generation started, the line `Nobody wrote to this session since it started.` stands in place of that message, and each text of the agent since the start follows it. A summary that the agent wrote when it shortened its context is no text of the user. Of a longer side, the last 4 KiB show, below the line `[cut: <number> bytes before this]`. If the profile of the agent has no `conversation.author`, the first message holds the line `The last exchange is missing, because the agent does not give it.`, and `agents-army doctor agents` states the gap.

### `state.json`

- Encoding and syntax: UTF-8 JSON, one object with `version`, which is 1
- Rule: `handoff:state-is-recorded`

| Field          | Type            | Holds                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| -------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `tasks`        | list of objects | `id` and `status` of each open task of the session                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `questions`    | list of objects | `id` and `question` of each open question                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `scripts`      | list of objects | `id`, `slug`, and `state` of each script that did not end                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `subordinates` | list of strings | the names of the live sessions directly below it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `orders`       | list of objects | `id`, `from`, and `text` of each message that starts with `order:` and that the session received in this generation                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `worktrees`    | list of objects | for a captain, each worktree of its project, the main checkout included. For a lieutenant, its folder and each worktree of its task file. For each other session, its folder, when it is in a git repository. The fields are `dir`, `branch`, or null with no branch, `commits`, a list of the full ids since the default branch, empty with no default branch, and `changes`, a list of the paths with uncommitted changes, relative to `dir`. A worktree that the session cannot read has only `dir`, and `unread` with the value `true` |
| `conversation` | string or null  | the id of the conversation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

`handoff new --for refresh` is refused while the session holds an open handoff for a refresh, and names its id. The `generation` of a handoff for a refresh is the one that starts from it, and of a handoff for a restart of the host the one that wrote it. In `agents-army handoff list --json`, `state` is `draft` before its check passed, `waiting` after it, `ready` after the restart of the host, or `closed`. A new story for a `waiting` handoff sets it back to `draft` until the next check passes. An added file and a line in the log change no state. An open handoff is one in any state but `closed`. A handoff for a refresh is `waiting` until the next generation starts, and then `closed`. Where the caller has no open handoff, `agents-army handoff show` with no id uses the one that its generation started from.

### `story.md`

- Encoding and syntax: UTF-8 Markdown, with the headings below in this order
- Rule: `handoff:story-is-complete`

| Heading                 | Required for | Holds                                                                                                                                                                |
| ----------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `## Goal`               | both         | what the work must reach                                                                                                                                             |
| `## Done`               | both         | what is done, with its result                                                                                                                                        |
| `## Why it waits`       | `reboot`     | why the host must restart                                                                                                                                            |
| `## Findings`           | both         | the facts, the errors, and what did not work                                                                                                                         |
| `## Orders that bind`   | both         | each order of the superior that still binds, word for word, with the id of its message, or with its brief as the source                                              |
| `## Running work`       | both         | each pull request, command in the background, and thing that the session watches, with its path or address, and how to start it again when the next process loses it |
| `## Next steps`         | both         | the first action, and the ones after it                                                                                                                              |
| `## Check`              | `reboot`     | how to check the result, and what it must show                                                                                                                       |
| `## If the check fails` | `reboot`     | what to look at, and how to go back                                                                                                                                  |
| `## Words of the user`  | both         | each instruction that still binds, word for word, with its date                                                                                                      |

A part with nothing to say holds the word `None`.
