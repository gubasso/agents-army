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
| `sandbox` | each sandbox in use, and inside of one, each need                                                       | `doctor:category-runs-alone` |
| `places`  | the terminal, the desktop, and the names of the desktops in the configuration                           | `doctor:category-runs-alone` |
| `scripts` | `uv`, the script environment, and the tools of the checks                                               | `doctor:category-runs-alone` |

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
