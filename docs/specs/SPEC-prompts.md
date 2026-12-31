# Prompts Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`prompts:secret-stays-hidden` — A secret stays hidden](#promptssecret-stays-hidden--a-secret-stays-hidden)
  - [`prompts:secret-goes-to-one-command` — A secret goes to the input of one command](#promptssecret-goes-to-one-command--a-secret-goes-to-the-input-of-one-command)
  - [`prompts:enter-is-the-safe-answer` — Enter gives the safe answer](#promptsenter-is-the-safe-answer--enter-gives-the-safe-answer)
  - [`prompts:only-yes-confirms` — Only y and yes confirm](#promptsonly-yes-confirms--only-y-and-yes-confirm)
  - [`prompts:three-wrong-answers-end-a-prompt` — Three wrong answers end a prompt safely](#promptsthree-wrong-answers-end-a-prompt--three-wrong-answers-end-a-prompt-safely)
  - [`prompts:choice-shows-every-option` — A choice shows every option](#promptschoice-shows-every-option--a-choice-shows-every-option)
  - [`prompts:each-kind-is-clear` — Each kind of prompt says what to do](#promptseach-kind-is-clear--each-kind-of-prompt-says-what-to-do)
  - [`prompts:script-that-waits-is-marked` — A script that waits is marked](#promptsscript-that-waits-is-marked--a-script-that-waits-is-marked)
  - [`prompts:foreign-prompt-works` — A prompt of another program works](#promptsforeign-prompt-works--a-prompt-of-another-program-works)
  - [`prompts:stop-restores-the-terminal` — A stop at a prompt restores the terminal](#promptsstop-restores-the-terminal--a-stop-at-a-prompt-restores-the-terminal)
  - [`prompts:prompt-waits-for-the-dashboard` — A prompt waits for the user](#promptsprompt-waits-for-the-dashboard--a-prompt-waits-for-the-user)
  - [`prompts:answers-are-recorded` — Each answer is recorded](#promptsanswers-are-recorded--each-answer-is-recorded)

<!--TOC-->

## Purpose

How a script asks the user: a pause, a value, a secret, a yes or no, and a choice. The rules hold for a step in YAML and for a Python script. The run belongs to `SPEC-queue.md`, and the screen around the prompt belongs to `SPEC-board.md`. The fields and the functions are in [the interface contract](./SPEC-prompts/interface-contract.md).

## Requirements

### `prompts:secret-stays-hidden` — A secret stays hidden

When a script takes a secret, the program MUST keep it out of the screen, the record, each error, each log, each argument, and each environment variable.

The record says `received, hidden`. A command that prints the secret itself still shows it. No core dump of the program or of a script in Python holds the secret either.

#### Scenario: A trace of the whole script

- GIVEN a script that takes a token and gives it to `gh auth login --with-token`
- WHEN the script ends and the user searches the record, the output, and the list of processes
- THEN no place holds the token

#### Scenario: A crash after a secret prompt

- GIVEN a host that keeps a core dump of each crash, and a script in Python that took a token
- WHEN the script, `agents-army run`, or the service crashes
- THEN no core dump holds the token

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::secret_stays_hidden)'`

### `prompts:secret-goes-to-one-command` — A secret goes to the input of one command

When a script hands a secret on, the program MUST write its exact bytes to the standard input of that command, with a line end only when the script asks for one.

#### Scenario: A tool that keeps each byte

- GIVEN a tool that stores its whole input
- WHEN a script hands it the secret `abc`
- THEN the tool stores three bytes

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::secret_goes_to_one_command)'`

### `prompts:enter-is-the-safe-answer` — Enter gives the safe answer

When the user presses Enter with no other input, the program MUST take the default that the prompt shows, and take No for a yes or no question.

| Kind      | Enter with no input                               |
| --------- | ------------------------------------------------- |
| pause     | goes on                                           |
| value     | takes the default, or asks again when it has none |
| secret    | asks again                                        |
| yes or no | No                                                |
| choice    | takes the default                                 |

#### Scenario: A tired user at a delete question

- GIVEN the question `Delete 12 branches?`
- WHEN the user presses Enter
- THEN the answer is No, and no branch is deleted

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::enter_is_the_safe_answer)'`

### `prompts:only-yes-confirms` — Only y and yes confirm

When a script asks a yes or no question, the program MUST take only `y` and `yes`, in any case, as a yes.

`n` and `no`, in any case, are a no. Spaces around the answer do not count. A no stops the script, unless a step states `else: skip` or a script in Python asks for the answer as a value.

#### Scenario: Another word

- GIVEN a yes or no question
- WHEN the user types `sure`
- THEN the prompt asks again and names `y` and `n`

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::only_yes_confirms)'`

### `prompts:three-wrong-answers-end-a-prompt` — Three wrong answers end a prompt safely

If the user gives three answers that a prompt does not accept, then the program MUST take the safe end: No for a yes or no question, the default for a choice, and a stop of the script for a value or a secret.

The end of the input counts as a wrong answer, and ends the prompt at once. At a pause, it stops the script too, and the record says that the input ended.

#### Scenario: An empty value three times

- GIVEN a prompt for a value with no default
- WHEN the user presses Enter three times
- THEN the script stops, and its record says that no value came

#### Scenario: The input ends at a pause

- GIVEN a script that waits at a pause and then deploys
- WHEN the input of its terminal ends with no Enter
- THEN the script stops, and the deploy never starts

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::three_wrong_answers_end_a_prompt)'`

### `prompts:choice-shows-every-option` — A choice shows every option

When a script offers a choice, the program MUST show each option with its number, mark the default, and keep an option that is not possible in the list with its reason.

#### Scenario: Production is not possible now

- GIVEN the options `staging` and `production`, where `production` is not possible because the tests failed
- WHEN the prompt shows
- THEN both options show, `production` has its reason, and the program does not accept it

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::choice_shows_every_option)'`

### `prompts:each-kind-is-clear` — Each kind of prompt says what to do

When a prompt shows, the program MUST show the kind of input, the text of the script, the field or the options, the default, and the keys that work now.

In the dashboard, a prompt is a form over the output. In a plain terminal, the same content is text, where only a value ends with a colon and a question ends with `[y/N]`.

#### Scenario: A hidden field

- GIVEN a script that asks for a token
- WHEN the prompt shows
- THEN it says that nothing shows during the typing, and which command gets the token

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::each_kind_is_clear)'`

### `prompts:script-that-waits-is-marked` — A script that waits is marked

While a script waits at a prompt, the program MUST show it as `needs input` in every list of scripts and of waiting items.

#### Scenario: Two scripts run

- GIVEN two running scripts, one of which waits for a value
- WHEN the user looks at the list
- THEN only that one shows `needs input`

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::script_that_waits_is_marked)'`

### `prompts:foreign-prompt-works` — A prompt of another program works

While a command of a script asks the user itself, the program MUST give it a real terminal with the keys of the user, and show the script as `needs input?`.

The question mark says that this is a guess: the command hides its input, it is `sudo`, or it waits to read for more than one second. A guess never replaces the certain mark.

#### Scenario: A password for sudo

- GIVEN a script that runs `sudo systemctl restart shop`
- WHEN `sudo` asks for the password
- THEN the script shows `needs input?`, and the user types the password into the terminal of the script

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::foreign_prompt_works)'`

### `prompts:stop-restores-the-terminal` — A stop at a prompt restores the terminal

When the user presses Ctrl-C at a prompt, the program MUST stop the script, record `interrupted`, and show typed text again in that terminal.

#### Scenario: A stop at a hidden field

- GIVEN a plain terminal and a prompt for a secret
- WHEN the user presses Ctrl-C and then types a command in the shell
- THEN the command shows as the user types it

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::stop_restores_the_terminal)'`

### `prompts:prompt-waits-for-the-dashboard` — A prompt waits for the user

While a script of the execution queue waits at a prompt and no dashboard is open, the program MUST keep it as `needs input` until the user answers it in the dashboard or in the terminal of `agents-army run`.

Each script runs in the execution queue, so no script that runs meets a prompt without a place for the answer. In a test, a prompt of the library fails at once and names its kind, unless the test replaces it.

#### Scenario: The user closed the dashboard

- GIVEN a running script, and a closed dashboard
- WHEN the script asks for a token
- THEN it waits, and the notification counts it

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::prompt_waits_for_the_dashboard)'`

### `prompts:answers-are-recorded` — Each answer is recorded

When the user answers a prompt, the program MUST add one line with the question and the answer to the record of the script.

#### Scenario: A soldier reads what the user chose

- GIVEN a script that offered `staging` and `production`
- WHEN its soldier reads the record
- THEN it finds the question and the answer `staging`

Verify: `cargo nextest run --test acceptance -E 'test(=prompts::answers_are_recorded)'`
