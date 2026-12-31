# Config interface contract

The public interface of `SPEC-config.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                                          | Flag or argument         | Value                      | Default                           | Rule                                  |
| -------------------------------------------------------------------------------- | ------------------------ | -------------------------- | --------------------------------- | ------------------------------------- |
| `agents-army config list`                                                        | `--json`                 | none                       | off                               | `config:list-shows-the-values-in-use` |
| `agents-army config get <key>`                                                   | `--all-levels`, `--json` | none                       | off                               | `config:one-key-shows-every-level`    |
| `agents-army config options`                                                     | `<key>`                  | a key, or the start of one | every key                         | `config:options-show-what-exists`     |
| `agents-army config options`                                                     | `--json`                 | none                       | off                               | `config:options-show-what-exists`     |
| `agents-army config list`, `agents-army config get`, `agents-army doctor config` | `--general`              | none                       | off                               | `config:list-shows-the-values-in-use` |
| `agents-army config list`, `agents-army config get`, `agents-army doctor config` | `--project`              | a folder of a project      | the project of the current folder | `config:list-shows-the-values-in-use` |

## File formats

### The configuration folder, `$XDG_CONFIG_HOME/agents-army/`

- Encoding and syntax: the files below
- Rule: `config:user-file-replaces-a-shipped-one`

| Path                        | Holds                                              |
| --------------------------- | -------------------------------------------------- |
| `config.toml`               | the general values, and a section for each project |
| `agents/<agent>.toml`       | an agent profile                                   |
| `terminals/<terminal>.toml` | a terminal profile                                 |
| `desktops/<desktop>.toml`   | a desktop profile                                  |
| `rules/<name>.toml`         | changes of the rules                               |
| `scripts/pyproject.toml`    | the environment of the scripts in Python           |
| `scripts/templates/<name>`  | a template of a script                             |

### `config.toml`

- Encoding and syntax: UTF-8 TOML
- Rule: `config:highest-level-wins`

```toml
[agents]
default = "claude"

[[agents.list]]
id = "claude"
command = ["claude"]

[[agents.list]]
id = "codex"
command = ["codex"]

[ranks.worker]
agent = "codex"

[projects."~/Projects/shop"]
agent = "codex"

[projects."~/Projects/shop".ranks.worker]
agent = "claude"
```

With the default sandbox of Codex, the entry `codex` also needs a setting for its sandbox, by the contract of `SPEC-agents.md`.

The root of a project is the main checkout of its repository. A bare repository has no main checkout, so a folder of it is no project, and neither is a worktree of it. A git folder that names another repository in its file `commondir` belongs to that one only when it stands in the folder `worktrees` of it, as each worktree of git does. In every other case, it is a repository of its own. A pointer in `.git`, as a file or as a link, counts only when both sides name each other: the folder names the repository, and the repository names this folder. A repository names its linked worktrees in its folder `worktrees`, and its main checkout by `core.worktree` or by the place of its own `.git`. Otherwise, the folder itself is the project, and the output says in one line that its pointer does not count. The check of the watched files is then not possible there, by `scripts:changed-tools-show-first`. Where no sandbox closes the other repository, a soldier can change both sides, and then gets the keys of that project. This is a known risk. So the keys of a project are a choice and no barrier: a limit that must hold belongs in the command of `agents.list`. Where the git folder stands apart from the checkout, `core.worktree` of the repository names the root, as in a submodule. It counts only when the `.git` in the folder that it names leads back to this repository. Without that value, as after `git clone --separate-git-dir`, git does not record where the main checkout is. Such a repository names no folder, so its pointer gives no keys of another project, and no line shows. The root then comes from the folder that the command gets, else from the current folder. If that folder lies in the main checkout, this checkout is the root. If it lies in a linked worktree, the root is the one of the soldier that calls, or of the superior that the call names, when it belongs to this repository, and else that worktree itself. A captain, or an aide of a captain, with no main checkout in reach is refused with 1. The error names two next steps: give the main checkout, or set `core.worktree` of the repository to it. A soldier keeps the root that it opened with, so a later command for this soldier needs no other folder. The homes and the names of the soldiers follow the root too. The path of a project, in `config.toml` or a rule file, stands for the repository with all of its worktrees. It starts with `/`, `~/`, or `*`, and each `*` in it stands for any text, a `/` included. Such a path is compared with the root of the project. A path with no `*` that equals the root names the project exactly, and one of a worktree or of a folder inside the project matches nothing. Of two such paths in `config.toml` that match, one that names the project exactly wins, else the longer one. The length counts the characters of the full path, with `~` replaced by the home folder, and each `*` counts as one. Of two with the same length, the first one in the order of their bytes as written wins. Only the section of the winning path counts for the project. A key that this section lacks takes its value from outside the sections of the projects, else the default, and never from the section of another path. The documentation of the configuration says this in one sentence, with an example: for the project `shop`, a key that the section `~/Projects/shop` lacks never comes from the section `*`. Each other path in `config.toml` starts with `/` or `~/`. A path with another start is a mistake. The keys that a project can hold are `agent`, `ranks`, and `run.watch`. `agents-army config options` prints every key of the program, and the contract of each domain states its keys. `agents-army config get` takes no key that starts with `projects.`: it ends with 2, also when a file holds a mistake, and names `agents-army config list --project`. The section of a project is a level and no key: `agents-army config get agents.default --project <folder>` gives the value that counts there, and `--all-levels` shows that the project sets it.

## Machine output

### `agents-army config list` and `agents-army config get`

- Stream: stdout
- Format: one line for each key, with a tab between the level, the origin, and `key=value`. The value has its TOML form. `<TAB>` stands for the tab in the example
- Rule: `config:list-shows-the-values-in-use`

```text
project<TAB>/home/me/.config/agents-army/config.toml:8<TAB>agents.default="codex"
user<TAB>/home/me/.config/agents-army/config.toml:3<TAB>run.jobs=6
default<TAB>-<TAB>ranks.worker.quiet=true
```

| Level     | Set by                                      | Origin                |
| --------- | ------------------------------------------- | --------------------- |
| `project` | the section of the project in `config.toml` | the file and the line |
| `user`    | the general part of `config.toml`           | the file and the line |
| `default` | the program                                 | `-`                   |

The order is the one of `config options`. With `--all-levels`, the value in use comes first. A key with no value and no default prints `<unset>`, and a hidden value prints `<set>`. Where a terminal profile with no answer stopped the search for the default of `places.terminal`, by the contract of `SPEC-places.md`, the key has no default. One warning on stderr then names the profile and the 10 seconds, also with `--json`, and the command ends with 0. An option of another command is in no context, so it does not show. An unknown key is a wrong use. The value of `ranks.<rank>.agent` is the one that a soldier of that rank gets in the context, by `agents:agents-mix-in-one-chain`. Where another key gives the value, such as the `agent` of the project or `agents.default`, the line shows the level and the place of that key. With `--all-levels`, each place that gives a value has its own line, in the order of that rule.

With `--json`, the object holds `schema_version`, `context` with the field `project`, which is the root of the project or null, and `settings`, a list with these fields:

| Field    | Type            | Always present | Meaning                                                         |
| -------- | --------------- | -------------- | --------------------------------------------------------------- |
| `key`    | string          | yes            | the full key                                                    |
| `value`  | any             | yes            | the value, or null for a hidden one and for one that is not set |
| `secret` | boolean         | yes            | whether the value is hidden                                     |
| `level`  | string          | yes            | the level                                                       |
| `origin` | string or null  | yes            | the file, or null for a default                                 |
| `line`   | integer or null | yes            | the line in the file                                            |

### `agents-army config options`

- Stream: stdout
- Format: one line for each key, with a tab between the key, the type, the accepted values, the default, and the meaning. An empty field is `-`
- Rule: `config:options-show-what-exists`

With `--json`, the object holds `schema_version` and `options`, a list with these fields:

| Field         | Type           | Always present | Meaning                                                                                                                     |
| ------------- | -------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `key`         | string         | yes            | the full key, with a word such as `<rank>` for a part that varies                                                           |
| `type`        | string         | yes            | the type                                                                                                                    |
| `accepted`    | string or null | yes            | the accepted values, in the text of the line form, or null                                                                  |
| `default`     | any            | yes            | the default value. Where it is no fixed value, the text of the line form, such as `agents.default`. Without a default, null |
| `description` | string         | yes            | the meaning                                                                                                                 |
| `secret`      | boolean        | yes            | whether the key takes a secret. It is `false` for each key, by `config:secret-is-no-value`                                  |

### `agents-army doctor config`

- Stream: stdout
- Format: the context, the lines of `config list`, and each problem with its next step
- Rule: `config:mistake-is-found-before-the-start`

With `--json`, the object is the one of `config list` with one more field, `problems`, a list with the fields `origin`, `line`, `message`, `next`, and `stops`. The field `stops` is `everything`, or the path of the file whose users the mistake stops, in the form of `origin`. For an entry with no profile, it is the full path where that file belongs, which ends with `agents/robin.toml` for a profile `robin`. For a key that names an agent outside `agents.list`, or a missing terminal profile or desktop profile, it is that key. While a mistake stops every soldier and script, the output without `--json` holds the line `Nothing new uses these values until the mistake is gone.`
