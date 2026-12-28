# Board interface contract

The public interface of `SPEC-board.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Keys

The keys of the list of scripts, beside the keys of each list:

| Key     | Name        | Action                                                                                         | Rule                               |
| ------- | ----------- | ---------------------------------------------------------------------------------------------- | ---------------------------------- |
| `r`     | `start`     | start the script, or each marked script                                                        | `board:start-is-one-key`           |
| `R`     | `start-all` | start every script of the list                                                                 | `board:start-is-one-key`           |
| `space` | `mark`      | mark a script                                                                                  | `board:start-is-one-key`           |
| `u`     | `take-back` | take a script back from the queue                                                              | `queue:queued-script-can-go-back`  |
| `enter` | `go`        | move the focus to the output of a running script, and back to the list after that script ended | `board:keys-reach-only-one-target` |

While the live output of a script has the focus, each key below follows the prefix key `ctrl-b`. The prefix key twice sends it to the script once.

| Key after the prefix | Name               | Action                                                           | Rule                                       |
| -------------------- | ------------------ | ---------------------------------------------------------------- | ------------------------------------------ |
| `j`, `k`             | `next`, `previous` | select the next or the previous script                           | `board:keys-reach-only-one-target`         |
| `l`                  | `list`             | move the focus to the list, where each key of a list works again | `board:keys-reach-only-one-target`         |
| `[`                  | `scroll`           | scroll the output, until `q`                                     | `board:keys-reach-only-one-target`         |
| `x`                  | `stop`             | stop the script, after a confirmation                            | `board:keys-reach-only-one-target`         |
| `?`                  | `help`             | open the help                                                    | `inbox:help-finds-and-runs`                |
| `q`                  | `leave`            | leave                                                            | `board:leaving-asks-about-running-scripts` |

Each name of both tables is also an `<action>` of `inbox.keys.<action>`. A name that stands in several tables is one action with one key. The configured key counts in each of these tables, and after the prefix key where the table says so.

At the question of `board:leaving-asks-about-running-scripts`, `g` and Enter let the scripts go on, `s` stops them and takes the queue back to the inbox, and `esc` stays in the dashboard.

Each key closes the summary of `board:summary-names-each-result`, and does nothing else.

## Configuration keys

| Key            | Type   | Default  | Allowed values             | Rule                               |
| -------------- | ------ | -------- | -------------------------- | ---------------------------------- |
| `inbox.prefix` | string | `ctrl-b` | a key with `ctrl` or `alt` | `board:keys-reach-only-one-target` |
