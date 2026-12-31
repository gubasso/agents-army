# Rules interface contract

The public interface of `SPEC-rules.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                         | Flag or argument | Value                 | Default                           | Rule                            |
| ------------------------------- | ---------------- | --------------------- | --------------------------------- | ------------------------------- |
| `agents-army rules show <rank>` | `--project`      | a folder of a project | the project of the current folder | `rules:rules-show-their-source` |
| `agents-army rules show <rank>` | `--json`         | none                  | off                               | `rules:rules-show-their-source` |

## File formats

### A rule file, `rules/<name>.toml` in the configuration folder

- Encoding and syntax: UTF-8 TOML, with one table for each rule. The folder can hold several files
- Rule: `rules:user-changes-any-rule`

```toml
[push-goes-to-the-user]
off = true
projects = ["~/Projects/shop"]

[push-your-own-branch]
ranks = ["worker"]
projects = ["~/Projects/shop"]
text = "Push your own branch after its checks passed."
```

| Field      | Required       | Meaning                                                                                               |
| ---------- | -------------- | ----------------------------------------------------------------------------------------------------- |
| `text`     | for a new rule | the text of the rule                                                                                  |
| `ranks`    | no             | the ranks that get it. Without it, a new rule holds for every rank, and a shipped one keeps its ranks |
| `projects` | no             | the projects where this table holds. Without it, all of them. A path can hold `*`                     |
| `off`      | no             | `true` ends the rule                                                                                  |

If two files change the same rule for the same project, the program names both as a mistake. Each command looks only at its own project, so this mistake stops no work in another one. `agents-army doctor config` also looks at each project that exists and that a path names with no `*`. No command searches the disk for projects that match.
