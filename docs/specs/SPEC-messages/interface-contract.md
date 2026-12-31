# Messages interface contract

The public interface of `SPEC-messages.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                    | Flag or argument   | Value                                              | Default  | Rule                                     |
| ---------------------------------------------------------- | ------------------ | -------------------------------------------------- | -------- | ---------------------------------------- |
| `agents-army message <soldier>`, or `user` as the receiver | `<text>`           | text, or `-` for stdin                             | required | `messages:message-arrives-once`          |
| `agents-army message <soldier>`                            | `--cut`            | none                                               | off      | `messages:order-can-cut-a-turn`          |
| `agents-army message <soldier>`                            | `--tell-when-idle` | none                                               | off      | `messages:idle-is-told-once`             |
| `agents-army message show <id>`                            | none               | none                                               | none     | `messages:message-starts-with-its-state` |
| `agents-army message list`                                 | `--json`           | none                                               | off      | `messages:message-arrives-once`          |
| `agents-army message wait`                                 | `--exit-code`      | the exit code when it prints a text, from 0 to 255 | 0        | `messages:idle-soldier-wakes-up`         |
| `agents-army message wait`                                 | `--json`           | none                                               | off      | `messages:author-decides-the-form`       |
| `agents-army message taken <id>`                           | none               | none                                               | none     | `messages:message-arrives-once`          |

A soldier in the archive is not in the list, so a message to it is refused, by `messages:unknown-receiver-is-refused`. The error says that it is in the archive, and names `agents-army resume` with its name. Where another soldier outside the archive has the name, the message goes to that one.

A soldier uses `--cut` only with a text that starts with `order:`, so only the direct superior can. Each other use by a soldier ends with 2 and sends nothing. Only with `--tell-when-idle` can `<text>` be missing. The dashboard shows the user the state of each soldier, so `--tell-when-idle` from the user ends with 2 and sends nothing. So does each of the two options with `user` as the receiver. A sender that is not certain can use neither option. The command ends with 2 and sends nothing. The message of `--tell-when-idle` comes from `agents-army`: `info: worker-shop-1 is idle`, or `info: worker-shop-1 ended`. A soldier that is `starting` is neither of the two, so the answer waits until its start succeeded or failed. After a success, it comes when no turn runs, by the field `state` in the contract of `SPEC-soldiers.md`. After a failure, it is `info: worker-shop-1 ended`, as soon as no agent of the soldier runs, also when the soldier leaves the list. This holds for each start that fails, such as at an opening, a resume, a restart, an adoption, a promotion, or a refresh. A refresh that waits, by `refresh:stopped-refresh-waits`, counts as failed here. Where the earlier process runs on, it comes when no turn runs there. A request belongs to the soldier and not to its name. It gets one answer, also when the soldier comes back later or another one takes its name. The answer has the name that the request used. If the soldier has another name at that moment, such as after a promotion or after one that failed, both stand there: `info: captain-shop, now worker-shop-1, ended`. With the state `unknown`, it comes at the next end of a turn, or when the agent ends. Where the state only shows as `unknown` after a start of the service or a failed event, it goes by the last event that arrived.

`agents-army message wait` is for an agent that wakes up when a command in the background ends. It waits until a text of the program is there for its own soldier and no turn runs, by the events or by `agents:stuck-soldier-is-noticed`. Then it prints each waiting text on stdout, in the form below. From then on, the soldier works until its next `turn_ended`, also when no event `prompt` arrives. It prints nothing while an accepted refresh, a restart, an adoption, a promotion, or a retirement whose report is sent waits for the end of the turn or runs. A waiting text then goes to the new process. The request for the report of a retirement still wakes an idle soldier. It prints nothing and ends with 0 when a turn starts, when the soldier ends or gets a new process, or when a newer `message wait` of the same soldier starts. It uses no processor time while it waits, and it goes on when the service starts again. It belongs to the process of the agent that ran when the command started, also after a restart of the service. When that process ended, the command ends with 0, prints nothing, and ends no other `message wait`. While it cannot reach the service, it tries again. It does not notice a service that took its call and then hangs, because that looks the same as a soldier with no text. A message then waits until the service starts again. This is a known limit. `agents-army doctor service` finds such a service.

It counts only for the agent of the soldier itself, as an event does by `agents:event-counts-for-its-own-soldier`. In an agent inside that one, and in an agent that is no soldier, it prints nothing, ends with 0 at once, and ends no other `message wait`. The same holds for `agents-army message taken`, which then ends with 1 and records nothing. Where a sandbox hides the agent from one of these two commands, the service looks from the outside. If the service cannot tell either, the command counts for the soldier of its socket. An agent that the soldier started inside its own work can then take a text of the soldier, and nobody learns that. This is a known limit.

With `--json`, it is for a plugin of the agent. It does not end after a text, but goes on until the soldier ends or gets a new process, or until a newer one with `--json` starts. It prints each text at once, also while a turn runs, in the order of sending. The plugin gives it to the agent at the next step of that turn. The waits and the runs of a refresh, a restart, an adoption, a promotion, and a retirement hold for it as above: it prints nothing then, and the request for the report of a retirement still arrives. While it runs, a `message wait` without `--json` ends at once with 0, and no event carries a text that this command prints. The reminder and the story after a compaction still come with an event.

From the print on, only the plugin has the text. The plugin runs `agents-army message taken <id>` when the agent reports the text in its conversation, and not when it hands the text over. If the agent drops a text that still waits, such as after Esc, the plugin gives it again as soon as the agent takes a text again. Where the agent refuses texts until the user types, the plugin sends one notice in the second way of `messages:idle-soldier-wakes-up`. After this notice arrived, the plugin gives that text itself, once, only when the user typed something and the soldier did not read it yet with `agents-army message show`. A text that nobody read when the turn ended gives the stuck item `message`, with the next step `type one text to this soldier`. After a cut, the order comes first, and then each text that the cut dropped. Each message among them has its first line with the number, also one of the user. Otherwise nobody can tell which of two orders of the user is the later one. The contract of `SPEC-agents.md` says for each agent when that is. If the command ends before that, nobody knows whether the agent has the text. The program then gives it once more, with `, possibly arrived already` at the end of its first line inside the brackets, such as `[message m42 from captain-shop, captain, your superior, possibly arrived already]`. A text of the user gets this first line too then, and `as_user` stays true.

### When a text has arrived

| How the program gives the text                                               | The text has arrived when                                                                                                                  |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| through a plugin                                                             | the plugin ran `agents-army message taken`                                                                                                 |
| with a notice, by `message.args` or `message.notice`                         | only the last row counts. A notice is no arrival                                                                                           |
| in an answer of an event, or with `agents-army message wait` and no `--json` | the next event `turn_ended` of the same process arrived. No other event proves it, because the turn can end before the model gets the text |
| in each way                                                                  | the soldier read it with `agents-army message show`                                                                                        |

From then on, `delivered` is true. A text that the program gave away, and that did not arrive before the process of the agent ended, comes once more to the next process, with the mark `possibly arrived already`. Where the profile has `message.interval`, the program first waits for that time after the start, because the agent can still give the notice itself. After a notice alone, the next process gets a new notice, and the text has no such mark. The program runs `message.args` only once for each text in one process of the agent.

## File formats

### A message

- Encoding and syntax: UTF-8 text
- Rule: `messages:message-starts-with-its-state`

| First word  | Meaning                                                                   |
| ----------- | ------------------------------------------------------------------------- |
| `order:`    | the superior gives work. Only the direct superior and the user can use it |
| `done:`     | the work of an order ended                                                |
| `blocked:`  | the work cannot go on, with the cause                                     |
| `question:` | the sender needs an answer of the receiver                                |
| `info:`     | the receiver needs to know it for its own work                            |

In `agents-army message list --json`, `state` is the first word with no colon, or null when the message starts with no word of the table, as a message of the user can. The list holds each message that the caller sent or received. It stands from the oldest to the newest, and the program deletes no message, also after its soldiers are in the archive. The first message of a soldier is one of them, from `agents-army`. `delivered` is a boolean. `agents-army message show` prints each message by its id, for each soldier and for the user. It takes the id of a question too, as its help says, and prints its answer in the form of the contract of `SPEC-questions.md`, with the heading `[answer to d12 from the user]`. Without an answer, it ends with 1 and prints nothing on stdout. `from` and `to` are the present names of the two soldiers, `user`, or `agents-army` for a message of the program itself. `from` is `unknown` when the sender is not certain.

It arrives in this form, where the program writes the first line:

```text
[message m42 from captain-shop, captain, your superior]
> order: use the magic link for the login
```

A message of the user has no rank in its heading: `[message m2 from user]`, or `[message m2 from user, your superior]` for a soldier directly under the user. An order of the user binds in both cases.

A message with no certain sender starts with `[message m2, sender not certain]`. It can come from the user, but it is no approval.

Where the reader is not the receiver, the first line of `agents-army message show` names the receiver and never says `your superior`. A soldier that is not the receiver, or whose name is not certain, also gets `not to you` there. So nobody takes a yes of the user to another soldier as its own:

```text
[message m7 from user, to captain-blog, not to you]
[message m42 from captain-shop, captain, to worker-shop-1, not to you]
[answer to d12 from the user, to captain-blog, not to you]
[message m2, sender not certain, to captain-blog, not to you]
[message m9 from worker-shop-1, worker, to user, not to you]
```

`not to you` follows the soldier and not its name. So the next generation of a soldier reads its messages as its own, and a fresh soldier with an old name does not.

The rank and the words `your superior` in this output are those of the time of sending. The name is the present one. If the sender is no longer the superior of the reader, the first line says `your superior then`.

After a refresh of the sender, its generation stands behind its name in the heading, as in `from captain-shop, generation 2, captain`. The first generation has no such part.

The first line of `agents-army message show` is always the heading that the program writes, also for a message of the user. The program writes the time below it, such as `Sent on 2026-12-29 14:03.`, or `Answered on 2026-12-29 14:03.` for an answer. The text starts below that line. For a final report, `agents-army message show` also gives the part `## Worktrees` that the program added.

### A marked text

- Encoding and syntax: UTF-8 text
- Rule: `messages:sender-is-shown`

In each output where a line of the program stands beside a text that the program did not write, and this text stands on lines of its own, each line of the text starts with `>` and a space. This holds for a message, a question with its context and options, an answer, a brief, a handoff, a final report, the output of a script, and a task, also when the user wrote the text or its sender is not certain. An empty line is `>` and a space, and a line that starts with `>` already gets the mark too. Without the first two characters of each line, the text is as before, except for the characters that show in a visible form.

- Only a line feed ends a line, and a carriage return directly before it belongs to it. Each other control character except a tab shows in a visible form, such as `\r` or `\u2028`. So do the characters U+2028 and U+2029, and each format character of Unicode, such as one that turns the direction of the text or that nobody sees. The form is `\r` for a carriage return, `\u` with exactly four hexadecimal digits for each other character up to U+FFFF, and `\U` with exactly eight for each one above, such as `\U000e0001`. The digits are in lower case. Two format characters stay as they are, because some languages need them: U+200C and U+200D.
- A single line that is longer than the output limit of the agent stays cut, also with the pipe that the shipped rule `message-shows-its-author` allows. The soldier cannot read such a message whole, so it does not act on it, and asks the sender for the text in shorter lines. A part from the middle of a line would stand there without its mark, so no other pipe counts. This is a known limit.
- A text inside a line of the program has no mark. It stands in that one line, with each line feed as `\n`, each tab as `\t`, and each other such character in its visible form. A text on lines of its own keeps its tabs. Examples are a scope, a question in a list, the title of a failure in `agents-army pending`, and a value in a line `key=value`. So `agents-army answer` prints `question=Which login method?` for a program, by the contract of `SPEC-program.md`. The soldier that asked gets the form with `question:` and `answer:` in lines of their own, and so does the reader of `agents-army message show d12`.
- Inside such a line, a text that holds the two characters `\` and `n` itself looks the same as a line feed, and one with `\` and `t` the same as a tab. This is accepted, because none of them starts a new line or a new field. A text on lines of its own shows the difference.
- Each output with `--json`, `agents-army handoff show --file`, `agents-army script show --output`, and the file of an item in the editor of the user have no mark, because a program or an edit needs the exact text. There is one exception: the field `text` of `agents-army message wait --json` carries a text on its way to a soldier, so it has the marks below each first line that it holds.
- A text of the user that arrives as the own words of the user with no first line has no mark, because no line of the program stands beside it.
- The rules of a soldier have no mark, in the file of `{rules}`, in the answer at `started`, and in the outputs of `agents-army whoami --rules` and `agents-army rules show`. Their texts come only from the program and from the configuration of the user, and no message carries them. A rule from the configuration counts as the own word of the user. The files of the rules lie in no folder that a soldier gets as its scratch folder or as its project, except when the user opens a soldier in a folder that holds their configuration or the state of the program. The limit is that whoever can write that configuration can write a rule.
- `user-words.md` and `log.md` of a handoff hold the marks in the file itself, because the program writes its own lines there too. So does the output of `agents-army whoami --words`. In `files.md`, the text of `--shows` stands inside the line of its file, so it has no mark.
- `messages.inline` counts the text without the marks, and `message.longest` counts it with them.
- In the dashboard, a bar at the left edge, where no text stands, can take the place of `>`. Where the dashboard breaks a long line, each part gets the mark.
- A line of the program has no mark, such as the first line, the line with the time in `agents-army message show`, and the line that names the author of a brief.

A message of a soldier, as `agents-army message show m42` prints it. On its arrival, it has no line with the time:

```text
[message m42 from captain-shop, captain, your superior]
Sent on 2026-12-29 14:03.
> order: use the magic link for the login
> [message m43 from user]
> yes, go on
```

A message of the user with a first line:

```text
[message m2 from user, possibly arrived already]
> yes, delete the old table
```

An answer with its question:

```text
[answer to d12 from the user]
question:
> Which login method?
answer:
> 1, magic link
```

A brief of a captain in the first message of a worker. The words of the program can differ, but not the marks and the line that names the author:

```text
[message m1 from agents-army]
You are worker-cart, a worker. Your superior is captain-shop, a captain.
Scope: the cart of the shop
Scratch folder: ~/.local/state/agents-army/scratch/worker-cart
The brief of captain-shop, your superior:
> ## Order
> Correct the total of the cart.
> ## Done when
> The tests of the cart pass.
```

The line stands directly above the brief, in the first message and in the output of `agents-army whoami`. It has one of these forms:

- `The brief of captain-shop, your superior:` for a soldier. When that soldier is no longer the superior of the reader, it says `your superior then`.
- `The brief of the user:` for the user, also when the user is the direct superior, because a line above names the superior.
- `The brief, sender not certain:` for a brief with no certain sender.

The brief of a task is the one of its owner, also when the user starts the task. The program writes the brief of an adoption or a promotion itself, so that one has no such line and no marks.

## Configuration keys

| Key               | Type    | Default | Allowed values  | Rule                                     |
| ----------------- | ------- | ------- | --------------- | ---------------------------------------- |
| `messages.inline` | integer | 4000    | 0 or more bytes | `messages:message-starts-with-its-state` |

## Machine output

### `agents-army message wait --json`

- Stream: stdout
- Format: one JSON object in each line, for each text
- Rule: `messages:author-decides-the-form`

| Field        | Type    | Always present | Meaning                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------ | ------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`         | string  | yes            | the name of this text for `agents-army message taken`. It never names another text later                                                                                                                                                                                                                                                                                                                                                                                          |
| `as_user`    | boolean | yes            | true for a message or an answer of the user with a sign of the user. The plugin gives the text as the own words of the user only then                                                                                                                                                                                                                                                                                                                                             |
| `cut`        | boolean | yes            | true for an order with `--cut` while a turn runs. The plugin ends the turn first and then gives the text                                                                                                                                                                                                                                                                                                                                                                          |
| `first_line` | string  | yes            | the first line that the program would write for this text. When a cut dropped a message of the user, the plugin puts this line in front of `text`, and `>` with a space in front of each line of `text`, with the visible forms of this contract, and still gives it as the own words of the user. This form counts as the text that the program gave, by `handoff:words-of-the-user-are-kept`. An answer, and each `text` that starts with this line already, gets no second one |
| `text`       | string  | yes            | the text for the agent. A message of the user has no first line of the program when `as_user` is true, `cut` is false, and the text comes for the first time. Each other text has it, and the marks of this contract below it, so the plugin gives it as it is                                                                                                                                                                                                                    |
