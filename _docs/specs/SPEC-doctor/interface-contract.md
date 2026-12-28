# Doctor interface contract

The public interface of `SPEC-doctor.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command              | Flag or argument | Value                 | Default                                   | Rule                                  |
| -------------------- | ---------------- | --------------------- | ----------------------------------------- | ------------------------------------- |
| `agents-army doctor` | `<category>`     | one of the categories | every category, in the order of the table | `doctor:category-runs-alone`          |
| `agents-army doctor` | `--json`         | none                  | off                                       | `doctor:each-problem-has-a-next-step` |

## Categories

| Category  | Checks                                                                                                  | Rule                         |
| --------- | ------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `service` | the unit, the sockets, the version, the files of the state, and the service of the desktop notification | `doctor:category-runs-alone` |
| `config`  | each file, key, value, and rule                                                                         | `doctor:category-runs-alone` |
| `agents`  | each agent in use: the program, its version, its settings, and its gaps                                 | `doctor:category-runs-alone` |
| `sandbox` | inside a sandbox, each need, and what is open without a need                                            | `doctor:category-runs-alone` |
| `places`  | the terminal, the desktop, and the names of the desktops in the configuration                           | `doctor:category-runs-alone` |
| `scripts` | `uv`, the script environment, and the tools of the checks                                               | `doctor:category-runs-alone` |

These results are fixed:

| What the check finds                                                                                                                                  | Result                                    |
| ----------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `uv` is missing                                                                                                                                       | `failed`                                  |
| the script environment is not built yet. The first check of a script in Python builds it                                                              | `note`                                    |
| no service of the desktop notification runs                                                                                                           | `note`                                    |
| an agent in use is older than `version.lowest`. The next step names the lowest version that works                                                     | `failed`                                  |
| the `version.args` of an agent in use fails, or prints no number. The check shows its output                                                          | `failed`                                  |
| inside a sandbox, a need of every session is closed                                                                                                   | `failed`                                  |
| inside a sandbox, a need only for scripts in Python is closed                                                                                         | `note`                                    |
| inside a sandbox, a part of the state or another socket of the program is open that no session needs, or the configuration folder is open for writing | `failed`                                  |
| `agents-army doctor sandbox` runs outside a session, or in one with no sandbox                                                                        | `skipped`, for each check from the inside |

The `version.args` of an agent can change files of that agent, as each of its starts does. The program itself changes none.

## Machine output

### `agents-army doctor --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `checks`
- Rule: `doctor:each-problem-has-a-next-step`

| Field      | Type           | Always present | Meaning                              |
| ---------- | -------------- | -------------- | ------------------------------------ |
| `category` | string         | yes            | the category                         |
| `check`    | string         | yes            | a fixed name of the check            |
| `result`   | string         | yes            | `ok`, `note`, `skipped`, or `failed` |
| `text`     | string         | yes            | what the check found                 |
| `next`     | string or null | yes            | the next step                        |
