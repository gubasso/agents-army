# Prompts interface contract

The public interface of `SPEC-prompts.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry.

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
