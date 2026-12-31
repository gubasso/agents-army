# Sandbox interface contract

The public interface of `SPEC-sandbox.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                      | Flag or argument | Value | Default | Rule                                     |
| ---------------------------- | ---------------- | ----- | ------- | ---------------------------------------- |
| `agents-army sandbox needs`  | `--json`         | none  | off     | `sandbox:needs-are-few-and-printed`      |
| `agents-army doctor sandbox` | `--json`         | none  | off     | `sandbox:sandbox-is-checked-from-inside` |

## Environment variables

The program sets these variables for each soldier. Each value is an absolute path with no link and no `..` in it.

| Variable                 | Meaning                                             | Rule                                     |
| ------------------------ | --------------------------------------------------- | ---------------------------------------- |
| `AGENTS_ARMY_SOCKET`     | the socket of the soldier                           | `sandbox:folders-exist-before-the-start` |
| `AGENTS_ARMY_SOCKET_DIR` | the folder of that socket, which holds nothing else | `sandbox:folders-exist-before-the-start` |
| `AGENTS_ARMY_SCRATCH`    | the scratch folder of the soldier                   | `sandbox:folders-exist-before-the-start` |

The commands of the program need only `AGENTS_ARMY_SOCKET`, so it is the only one of these variables in the output of `agents-army sandbox needs`. The other two name folders for the agent and for the tool around it. When `agents-army event` or `agents-army message wait` needs the scratch folder and `AGENTS_ARMY_SCRATCH` is not set, it finds the folder by the name of the soldier in the path of the socket. When a soldier gets a new name, both folders get the paths of that name before its new process starts.

## Machine output

### `agents-army sandbox needs --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `needs`
- Rule: `sandbox:needs-are-few-and-printed`

| Field      | Type           | Always present | Meaning                                                                              |
| ---------- | -------------- | -------------- | ------------------------------------------------------------------------------------ |
| `kind`     | string         | yes            | `folder`, `socket`, `program`, or `variable`                                         |
| `value`    | string         | yes            | the path, or the name of the variable                                                |
| `write`    | boolean        | yes            | whether the soldier writes there                                                     |
| `why`      | string         | yes            | the reason in one line                                                               |
| `only_for` | string or null | yes            | `python-scripts`, `agent-plugin`, `agent-rules`, or null for a need of every soldier |
