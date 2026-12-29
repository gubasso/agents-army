# Agents interface contract

The public interface of `SPEC-agents.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                              | Flag or argument | Value                                     | Default | Rule                                        |
| ------------------------------------ | ---------------- | ----------------------------------------- | ------- | ------------------------------------------- |
| `agents-army agent list`             | `--json`         | none                                      | off     | `agents:profile-adds-an-agent`              |
| `agents-army agent settings <agent>` | none             | none                                      | none    | `agents:settings-are-only-printed`          |
| `agents-army agent test <agent>`     | none             | none                                      | none    | `agents:agent-is-tested`                    |
| `agents-army event <kind>`           | none             | the event as the agent gives it, on stdin | none    | `agents:event-counts-for-its-own-session`   |
| `agents-army whoami`                 | `--rules`        | none                                      | off     | `agents:session-gets-the-rules-of-its-rank` |
| `agents-army doctor agents`          | `--json`         | none                                      | off     | `agents:gap-is-stated`                      |

## File formats

### An agent profile, `agents/<agent>.toml` in the configuration folder

- Encoding and syntax: UTF-8 TOML
- Rule: `agents:profile-adds-an-agent`

```toml
start = ["--name={name}", "--rules={rules}", "--", "{message}"]
resume = ["--resume={conversation}", "--rules={rules}"]
process = ["robin"]
quiet = ["--no-notifications"]
cannot = ["input_line"]

[message]
way = "command"
args = ["queue", "{conversation}", "{message}"]

[conversation]
files = "~/.robin/sessions/{conversation}.jsonl"
context_tokens = ["usage.input_tokens", "usage.cached_tokens"]
author = "role"
user = ["human"]
agent = ["robin"]
text = "content"

[events]
turn_ended = "on_stop"
needs_user = "on_permission"
tool = "on_tool"

[tools]
edit = ["write_file", "edit_file"]
menu = ["ask_user"]
path = "input.path"
deny = '{ "allow": false, "reason": "{reason}" }'

[fields]
conversation = "session_id"
tool = "tool_name"
wait = "reason"

[waits]
permission = ["tool_approval"]
menu = ["choice"]

[status]
args = ["list", "--json"]
list = "sessions"
conversation = "id"
state = "state"
waiting = ["asks"]
idle = ["ready"]
live = { alive = "yes" }

[settings]
file = "~/.robin/hooks.json"
text = '''
{
  "on_stop": "agents-army event turn_ended",
  "on_permission": "agents-army event needs_user",
  "on_tool": "agents-army event tool"
}
'''
```

| Field                                     | Required                                                | Meaning                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------- | ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start`                                   | yes                                                     | the arguments that start a session                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `resume`                                  | no                                                      | the arguments that continue a conversation. Without it, no earlier conversation goes on. A refresh still works, because it starts a new conversation, and all other work goes on in a new session                                                                                                                                                                                                                                                                           |
| `quiet`                                   | no                                                      | the arguments that turn its notifications off                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `version.lowest`                          | no                                                      | the lowest version that works. It holds at least one number, and each other text is a mistake of the profile. An older agent still opens, and `agents-army doctor agents` shows it                                                                                                                                                                                                                                                                                          |
| `version.args`                            | with `version.lowest`                                   | the arguments that print the version and start no session of the agent. The version is the first number with a dot in the output, or the first number where none has a dot. A pre-release counts as older than its release, as in semantic versions, so 1.2.3-rc1 is older than 1.2.3. Each other word after the numbers does not count. The program runs it with no terminal on stdin                                                                                      |
| `message.way`                             | yes                                                     | `event`, `command`, or `terminal`: how a message arrives. `terminal` types a message only with `input_line`, the event `needs_user`, and the actions `screen` and `type` of the terminal profile                                                                                                                                                                                                                                                                            |
| `message.args`                            | with the way `command`, or with `when_idle = "command"` | the arguments that give the message to the agent                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `message.answers`                         | with the way `event`. Allowed with each other way       | for each event whose answer can carry a text, the answer that adds this text to the context of the agent. `{message}` stands for the text                                                                                                                                                                                                                                                                                                                                   |
| `message.when_idle`                       | no                                                      | `command`, `terminal`, or `wait`: how a message arrives with the way `event` while no turn runs. `terminal` has the conditions of the way `terminal`. With `wait`, the text of `settings` starts `agents-army message wait` in the background at `started` and at `turn_ended`, and the agent wakes up when this command ends                                                                                                                                               |
| `message.longest`                         | no                                                      | the number of characters that the agent takes whole from one answer. Each text in an answer of an event uses it: the messages of the way `event`, the reminder, and the story after a compaction. A text that a plugin gives does not use it. Without it, the program knows no limit                                                                                                                                                                                        |
| `message.own_words`                       | no                                                      | `plugin` or `command`: how a text of the user reaches the agent as the own words of the user. With `plugin`, a plugin of the agent runs `agents-army message wait --json`. It stands in the text of `settings`, or in the folder `{plugin}`. With `command`, the agent takes each text of `message.args` as words of the user, so only the first line names another author. Without the field, each text has its first line, and `agents-army doctor agents` states the gap |
| `conversation.files`                      | no                                                      | the files of a conversation, with one JSON object in each line. A path can hold `*`, which stands for any text inside one folder or file name. If several files match, the newest one counts                                                                                                                                                                                                                                                                                |
| `conversation.context_tokens`             | no. It needs `conversation.files`                       | the field with the size of the context, or a list of fields whose values add up. The last object that holds one of them counts                                                                                                                                                                                                                                                                                                                                              |
| `conversation.author`                     | no. It needs `conversation.files`                       | the field that tells who wrote an entry. Without it, the first turn of `agents:missing-events-are-found` is over when an entry follows the first message and the file did not change for a time that the program sets. A long tool can leave the file unchanged in the middle of a turn, so the item then says only that no event arrived yet, and it goes when one arrives                                                                                                 |
| `conversation.time`                       | no. It needs `conversation.author`                      | the field with the time of an entry. Without it, the texts of the user stand in their order with no time                                                                                                                                                                                                                                                                                                                                                                    |
| `conversation.user`, `conversation.agent` | with `conversation.author`                              | the values of that field for the user, and for the agent                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `conversation.text`                       | with `conversation.author`                              | the field with the text of an entry: a string, or a list of objects whose field `text` holds a part. An entry with no text does not count                                                                                                                                                                                                                                                                                                                                   |
| `conversation.skip`                       | no. It needs `conversation.files`                       | a list of fields. An entry where one of them is true does not count, such as a summary that the agent wrote as the user                                                                                                                                                                                                                                                                                                                                                     |
| `input_line`                              | no                                                      | a regular expression with one group, for one line of the screen of the agent. The group is the text that the user did not send, and an empty group means none. The last line that matches counts. If no line matches, the text is unknown. Then the program types nothing, and asks the user before a close, by `closing:unsent-text-stops-a-close`                                                                                                                         |
| `events`                                  | no                                                      | the name that the agent gives to each event of the program                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `settings`                                | no                                                      | the text that the agent needs, and its file                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `tools.edit`                              | no                                                      | the names of the tools that edit a file. It needs the event `tool`                                                                                                                                                                                                                                                                                                                                                                                                          |
| `tools.path`                              | with `tools.edit`                                       | the field of the event `tool` that holds the path of the file, or a list of fields. The first one that the event holds counts                                                                                                                                                                                                                                                                                                                                               |
| `tools.menu`                              | no                                                      | the names of the tools that open a menu for the user. It needs the event `tool`. A tool of this list that the program does not deny is a wait of the kind `menu`. If `needs_user` follows for the same wait, a match in `waits` gives the kind, and without a match it stays `menu`                                                                                                                                                                                         |
| `tools.deny`                              | with `tools.edit` or `tools.menu`                       | the text that denies a tool. `{reason}` stands for the reason                                                                                                                                                                                                                                                                                                                                                                                                               |
| `fields.conversation`                     | no                                                      | the field of an event that holds the id of the conversation. When an event of the running process gives another id than before, such as after the user cleared the conversation, the new one takes the place of the old one everywhere: in a resume, a restart, and `conversation.files`, with the size of the context and the copy for a refresh                                                                                                                           |
| `fields.tool`                             | with `tools.edit` or `tools.menu`                       | the field of the event `tool` that holds the name of the tool                                                                                                                                                                                                                                                                                                                                                                                                               |
| `fields.wait`                             | no                                                      | the field of the event `needs_user` that tells the kind of wait                                                                                                                                                                                                                                                                                                                                                                                                             |
| `waits`                                   | with `fields.wait`                                      | for each of `permission`, `dialog`, and `menu`, the values of this field that mean it. A kind can be left out. Without a match, or without `fields.wait`, the kind is `unknown`, except for a menu that `tools.menu` found                                                                                                                                                                                                                                                  |
| `status.args`                             | no                                                      | the arguments that print the state of the running sessions of the agent as JSON, and start no session. The program runs them only in the cases of `agents:stuck-session-is-noticed`, with no terminal on stdin. Without it, an item stays until the next event, and `agents-army doctor agents` states the gap                                                                                                                                                              |
| `status.list`                             | no. It needs `status.args`                              | the field that holds the list of the sessions. Without it, the whole output is the list                                                                                                                                                                                                                                                                                                                                                                                     |
| `status.conversation`                     | with `status.args`                                      | the field of an entry with the id of its conversation                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `status.state`                            | with `status.args`                                      | the field of an entry with its state                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `status.waiting`                          | with `status.args`                                      | the values of that field that mean that the agent waits for the user. Each other text means that it does not wait. An error, no answer within 5 seconds, no entry for the conversation, and an entry with no such text are no clear answer. A state from the first 5 seconds of a wait or of a turn does not count, because the agent can report it late. In `agents-army agent test`, the ability `status` fails when the trial session gets no clear answer               |
| `status.idle`                             | no. It needs `status.args`                              | the values of that field that mean that no turn runs. Without it, only an event ends a turn                                                                                                                                                                                                                                                                                                                                                                                 |
| `status.live`                             | no. It needs `status.args`                              | a field of an entry and the value that it has while the process of the entry runs: a text, a number, true, or false. The field must hold the same value of the same type, so `true` is not the text `"true"`. Each other entry does not count. Where several entries that count have the id, the agent no longer waits only when none of them waits, and it is idle only when all of them are                                                                               |
| `process`                                 | yes                                                     | the names or the paths of the program of a running agent. A tool around the agent never stands here                                                                                                                                                                                                                                                                                                                                                                         |
| `skills`                                  | no                                                      | the folder where the agent looks for skills. Without it, `agents-army skill land` refuses and names `agents-army skill show`                                                                                                                                                                                                                                                                                                                                                |
| `cannot`                                  | no                                                      | the abilities that the agent does not have                                                                                                                                                                                                                                                                                                                                                                                                                                  |

`start`, `resume`, `version.args`, `status.args`, and `message.args` hold only arguments. The program puts the command of the entry in front of them, so each of the five runs inside the tool that this command starts.

The words in braces are `{name}`, `{rules}`, `{message}`, `{conversation}`, `{dir}`, `{plugin}`, and `{reason}`. Each one stands for its value inside one argument, and `{rules}` for the whole text of the rules, not for a file. `{plugin}` is the folder of the plugin that the program ships for this profile. It stands in the state of the program, and the program writes it before a start when it differs. A profile for which the program ships no plugin cannot hold this word. In `message.answers` and `tools.deny`, the program puts the value in as the content of a JSON string, escaped as JSON requires.

The arguments of `quiet` and of `ranks.<rank>.args` stand where none of them can take the message as its value. An option with several values takes each next argument until one starts with `-`. So these arguments stand directly in front of an argument that starts with `-`. A separate argument with `-` can also be the value of the option before it, so the program uses only an argument that is an option for certain. In `start`, that is the first of these places that exists:

1. directly in front of an argument that holds `{message}` and starts with `-`
2. directly in front of a `--` that stands directly before `{message}`
3. directly in front of the last argument of the form `--option=value` before `{message}`, and after each earlier `--`, because the arguments in front of a `--` belong to the tool around the agent

Arguments with no `{message}` get them at the end. If `start` has none of these places, an option could take the message, and the session would start without its order. So a profile with `quiet` is not valid then, the error says to put `--` in front of `{message}`, and an opening with `ranks.<rank>.args` ends with 78 and names the key and the agent.

An agent with the way `event` has a table such as this one:

```toml
[message]
way = "event"
when_idle = "terminal"

[message.answers]
prompt = '{ "context": "{message}" }'
turn_ended = '{ "continue": true, "context": "{message}" }'
```

With the way `event`, the answers carry each text that the program gives to a session, such as a message, the notice of `refresh:size-gives-one-notice`, or the request of the user for a refresh. With each way, they carry the reminder of `questions:reminder-is-short` and the story of `refresh:compaction-gives-the-story-back`. Without an answer for these two, `agents-army pending` and `agents-army whoami` give the same text. Several texts at one event are one text, in the order of sending. It holds whole texts up to `message.longest` characters together. The rest waits for the next event. A single text that is longer arrives as its start, and its first line says how much is missing and names the command that prints the rest, such as `agents-army message show <id>`. Without `message.longest`, each waiting text arrives whole. An event `prompt` during a turn starts no turn, and one that a text of the program caused is no input of the user. With the value `wait`, a session with no running `agents-army message wait` gets its message at the next event. With no `message.when_idle`, a message to an idle session waits for its next event, and `agents-army doctor agents` states this gap and each missing event.

| Event        | The agent reports that                               |
| ------------ | ---------------------------------------------------- |
| `started`    | a conversation started or goes on                    |
| `prompt`     | a turn starts                                        |
| `tool`       | it wants to use a tool. The answer can deny it       |
| `needs_user` | it waits at a permission prompt, a dialog, or a menu |
| `turn_ended` | the turn ended                                       |
| `ended`      | the conversation or the program ended                |
| `compacted`  | it shortened its context                             |

The shipped profiles of Claude Code and claude-session use `plugin` with the folder `{plugin}`, in an argument of `start` and `resume`. When Claude Code drops a text, such as after an interrupt, the shipped plugin keeps it and gives it again after the next input of the user. These facts hold for Claude Code 2.1.358:

- `claude agents --json` prints a list with one entry for each running session, with the id in `sessionId` and the state in `status`: `busy`, `waiting`, or `idle`. The state is `waiting` at a permission prompt, a question, and a dialog. So `status.args` is `agents` and `--json`, `status.waiting` holds `waiting`, and `status.idle` holds `idle`.
- A plugin gives a text as the own words of the user, or under its own name.
- A text of the user during a turn enters it at the next step, with a line that says that the user sent it.
- A text of a hook has a label that says that it is no input and no approval of the user.
- Of a text of a hook above 10,000 characters, the agent sees only the first 2,000 and the path of a file with the rest.
- `message.longest` of the two profiles is 9,000, with a margin below that limit.
- The shipped settings give the hook that starts `agents-army message wait` the `timeout` 2,147,483, which is about 24 days and 20 hours. Claude Code shortens a larger value to this time and tells the user nothing. With no value, the time is 600 seconds. Claude Code refuses 0, a negative number, and a text.
- After 9 short turns in a row that a hook started, no hook starts another one until the next input of the user. No text is lost.

A process of the user counts as an agent that the program did not start when no session started it, and when one name in `process` is the last part of the program that its command line names, which is the first entry of that line. A session started it when the agent of a session is one of its parents. When that parent ended, the process counts as an agent that the program did not start. The program opens no environment for this. For an interpreter, the last part of the path of its script counts too. A name in `process` with a `/` is a path instead, and it matches when it fits the whole path of the program or the script. It can start with `~/` and hold `*`, which stands for any text inside one folder or file name. If two processes match, one inside the other, the outer one counts. If several profiles match the same process, only those whose `conversation.files` finds the conversation of that session count. If none finds it, all of them count. If more than one counts, the agent is `unknown`, and the program chooses none. The session is still in the list and still counts as an agent. At its events, the program then prints nothing, and each text for it waits. The sender learns that, with the names of the profiles and one `agents-army adopt` line with `--agent` for each entry whose profile counts. Where no entry has such a profile, the output names `agents.list` in place of the lines, by `sessions:unknown-session-is-offered-first`. The sender sees the text as not delivered in `agents-army message list`. The text makes no item in the dashboard, because it does not wait for the user, and `agents-army doctor agents` names the gap. This ends when the conversation or an adoption leaves one profile. Each profile counts here, also one with no entry, so the program knows an agent that the user started with no entry. An agent that the service saw stays a known agent until its process ends, also when its profile goes or cannot be read. An adoption follows `sessions:adoption-keeps-the-conversation`.

An ability is a field of the profile or an event. `cannot` takes the same names.

### The profiles of claude-session and codex-session

Each of these two programs starts another agent: claude-session starts Claude Code, and codex-session starts Codex. Its profile holds what the profile of that agent holds, with the differences below. This contract holds every fact of claude-session that the product needs, and every fact of codex-session that the product needs.

| Subject              | `claude-session`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | `codex-session`                                                                                                                                                                                                                          |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The first argument   | `--`. Each later argument reaches Claude Code unchanged                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `--`. Each later argument reaches Codex unchanged                                                                                                                                                                                        |
| A resume             | the first argument, then the resume of Claude Code with the same id. It finds only a conversation of the account that it uses, which is the last used one when nothing selects another                                                                                                                                                                                                                                                                                                                                                                            | the first argument, then `resume`, then the id of Codex, with no option before the id. It finds the account of the conversation itself                                                                                                   |
| The running process  | it becomes the process of Claude Code, and starts the file behind the link `claude`. So `process` holds `claude`, `claude.exe` for an install with npm, and `~/.local/share/claude/versions/*` for the installer of Claude Code                                                                                                                                                                                                                                                                                                                                   | it stays, and Codex runs as its child, so `process` holds `codex-session`, `codex`, and, for an install with npm, `codex.js`                                                                                                             |
| `settings.file`      | `~/.config/claude-session/settings/agents-army.json`, in the format of the settings file of Claude Code. It counts when the list `layers` of the used profile, `~/.config/claude-session/profiles/<profile>.yaml`, holds `agents-army`                                                                                                                                                                                                                                                                                                                            | `~/.config/codex-session/configs/agents-army.toml`, in the format of the `config.toml` of Codex. It counts when the list `config-layers` of the used recipe, `~/.config/codex-session/config-recipes/<recipe>.yaml`, holds `agents-army` |
| `status`             | `status.args` is `session`, `list`, and `--json`, with no `--` in front. The list is in `sessions`, with the id in `session_id` and the state of Claude Code in `claude_status`. `status.live` is `verdict` with the value `live`, because an ended process can leave an entry with the same id. An output of claude-session showed these fields, with the states `busy` and `idle`. Nobody saw the state of a session at a prompt yet, so this profile ships only after `agents-army agent test` passed for `status` with a trial session that waits at a prompt | none, because Codex has no such command. `agents-army doctor agents` states the gap                                                                                                                                                      |
| `conversation.files` | `~/.local/state/claude-session/accounts/*/config/projects/*/{conversation}.jsonl`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `~/.local/state/codex-session/accounts/*/groups/*/sessions/*/*/*/rollout-*-{conversation}.jsonl`                                                                                                                                         |

The arguments of `ranks.<rank>.args` reach Claude Code or Codex, not the program that starts it. For an option of claude-session itself, such as `--profile <name>`, the user adds an entry whose command holds it, such as `["claude-session", "--profile", "work"]`, with the profile `claude-session`, and names its id in `ranks.<rank>.agent`. The same holds for an option of codex-session. The list `layers` or `config-layers` of the profile or recipe that the option selects holds `agents-army` too.

The `version.args` of each of the two is `version`, which prints the version of claude-session or codex-session first and starts no session. `version.lowest` is 0.2.12 for claude-session and 0.2.0 for codex-session. With a terminal on its stdin and no login, a session of codex-session asks for a login. No argument of the profile of claude-session is `--settings`, because that argument replaces the settings of the user. Codex runs a hook only after the user trusts it, and it asks once for each new or changed hook. codex-session keeps this trust for each later start, in every account. No shipped profile holds an argument that skips this question.

At each start, codex-session removes each folder of `groups` with no activity for 30 days that no session uses, with its conversations. The key `retention_days` in the table `[session]` of its user file, `$XDG_CONFIG_HOME/codex-session/config.toml`, sets another number of days, from 1. A wrong value ends the start with 78 and removes nothing. These facts hold from codex-session 0.3.0. A resume of such a conversation then ends with 75. Each command of Codex that names a conversation, such as `resume` or `queue`, runs in the account of that conversation, so `message.args` of codex-session is the one of Codex behind the first argument. In the first second of a conversation, such a command can end with 75. The program then tries it once more after one second.

Inside its own session, each of the two programs refuses to start, because `CLAUDE_SESSION_REENTRY` or `CODEX_SESSION_REENTRY` is 1 there. So the program runs each command of a profile without these two variables.

## Configuration keys

| Key                  | Type            | Default                                          | Allowed values                      | Rule                                      |
| -------------------- | --------------- | ------------------------------------------------ | ----------------------------------- | ----------------------------------------- |
| `agents.list`        | list of tables  | one entry, `claude`                              | the entries below                   | `agents:command-comes-only-from-the-list` |
| `agents.default`     | string          | the first entry of `agents.list`                 | the id of an entry                  | `agents:agents-mix-in-one-chain`          |
| `ranks.<rank>.agent` | string          | `agents.default`                                 | the id of an entry                  | `agents:agents-mix-in-one-chain`          |
| `ranks.<rank>.args`  | list of strings | empty                                            | arguments of the agent of that rank | `agents:agents-mix-in-one-chain`          |
| `ranks.<rank>.quiet` | boolean         | `true` for `captain`, `lieutenant`, and `worker` | `true`, `false`                     | `agents:agents-stay-quiet`                |

A section `projects."<path>"` can hold `agent`, and the same keys of `ranks` for that project.

```toml
[agents]
default = "claude-session"

[[agents.list]]
id = "claude-session"
command = ["claude-session"]

[[agents.list]]
id = "codex-safe"
command = ["cage", "--write={socket_dir}", "--write={scratch}", "--write={dir}", "codex"]
profile = "codex"
```

| Field of an entry | Required | Meaning                                                                                                                                                                                |
| ----------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`              | yes      | the name of the agent in each key, option, task, and output. Two entries with one id are a mistake. It has the form of a slug                                                          |
| `command`         | yes      | the program that starts the agent, and the words before the arguments of the profile. The first word is a name, or a path that starts with `/` or `~/`, and it holds no word in braces |
| `profile`         | no       | the name of an agent profile. Without it, the profile with the name of the id. An entry with no such profile is a mistake                                                              |

A command can hold `{dir}`, `{socket_dir}`, `{scratch}`, and `{program}`: the folder of the session, the folder of its socket, its scratch folder, and the path of `agents-army`. For a `version.args` or a `status.args` outside a session, `{dir}`, `{socket_dir}`, and `{scratch}` stand for one new empty folder, and the program runs it there. For an agent that the user started by hand, the program starts no command that holds one of these three. A message for that agent waits for its next event. A tool can also read the variables of `SPEC-sandbox.md`, which name the same folders. A list of the user replaces the default one, and `config list` and `config get` show it as one value, with the line of its first `[[agents.list]]`. Where a command takes an `<agent>` or `--agent`, it means an id. `agents-army agent settings` also takes the name of a profile with no entry.

## Machine output

### `agents-army agent test`

- Stream: stdout
- Format: one line for each ability, with `ok`, `failed`, or `cannot`, the ability, and the error of the agent
- Rule: `agents:agent-is-tested`

It ends with the exit code 1 when an ability has the result `failed`.

### `agents-army whoami --rules`

- Stream: stdout
- Format: the text of the rules that the session got
- Rule: `agents:session-gets-the-rules-of-its-rank`

For an agent with no rank, it ends with 1 and says that the program knows no rules that this agent got.

### `agents-army event`

- Stream: stdout
- Format: nothing, the text of `tools.deny` when the program denies a tool, or the text of `message.answers` for this event when a text waits for the session. The exit code is 0 in each case
- Rule: `chain:coordinators-delegate`, `questions:menus-only-where-the-user-works`, `messages:message-arrives-once`, `questions:reminder-is-short`, `refresh:compaction-gives-the-story-back`

When both apply, the program prints `tools.deny`, and the text waits for the next event.

At `turn_ended`, it prints nothing while an accepted refresh, a restart, an adoption, a promotion, or a retirement with its report waits for the end of the turn. A waiting text then goes to the new process. After a retirement, its sender learns that the session ended.
