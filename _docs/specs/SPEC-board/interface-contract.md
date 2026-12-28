# Board interface contract

The public interface of `SPEC-board.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Keys

The keys of the list of scripts, beside the keys of each list:

| Key     | Action                                  | Rule                              |
| ------- | --------------------------------------- | --------------------------------- |
| `r`     | start the script, or each marked script | `board:start-is-one-key`          |
| `R`     | start every script of the list          | `board:start-is-one-key`          |
| `space` | mark a script                           | `board:start-is-one-key`          |
| `u`     | take a script back from the queue       | `queue:queued-script-can-go-back` |

While a script shows its live output, each key below follows the prefix key `ctrl-b`. The prefix key twice sends it to the script once.

| Key after the prefix | Action                                 | Rule                                       |
| -------------------- | -------------------------------------- | ------------------------------------------ |
| `j`, `k`             | select the next or the previous script | `board:keys-reach-only-one-target`         |
| `[`                  | scroll the output, until `q`           | `board:keys-reach-only-one-target`         |
| `x`                  | stop the script, after a confirmation  | `board:keys-reach-only-one-target`         |
| `?`                  | open the help                          | `inbox:help-finds-and-runs`                |
| `q`                  | leave                                  | `board:leaving-asks-about-running-scripts` |

## Configuration keys

| Key            | Type   | Default  | Allowed values             | Rule                               |
| -------------- | ------ | -------- | -------------------------- | ---------------------------------- |
| `inbox.prefix` | string | `ctrl-b` | a key with `ctrl` or `alt` | `board:keys-reach-only-one-target` |
