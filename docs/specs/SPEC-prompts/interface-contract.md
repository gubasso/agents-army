# Prompts interface contract

The public interface of `SPEC-prompts.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry.

## File formats

### A prompt as a step in YAML

- Encoding and syntax: one step of a script in YAML
- Rule: `prompts:each-kind-is-clear`

```yaml
- pause: { text: "Revoke the old token in the settings of the forge." }
- ask: { save: version, text: "The version to release.", default: "1.4.0" }
- secret: { save: token, text: "A new forge token with the repo scope." }
- confirm: { text: "Publish 1.4.0 now?" }
- choose:
    save: target
    text: "Where do we deploy?"
    default: staging
    options:
      - staging
      - { value: production, impossible: "the tests failed" }
```

| Kind      | Field     | Required | Meaning                                                          |
| --------- | --------- | -------- | ---------------------------------------------------------------- |
| each      | `text`    | yes      | what the user does, types, or decides                            |
| `ask`     | `save`    | yes      | the name of the value for a later step                           |
| `ask`     | `default` | no       | the value that Enter takes                                       |
| `secret`  | `save`    | yes      | the name for the `input` of a later step                         |
| `confirm` | `else`    | no       | `stop`, or `skip` to leave out the next step. Without it, `stop` |
| `choose`  | `save`    | yes      | the name of the value for a later step                           |
| `choose`  | `default` | yes      | the value that Enter takes, one of the possible options          |
| `choose`  | `options` | yes      | two or more values, each with an optional `impossible` reason    |

A name in `save` has the form that the contract of `SPEC-script-files.md` gives for the name of a value. Another form gives `shape/invalid`. An empty `default` of `ask` counts as no default, also in Python, so Enter asks again.

### A prompt in Python

- Encoding and syntax: functions of the module `agents_army`
- Rule: `prompts:each-kind-is-clear`

| Function                                | Returns                                   | Rule                                 |
| --------------------------------------- | ----------------------------------------- | ------------------------------------ |
| `pause(text)`                           | nothing                                   | `prompts:enter-is-the-safe-answer`   |
| `ask(text, default=...)`                | a string                                  | `prompts:enter-is-the-safe-answer`   |
| `secret(text)`                          | a `Secret`, which prints as `hidden`      | `prompts:secret-stays-hidden`        |
| `run(args, input=secret, line_end=...)` | nothing                                   | `prompts:secret-goes-to-one-command` |
| `confirm(text, stop=True)`              | nothing. With `stop=False`, true or false | `prompts:only-yes-confirms`          |
| `choose(text, options, default=...)`    | one of the options                        | `prompts:choice-shows-every-option`  |

## The words on the screen

`ctrl-c` stops the script at each prompt. The record keeps the name of the YAML field as `kind`, also for a script in Python.

| `kind` in the record | Word on the screen | Keys that work                     | `answer` in the record  |
| -------------------- | ------------------ | ---------------------------------- | ----------------------- |
| `pause`              | `pause`            | Enter goes on                      | `continued`             |
| `ask`                | `value`            | text, and Enter                    | the text                |
| `secret`             | `secret`           | hidden text, and Enter             | `received, hidden`      |
| `confirm`            | `yes or no`        | `y` or `n`, and Enter              | `yes` or `no`           |
| `choose`             | `choice`           | the number of an option, and Enter | the value of the option |

## The manual

Rule: `program:manual-is-inside`

The topic `prompts` says that the host decides about a core dump of a command that gets a secret, such as `gh`. A core dump is the copy of the memory that a host can keep after a crash.
