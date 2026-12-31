# Inbox interface contract

The public interface of `SPEC-inbox.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command               | Flag or argument | Value                                                        | Default         | Rule                             |
| --------------------- | ---------------- | ------------------------------------------------------------ | --------------- | -------------------------------- |
| `agents-army inbox`   | `<id>`           | the item to select                                           | the oldest item | `inbox:one-place-for-everything` |
| `agents-army inbox`   | `--tab`          | `all`, `decisions`, `scripts`, `stuck`, `reboot`, `messages` | `all`           | `inbox:tabs-split-the-kinds`     |
| `agents-army pending` | `--json`         | none                                                         | off             | `inbox:one-place-for-everything` |

For a soldier, `agents-army pending` lists the items that `questions:reminder-is-short` counts for it.

With an `<id>`, `agents-army inbox` opens the box that holds this item, also `Done`, with the item selected. It opens the tab of `--tab` when that tab holds the item, else the tab `all`. When no item has the id, no dashboard opens, and the command ends with 1 and one line that names the id. For a message between soldiers or a handoff for a refresh, this line also names the command that shows it, such as `agents-army message show m42`. An `<id>` that is not a letter of the ids of the items with a number is a wrong use, and ends with 2.

## Keys

The keys of a list and of a decision:

| Key                            | Name                       | Action                                                                        | Rule                                       |
| ------------------------------ | -------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------ |
| `j`, `k`, arrows, click        | `next`, `previous`         | select the next or the previous item                                          | `inbox:item-opens-beside-the-list`         |
| `tab`, `shift-tab`, `1` to `6` | `next-tab`, `previous-tab` | change the tab                                                                | `inbox:tabs-split-the-kinds`               |
| `[`, `]`                       | `previous-box`, `next-box` | change the box                                                                | `inbox:boxes-follow-the-state`             |
| `ctrl-d`, `ctrl-u`, wheel      | `scroll-down`, `scroll-up` | scroll the item                                                               | `inbox:item-opens-beside-the-list`         |
| `e`                            | `edit`                     | open the item in the editor                                                   | `inbox:item-opens-in-the-editor`           |
| `a`                            | `answer`                   | choose an option as the answer                                                | `inbox:edit-can-be-the-answer`             |
| `s`                            | `submit`                   | submit the edit as the answer                                                 | `inbox:edit-can-be-the-answer`             |
| `m`                            | `message`                  | send the edit as a message, or reply to the sender of a message               | `inbox:message-keeps-the-item-open`        |
| `d`                            | `changes`                  | show what the user changed                                                    | `inbox:edit-can-be-the-answer`             |
| `h`                            | `history`                  | show the history                                                              | `inbox:history-is-kept`                    |
| `enter`                        | `go`                       | go to a stuck soldier                                                         | `inbox:go-to-a-stuck-soldier`              |
| `b`                            | `recover`                  | bring back the soldiers of the ready work, in the tab for work after a reboot | `recovery:user-starts-the-recovery`        |
| `x`                            | `end`                      | end an item that needs no answer, such as a message or a failure              | `inbox:boxes-follow-the-state`             |
| `/`                            | `filter`                   | filter the list                                                               | `inbox:filter-narrows-the-list`            |
| `?`                            | `help`                     | open the help                                                                 | `inbox:help-finds-and-runs`                |
| `q`                            | `leave`                    | leave                                                                         | `board:leaving-asks-about-running-scripts` |

The name is the `<action>` of `inbox.keys.<action>`. The arrows, the numbers of the tabs, and the mouse always work as in the table.

The last line shows at least the main keys of the selected item, each with a word for its action, such as `a answer`. It shows the key that counts, also one that the user set, in the form of the tables of the keys, such as `enter go`.

| Selected item       | Main keys, by their names                                          |
| ------------------- | ------------------------------------------------------------------ |
| a decision          | `answer`, `edit`, and `submit` while the item holds an unsent edit |
| a script            | `start`                                                            |
| a stuck soldier     | `go`                                                               |
| a failure           | `end`                                                              |
| work after a reboot | `recover`                                                          |
| a message           | `message`, `end`                                                   |

While the list has the focus, `help` stands in the line, also with no item. Where the line is too narrow, it leaves out whole keys, and `help` last. What the line says about the focus comes first, by `board:keys-reach-only-one-target`.

| Input                           | Keys                                                                                                                                                              |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a confirmation of the dashboard | `y` confirms at once, with no Enter. `n`, `esc`, and Enter refuse. Each other key does nothing                                                                    |
| the answer after `a`            | the number of an option, or the text for an open question, in one line. Enter sends it with no confirmation, and on an empty line it sends nothing. `esc` cancels |
| the filter after `/`            | the list narrows with each letter. Enter goes back to the list and keeps the filter, and `esc` clears it, also later from the list                                |

`m` sends the unsent edit of the item with no confirmation. With no such edit, it opens the item in the editor first, and sends the edit when the editor ends. The message is the text that the user added. If the edit also changed or removed text of the soldier, the message is the exact difference. An edit with no change sends nothing. On an item of a stuck soldier or of a failure, `m` sends the message to the soldier that the item names. With no such soldier, it opens no editor, sends nothing, and says so in one line. The same holds on each item whose soldier is in the archive, by `messages:unknown-receiver-is-refused`, also for the reply to a message. The message never goes to another soldier that has the name now. The line says that the soldier is in the archive, and names `agents-army resume` with its name where this command brings back that soldier. It stands beside the list, where the item shows, and the user sees it with no scroll. An unsent edit stays with the item, also after the soldier came back. If the soldier goes into the archive while the editor is open, `m` sends nothing when the editor ends, and the text stays as the unsent edit. An answer still waits, by `closing:prune-archives-ended-soldiers`. To a soldier that ended and is not in the archive, `m` sends the message, and one line says that it does not run, by `messages:ended-receiver-is-reported`.

## File formats

### The file of a decision, `<id>.md`

- Encoding and syntax: UTF-8 Markdown, with the headings below in this order
- Rule: `inbox:item-opens-beside-the-list`

| Heading              | Written by  | Holds                                                 |
| -------------------- | ----------- | ----------------------------------------------------- |
| `# <id>: <question>` | the soldier | the question in one line                              |
| `## Context`         | the soldier | what the user needs to know                           |
| `## Options`         | the soldier | the numbered options, with the recommended one marked |
| `## Notes`           | the user    | free text                                             |
| `## Messages`        | both        | each message with its author and its time             |

The user can edit every part of the file.

## Configuration keys

| Key                   | Type    | Default                                  | Allowed values                             | Rule                             |
| --------------------- | ------- | ---------------------------------------- | ------------------------------------------ | -------------------------------- |
| `inbox.keys.<action>` | string  | the first key of the table for this name | a key that no other action of the view has | `inbox:main-keys-stay-visible`   |
| `inbox.notify`        | boolean | `true`                                   | `true`, `false`                            | `inbox:one-notification-for-all` |

## Environment variables

| Variable   | Read when                                       | Default when unset | Rule                             |
| ---------- | ----------------------------------------------- | ------------------ | -------------------------------- |
| `VISUAL`   | the user edits an item                          | `EDITOR`           | `inbox:item-opens-in-the-editor` |
| `EDITOR`   | the user edits an item, and `VISUAL` is not set | `vi`               | `inbox:item-opens-in-the-editor` |
| `NO_COLOR` | the dashboard starts                            | color is on        | `inbox:marks-work-without-color` |

## Desktop notification

- Way: the D-Bus service `org.freedesktop.Notifications` on the session bus
- Rule: `inbox:one-notification-for-all`

The urgency is critical, and `expire_timeout` is 0, so the notification does not go away by itself. The body has one line for each item, with its `id`, its soldier, and its `title`. Where the notification service reads markup in the body, the program escapes `&`, `<`, and `>`. A change of the items replaces the notification, with `replaces_id`. The button is an action of the notification. When nothing waits or the dashboard gets the focus, the program removes the notification with `CloseNotification`. A notification that a command shows itself, because the service of the program does not run, has the normal urgency and the `expire_timeout` -1, which is the usual time of the desktop. If no notification service runs, nothing shows, and `agents-army doctor service` names it, with the result that the interface contract of `SPEC-doctor.md` gives.

## Machine output

### `agents-army pending --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `items`
- Rule: `inbox:one-place-for-everything`

```json
{
  "schema_version": 1,
  "items": [
    { "id": "d12", "kind": "decision", "box": "inbox", "soldier": "captain-shop", "title": "Which login method?", "mark": null, "since": "2026-12-28T09:12:00Z", "last": null }
  ]
}
```

| Field     | Type                   | Always present | Meaning                                                                                             |
| --------- | ---------------------- | -------------- | --------------------------------------------------------------------------------------------------- |
| `id`      | string                 | yes            | the id of the item                                                                                  |
| `kind`    | string                 | yes            | `decision`, `script`, `stuck`, `reboot`, or `message`                                               |
| `box`     | string                 | yes            | `inbox`, `drafts`, `queue`, or `sent`                                                               |
| `soldier` | string or null         | yes            | the soldier that waits, or null when the program itself asks or reports                             |
| `title`   | string                 | yes            | the item in one line, by the table below                                                            |
| `mark`    | string or null         | yes            | `needs input` or `needs input?` for a script that waits at a prompt, else null                      |
| `since`   | date and time          | yes            | when it began to wait. For a failure that came again, it is the first time                          |
| `last`    | date and time, or null | yes            | for a failure, the last time it came, which is `since` when it came once. For each other item, null |

| Item                                                           | `id`                               | `title`                              |
| -------------------------------------------------------------- | ---------------------------------- | ------------------------------------ |
| a decision                                                     | `d<number>`                        | the question                         |
| a script                                                       | `s<number>`                        | `<slug>: <reason>`                   |
| a stuck soldier, or a failure                                  | `w<number>`                        | `<kind>: <text>`, by the table below |
| a handoff for a restart of the host                            | the id of the handoff, `h<number>` | the first line below `## Goal`       |
| a soldier with work and no handoff after a restart of the host | `u<number>`                        | `<task>: <summary>`                  |
| a message                                                      | `m<number>`                        | its first line                       |

For each letter, a number is used once. An id never names another item later, also after its item ended or was deleted, and after a restart of the service or the host. The same holds for the `h<number>` of a handoff for a refresh. A new version of a script is the same item and keeps its id. A script with the same slug that is sent after `agents-army script done` is a new item, with a new id. A name that a person or a soldier chooses, such as a slug, the id of a task, or the name of a soldier, can come again.

The program keeps the last number of each letter in its state, and writes it before an item gets the number. A new number is above this one and above the number of each item that exists. If the record of a letter is damaged or missing, the program looks for the highest number of this letter in the items, their history, the messages, and the handoffs. It looks at the start of the service, each time somebody needs a new id with this letter, and once a minute while an item of the program itself waits for one, until the record works again. When it read all of them, it gives the damaged file a free name in the same folder, with its content unchanged, and replaces no file there. Only then it writes a new record with this number, and names both files in the log. It never deletes the damaged file. If it cannot read one of these places, the damaged file stays where it is. In this case, and when it cannot give the free name or cannot write the record, it gives no new id with this letter. A command that needs one is then refused with 1, changes nothing, and names the file. An item that the program itself makes waits, and comes when the record works again. Until then, the dashboard shows one line with the file and the next step, and the one notification says the same. Each item that exists, and each other letter, works on. `agents-army doctor service` gives `failed`, and its next step names the file and the highest number that the program found. Where it could not read a place, it names that place too, and says that the number there can be higher.

Where the task file has a problem, the title of an item `u<number>` is `<task>: <file>: <cause>`, with the task that the soldier worked on last.

The kind and the text of a stuck soldier or a failure, by `program:failure-without-a-screen-is-seen`. Where the program cannot tell a question of the agent from a missing report, the text of the kind `events` begins with `look in the tab for a question`, or with `look in the terminal for a question` for a soldier in the terminal of the user:

| Kind                                      | When                                                                                                                                                                                                                             | Text                                                                                                                                                                                                      |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `permission`, `dialog`, `menu`, `unknown` | the agent waits for the user                                                                                                                                                                                                     | the name of the soldier                                                                                                                                                                                   |
| `draft`                                   | an unsent text stops a close or a refresh                                                                                                                                                                                        | `unsent text in the input line`                                                                                                                                                                           |
| `events`                                  | no event arrived, by `agents:missing-events-are-found`, or a report is missing, by `soldiers:start-is-confirmed`                                                                                                                 | the part with no report, where one is missing, and `agents-army agent settings <agent>`, or `agents-army doctor agents` for a plugin that comes with `{plugin}`, and then `agents-army restart <soldier>` |
| `brief`                                   | the turn with the notice of the first message ended, and the soldier did not read the message, by `agents:own-sandbox-is-tested`                                                                                                 | `this soldier did not read its brief: possibly its commands do not reach the service`                                                                                                                     |
| `handoff`                                 | three checks failed, by `refresh:refresh-needs-a-passed-handoff`                                                                                                                                                                 | the first problem                                                                                                                                                                                         |
| `terminal`                                | a soldier waits for a terminal of the user, or the program cannot reach its terminal                                                                                                                                             | `agents-army resume <soldier>`                                                                                                                                                                            |
| `failure`                                 | a command failed where nobody reads its error, or other work of the service failed, a new conversation that does not start included, or a soldier closed and did not come back, by `soldiers:failed-change-restores-the-soldier` | the cause. When several failures share one item, the cause of the first one                                                                                                                               |
| `message`                                 | a text waits for a soldier and does not arrive, by `messages:idle-soldier-wakes-up`                                                                                                                                              | the id of the text, the reason, and what to do, such as `type one text to this soldier`                                                                                                                   |

A text in the input line of an agent that nobody sent stands in no file of the program, also not for a moment. No title, notification, log, error, or output of a command holds it. Only the dashboard shows it, in the item in full, and the program reads it from the screen of the agent each time, also after a restart of the service. For that, the command of the action `screen` of a terminal profile gives the text to the service, which holds it only in memory. An agent that reaches the terminal itself can still read it there, by the interface contract of `SPEC-places.md`. Where it cannot read the screen, the item says `cannot read the text here: look in the tab` in its place. The file of the item, its history, and an ended item have only the fixed text of the table.

The user ends an item `failure` with the key `x`. Such an item of a refresh also goes away when the refresh ends, and one of a soldier that did not come back when that soldier runs again. The item in full holds the soldier, the cause, and each next step. For a failure, it also holds the lines `First time: <time>` and `Last time: <time>`, with the same time when the failure came once. Where all failures of a soldier, or of the agents that are no soldier, share one item, the error stands below each of the two times, with its caller where the item is for the agents that are no soldier, and the item also holds the line `Failures: <number>` and the path of the log. The first and the last failure go by their own times, and not by the time when the service learned of them. So an earlier failure that it learns of later takes the title and the first time, with its error.
