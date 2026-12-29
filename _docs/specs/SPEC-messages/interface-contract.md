# Messages interface contract

The public interface of `SPEC-messages.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                    | Flag or argument | Value                                              | Default  | Rule                                     |
| ---------------------------------------------------------- | ---------------- | -------------------------------------------------- | -------- | ---------------------------------------- |
| `agents-army message <session>`, or `user` as the receiver | `<text>`         | text, or `-` for stdin                             | required | `messages:message-arrives-once`          |
| `agents-army message show <id>`                            | none             | none                                               | none     | `messages:message-starts-with-its-state` |
| `agents-army message list`                                 | `--json`         | none                                               | off      | `messages:message-arrives-once`          |
| `agents-army message wait`                                 | `--exit-code`    | the exit code when it prints a text, from 0 to 255 | 0        | `messages:idle-session-wakes-up`         |

`agents-army message wait` is for an agent that wakes up when a command in the background ends. It waits until a text of the program is there for its own session and no turn runs. Then it prints each waiting text on stdout, in the form below, and these texts count as delivered. From then on, the session works until its next `turn_ended`, also when no event `prompt` arrives. It prints nothing while an accepted refresh, a restart, or a retirement whose report is sent waits for the end of the turn or runs. A waiting text then goes to the new process. The request for the report of a retirement still wakes an idle session. It prints nothing and ends with 0 when a turn starts, when the session ends or gets a new process, or when a newer `message wait` of the same session starts. It uses no processor time while it waits, and it goes on when the service starts again. While it cannot reach the service, it tries again.

It counts only for the agent of the session itself, as an event does by `agents:event-counts-for-its-own-session`. In an agent inside that one, and in an agent that is no session, it prints nothing, ends with 0 at once, and ends no other `message wait`.

## File formats

### A message

- Encoding and syntax: UTF-8 text
- Rule: `messages:message-starts-with-its-state`

| First word  | Meaning                                                                   |
| ----------- | ------------------------------------------------------------------------- |
| `order:`    | the superior gives work. Only the direct superior and the user can use it |
| `done:`     | the work of an order ended                                                |
| `blocked:`  | the work cannot go on, with the cause                                     |
| `question:` | the sender needs an answer of the receiver                                |
| `info:`     | the receiver needs to know it for its own work                            |

In `agents-army message list --json`, `state` is the first word with no colon, or null when the message starts with no word of the table, as a message of the user can. The list holds each message that the caller sent or received. The first message of a session is one of them, from `agents-army`. `delivered` is a boolean. `agents-army message show` prints only a message that the caller sent or received, and refuses each other one. The user can read every message. `from` and `to` are the present names of the two sessions, `user`, or `agents-army` for a message of the program itself.

It arrives in this form, where the program writes the first line:

```text
[message m42 from captain-shop, captain, your superior]
order: use the magic link for the login
```

A message of the user has no rank in its heading: `[message m2 from user]`, or `[message m2 from user, your superior]` for a session directly under the user. An order of the user binds in both cases.

After a refresh of the sender, its generation stands behind its name in the heading, as in `from captain-shop, generation 2, captain`. The first generation has no such part.

Only the program writes a heading, which is a line that starts with `[message` or `[answer to` and a space. A line of a text that starts so, also after spaces, arrives with `>` and a space in front of it. `agents-army message show` and `agents-army message list --json` give the text as its sender wrote it. For a final report, `agents-army message show` also gives the part `## Worktrees` that the program added.

## Configuration keys

| Key               | Type    | Default | Allowed values  | Rule                                     |
| ----------------- | ------- | ------- | --------------- | ---------------------------------------- |
| `messages.inline` | integer | 4000    | 0 or more bytes | `messages:message-starts-with-its-state` |
