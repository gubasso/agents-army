# Recovery interface contract

The public interface of `SPEC-recovery.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command               | Flag or argument | Value                | Default                         | Rule                                    |
| --------------------- | ---------------- | -------------------- | ------------------------------- | --------------------------------------- |
| `agents-army recover` | `--list`         | none                 | off                             | `recovery:restart-is-detected`          |
| `agents-army recover` | `<soldier>`      | an owner, repeatable | the owner of each ready handoff | `recovery:user-starts-the-recovery`     |
| `agents-army recover` | `--unplanned`    | none                 | off                             | `recovery:unplanned-restart-is-offered` |

## Machine output

### `agents-army recover --list`

- Stream: stdout
- Format: one line for each item, with a tab between its id, `ready`, `waiting`, or `unplanned`, the soldier, and the title of the item. With no item, it prints nothing
- Rule: `recovery:restart-is-detected`

For a soldier, it lists only the items of itself and of the soldiers below it. The general and the user get all.

### `agents-army recover`

- Stream: stdout
- Format: one line for each soldier, with one of the words below, the name, and the cause where one exists
- Rule: `recovery:superior-comes-first`

| Word      | Meaning                                                 |
| --------- | ------------------------------------------------------- |
| `resumed` | the soldier runs again                                  |
| `running` | it ran already, and has its handoff                     |
| `skipped` | its superior did not come back                          |
| `failed`  | it did not start. The command ends with the exit code 1 |
