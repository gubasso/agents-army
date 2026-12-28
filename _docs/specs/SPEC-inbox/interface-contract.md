# Inbox interface contract

The public interface of `SPEC-inbox.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command               | Flag or argument | Value                                                        | Default         | Rule                             |
| --------------------- | ---------------- | ------------------------------------------------------------ | --------------- | -------------------------------- |
| `agents-army inbox`   | `<id>`           | the item to select                                           | the oldest item | `inbox:one-place-for-everything` |
| `agents-army inbox`   | `--tab`          | `all`, `decisions`, `scripts`, `stuck`, `reboot`, `messages` | `all`           | `inbox:tabs-split-the-kinds`     |
| `agents-army pending` | `--json`         | none                                                         | off             | `inbox:one-place-for-everything` |

## Keys

The keys of a list and of a decision:

| Key                            | Action                                                                        | Rule                                       |
| ------------------------------ | ----------------------------------------------------------------------------- | ------------------------------------------ |
| `j`, `k`, arrows, click        | select the next or the previous item                                          | `inbox:item-opens-beside-the-list`         |
| `tab`, `shift-tab`, `1` to `6` | change the tab                                                                | `inbox:tabs-split-the-kinds`               |
| `[`, `]`                       | change the box                                                                | `inbox:boxes-follow-the-state`             |
| `ctrl-d`, `ctrl-u`, wheel      | scroll the item                                                               | `inbox:item-opens-beside-the-list`         |
| `e`                            | open the item in the editor                                                   | `inbox:item-opens-in-the-editor`           |
| `a`                            | choose an option as the answer                                                | `inbox:edit-can-be-the-answer`             |
| `s`                            | submit the edit as the answer                                                 | `inbox:edit-can-be-the-answer`             |
| `m`                            | send the edit as a message, or reply to the sender of a message               | `inbox:message-keeps-the-item-open`        |
| `d`                            | show what the user changed                                                    | `inbox:edit-can-be-the-answer`             |
| `h`                            | show the history                                                              | `inbox:history-is-kept`                    |
| `enter`                        | go to a stuck session                                                         | `inbox:go-to-a-stuck-session`              |
| `b`                            | bring back the sessions of the ready work, in the tab for work after a reboot | `recovery:user-starts-the-recovery`        |
| `x`                            | end an item that needs no answer, such as a message or a failure              | `inbox:boxes-follow-the-state`             |
| `/`                            | filter the list                                                               | `inbox:filter-narrows-the-list`            |
| `?`                            | open the help                                                                 | `inbox:help-finds-and-runs`                |
| `q`                            | leave                                                                         | `board:leaving-asks-about-running-scripts` |

## File formats

### The file of a decision, `<id>.md`

- Encoding and syntax: UTF-8 Markdown, with the headings below in this order
- Rule: `inbox:item-opens-beside-the-list`

| Heading              | Written by  | Holds                                                 |
| -------------------- | ----------- | ----------------------------------------------------- |
| `# <id>: <question>` | the session | the question in one line                              |
| `## Context`         | the session | what the user needs to know                           |
| `## Options`         | the session | the numbered options, with the recommended one marked |
| `## Notes`           | the user    | free text                                             |
| `## Messages`        | both        | each message with its author and its time             |

The user can edit every part of the file.

## Configuration keys

| Key                   | Type    | Default              | Allowed values                             | Rule                             |
| --------------------- | ------- | -------------------- | ------------------------------------------ | -------------------------------- |
| `inbox.keys.<action>` | string  | the key of the table | a key that no other action of the view has | `inbox:main-keys-stay-visible`   |
| `inbox.notify`        | boolean | `true`               | `true`, `false`                            | `inbox:one-notification-for-all` |

## Environment variables

| Variable   | Read when                                       | Default when unset | Rule                             |
| ---------- | ----------------------------------------------- | ------------------ | -------------------------------- |
| `VISUAL`   | the user edits an item                          | `EDITOR`           | `inbox:item-opens-in-the-editor` |
| `EDITOR`   | the user edits an item, and `VISUAL` is not set | `vi`               | `inbox:item-opens-in-the-editor` |
| `NO_COLOR` | the dashboard starts                            | color is on        | `inbox:marks-work-without-color` |

## Desktop notification

- Way: the D-Bus service `org.freedesktop.Notifications` on the session bus
- Rule: `inbox:one-notification-for-all`

A changed count replaces the notification, with `replaces_id`. The button is an action of the notification. When nothing waits or the dashboard gets the focus, the program removes the notification with `CloseNotification`. If no such service runs, nothing shows, and `agents-army doctor service` prints a note.

## Machine output

### `agents-army pending --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `items`
- Rule: `inbox:one-place-for-everything`

```json
{
  "schema_version": 1,
  "items": [
    { "id": "d12", "kind": "decision", "box": "inbox", "session": "captain-shop", "title": "Which login method?", "since": "2026-12-28T09:12:00Z" }
  ]
}
```

| Field     | Type           | Always present | Meaning                                                                 |
| --------- | -------------- | -------------- | ----------------------------------------------------------------------- |
| `id`      | string         | yes            | the id of the item                                                      |
| `kind`    | string         | yes            | `decision`, `script`, `stuck`, `reboot`, or `message`                   |
| `box`     | string         | yes            | `inbox`, `drafts`, `queue`, or `sent`                                   |
| `session` | string or null | yes            | the session that waits, or null when the program itself asks or reports |
| `title`   | string         | yes            | the item in one line                                                    |
| `since`   | date and time  | yes            | when it began to wait                                                   |
