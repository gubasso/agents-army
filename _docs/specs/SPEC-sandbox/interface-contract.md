# Sandbox interface contract

The public interface of `SPEC-sandbox.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                         | Flag or argument | Value                         | Default                | Rule                                           |
| --------------------------------------------------------------- | ---------------- | ----------------------------- | ---------------------- | ---------------------------------------------- |
| `agents-army open`, `agents-army resume`, `agents-army restart` | `--sandbox`      | the name of a sandbox profile | from the configuration | `sandbox:sandbox-comes-from-the-configuration` |
| `agents-army sandbox needs`                                     | `--json`         | none                          | off                    | `sandbox:needs-are-few-and-printed`            |
| `agents-army doctor sandbox`                                    | `--json`         | none                          | off                    | `sandbox:sandbox-is-checked-from-inside`       |

## File formats

### A sandbox profile, `sandboxes/<sandbox>.toml` in the configuration folder

- Encoding and syntax: UTF-8 TOML
- Rule: `sandbox:profile-adds-a-sandbox`

```toml
command = ["cage", "--write={socket_dir}", "--write={scratch}", "--write={dir}", "--", "{agent}"]
check = ["cage", "--version"]
```

| Field     | Required | Meaning                                                                                               |
| --------- | -------- | ----------------------------------------------------------------------------------------------------- |
| `command` | yes      | the command of the sandbox. `"{agent}"` stands for the command of the agent with all of its arguments |
| `check`   | no       | a command that ends with 0 when the tool works on this host                                           |

The words in braces are `{agent}`, `{dir}`, `{socket_dir}`, `{scratch}`, and `{program}`.

## Configuration keys

| Key                    | Type   | Default           | Allowed values        | Rule                                           |
| ---------------------- | ------ | ----------------- | --------------------- | ---------------------------------------------- |
| `sandbox.default`      | string | `none`            | the name of a profile | `sandbox:sandbox-comes-from-the-configuration` |
| `ranks.<rank>.sandbox` | string | `sandbox.default` | the name of a profile | `sandbox:sandbox-comes-from-the-configuration` |

A section `projects."<path>"` can hold `sandbox`, and the same key of `ranks` for that project.

## Environment variables

The program sets these variables in each session.

| Variable              | Meaning                           | Rule                                     |
| --------------------- | --------------------------------- | ---------------------------------------- |
| `AGENTS_ARMY_SOCKET`  | the socket of the session         | `sandbox:folders-exist-before-the-start` |
| `AGENTS_ARMY_SCRATCH` | the scratch folder of the session | `sandbox:folders-exist-before-the-start` |

## Machine output

### `agents-army sandbox needs --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `needs`
- Rule: `sandbox:needs-are-few-and-printed`

| Field      | Type           | Always present | Meaning                                               |
| ---------- | -------------- | -------------- | ----------------------------------------------------- |
| `kind`     | string         | yes            | `folder`, `socket`, `program`, or `variable`          |
| `value`    | string         | yes            | the path, or the name of the variable                 |
| `write`    | boolean        | yes            | whether the session writes there                      |
| `why`      | string         | yes            | the reason in one line                                |
| `only_for` | string or null | yes            | `python-scripts`, or null for a need of every session |
