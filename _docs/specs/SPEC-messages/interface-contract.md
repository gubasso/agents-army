# Messages interface contract

The public interface of `SPEC-messages.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                    | Flag or argument | Value                  | Default  | Rule                                     |
| ---------------------------------------------------------- | ---------------- | ---------------------- | -------- | ---------------------------------------- |
| `agents-army message <session>`, or `user` as the receiver | `<text>`         | text, or `-` for stdin | required | `messages:message-arrives-once`          |
| `agents-army message show <id>`                            | none             | none                   | none     | `messages:message-starts-with-its-state` |
| `agents-army message list`                                 | `--json`         | none                   | off      | `messages:message-arrives-once`          |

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

It arrives in this form, where the program writes the first line:

```text
[message m42 from captain-shop, captain, your superior]
order: use the magic link for the login
```

## Configuration keys

| Key               | Type    | Default | Allowed values  | Rule                                     |
| ----------------- | ------- | ------- | --------------- | ---------------------------------------- |
| `messages.inline` | integer | 4000    | 0 or more bytes | `messages:message-starts-with-its-state` |
