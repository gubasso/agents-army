# Chain interface contract

The public interface of `SPEC-chain.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                         | Flag or argument | Value                     | Default                                                                                             | Rule                                      |
| ------------------------------- | ---------------- | ------------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `agents-army move <soldier>`    | `<superior>`     | a soldier name, or `user` | required                                                                                            | `chain:user-decides-a-move`               |
| `agents-army move <soldier>`    | `--order`        | an id of an authorization | required for a soldier                                                                              | `chain:user-decides-a-move`               |
| `agents-army adopt <soldier>`   | `<rank>`         | a rank                    | required                                                                                            | `chain:rank-has-allowed-superiors`        |
| `agents-army adopt <soldier>`   | `--superior`     | a soldier name, or `user` | the caller. For an aide, the captain that makes the call, else the general. For a general, the user | `chain:rank-has-allowed-superiors`        |
| `agents-army adopt <soldier>`   | `--order`        | an id of an authorization | required for a soldier                                                                              | `chain:user-decides-a-move`               |
| `agents-army promote <soldier>` | `<rank>`         | a rank                    | required                                                                                            | `chain:rank-has-allowed-superiors`        |
| `agents-army promote <soldier>` | `--order`        | an id of an authorization | required for a soldier, where the superior changes or the user works with the target                | `chain:user-decides-a-move`               |
| `agents-army prune`             | `--dry-run`      | none                      | off                                                                                                 | `closing:prune-archives-ended-soldiers`   |
| `agents-army list`              | `--json`         | none                      | off                                                                                                 | `chain:unknown-soldier-stands-under-user` |

As the value of `<superior>` and of `--superior`, `general` means the general, whatever its name is.

## Configuration keys

| Key                                             | Type    | Default | Allowed values  | Rule                          |
| ----------------------------------------------- | ------- | ------- | --------------- | ----------------------------- |
| `ranks.captain.edits`, `ranks.lieutenant.edits` | boolean | `false` | `true`, `false` | `chain:coordinators-delegate` |

## Machine output

### `agents-army list --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `soldiers`
- Rule: `chain:unknown-soldier-stands-under-user`

```json
{
  "schema_version": 1,
  "soldiers": [
    { "name": "captain-shop", "rank": "captain", "superior": "general", "task": null }
  ]
}
```

| Field      | Type           | Always present | Meaning                                                        |
| ---------- | -------------- | -------------- | -------------------------------------------------------------- |
| `name`     | string         | yes            | the name of the soldier                                        |
| `rank`     | string or null | yes            | one of the six ranks, or null for a soldier of another program |
| `superior` | string         | yes            | the name of the superior, or `user`                            |
| `task`     | string or null | yes            | the id of the task that the soldier works on                   |
