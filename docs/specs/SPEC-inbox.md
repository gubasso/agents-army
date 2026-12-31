# Inbox Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`inbox:one-place-for-everything` — Everything that waits is in one place](#inboxone-place-for-everything--everything-that-waits-is-in-one-place)
  - [`inbox:tabs-split-the-kinds` — A tab shows one kind of item](#inboxtabs-split-the-kinds--a-tab-shows-one-kind-of-item)
  - [`inbox:boxes-follow-the-state` — An item is in one of five boxes](#inboxboxes-follow-the-state--an-item-is-in-one-of-five-boxes)
  - [`inbox:item-opens-beside-the-list` — The selected item shows in full](#inboxitem-opens-beside-the-list--the-selected-item-shows-in-full)
  - [`inbox:filter-narrows-the-list` — A filter narrows the list](#inboxfilter-narrows-the-list--a-filter-narrows-the-list)
  - [`inbox:item-opens-in-the-editor` — An item opens in the editor of the user](#inboxitem-opens-in-the-editor--an-item-opens-in-the-editor-of-the-user)
  - [`inbox:edit-can-be-the-answer` — An edit of the file is an answer](#inboxedit-can-be-the-answer--an-edit-of-the-file-is-an-answer)
  - [`inbox:message-keeps-the-item-open` — A message keeps the item open](#inboxmessage-keeps-the-item-open--a-message-keeps-the-item-open)
  - [`inbox:history-is-kept` — Each change of an item is kept](#inboxhistory-is-kept--each-change-of-an-item-is-kept)
  - [`inbox:go-to-a-stuck-soldier` — One key goes to a stuck soldier](#inboxgo-to-a-stuck-soldier--one-key-goes-to-a-stuck-soldier)
  - [`inbox:help-finds-and-runs` — The help finds an action and runs it](#inboxhelp-finds-and-runs--the-help-finds-an-action-and-runs-it)
  - [`inbox:main-keys-stay-visible` — The main keys stay visible](#inboxmain-keys-stay-visible--the-main-keys-stay-visible)
  - [`inbox:one-notification-for-all` — One notification covers everything](#inboxone-notification-for-all--one-notification-covers-everything)
  - [`inbox:focus-stays-with-the-user` — The focus stays where the user left it](#inboxfocus-stays-with-the-user--the-focus-stays-where-the-user-left-it)
  - [`inbox:text-is-shown-safely` — Text of a soldier cannot disturb the screen](#inboxtext-is-shown-safely--text-of-a-soldier-cannot-disturb-the-screen)
  - [`inbox:marks-work-without-color` — Each mark is readable with no color](#inboxmarks-work-without-color--each-mark-is-readable-with-no-color)

<!--TOC-->

## Purpose

The dashboard of everything that waits for the user: decisions, scripts, stuck soldiers, work after a reboot, and messages, in one full-screen terminal program. How a soldier asks belongs to `SPEC-questions.md`, and the part where scripts run belongs to `SPEC-board.md`. The keys, the item file, and the machine output are in [the interface contract](./SPEC-inbox/interface-contract.md).

## Requirements

### `inbox:one-place-for-everything` — Everything that waits is in one place

While the dashboard is open, the program MUST show every item that waits for the user, and show each change within one second.

When its connection to the service breaks, the dashboard shows `The connection to the service ended. What you sent last is possibly done. Open the dashboard again with agents-army inbox. esc closes this one.` It does not connect again. Only `esc` closes it, with no question, and each other key does nothing, so nothing that the user still types reaches the shell. The command then prints the same on stderr, except the last sentence, and ends with 1. A service that hangs breaks no connection: a key that it does not confirm in the time of `service:missing-service-is-named` fails with the cause and the next step, and the dashboard stays.

No text of the user goes away with no sign. A line that the user typed as an answer, and that the service did not report as done, shows with the id of its item, such as `Your text for d12: <text>`, on the screen and on stderr. An open editor runs on. When it ends, the dashboard sends nothing and shows `Your text for d12 is in <file>.` in the same places. The same line shows beside the cause when a service that hangs does not confirm the text of an editor. The program does not delete this file, and only the user can read it. The dashboard prints no key that went to a script.

#### Scenario: An update restarts the service while the user types

- GIVEN the open dashboard, where the user pressed `a` on the open question `d12` and typed `Use the second one`
- WHEN an update restarts the service, and the user then presses Enter and `esc`
- THEN the command ends with 1, stderr names `agents-army inbox` and holds `d12` with that text, and `d12` is still open

#### Scenario: A soldier asks while the dashboard is open

- GIVEN the open dashboard with two items
- WHEN a worker asks a question
- THEN the third item shows within one second, and the selected item stays the same

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::one_place_for_everything)'`

### `inbox:tabs-split-the-kinds` — A tab shows one kind of item

The program MUST show a tab for all items, and one tab each for decisions, scripts, stuck soldiers, work after a reboot, and messages, with the count of each.

#### Scenario: Many scripts wait

- GIVEN twelve waiting scripts and one decision
- WHEN the user opens the tab of the decisions
- THEN the list holds that one decision

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::tabs_split_the_kinds)'`

### `inbox:boxes-follow-the-state` — An item is in one of five boxes

The program MUST show each item in exactly one box, by the table.

| Box      | Holds                                                                                                         |
| -------- | ------------------------------------------------------------------------------------------------------------- |
| `Inbox`  | items that wait for the user, a new reply, a stuck soldier, a message, a failure, and a handoff that is ready |
| `Drafts` | items that the user edited and did not submit                                                                 |
| `Queue`  | scripts that the user started, which run or wait for their turn                                               |
| `Sent`   | items that wait for the soldier, held scripts, and a handoff that waits for the restart of the host           |
| `Done`   | closed items, ended scripts, and blocked scripts, with their history                                          |

#### Scenario: A soldier replies to a message

- GIVEN an item in `Sent`, because the user asked its soldier something
- WHEN the soldier replies
- THEN the item is in `Inbox` again, with the reply at its end

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::boxes_follow_the_state)'`

### `inbox:item-opens-beside-the-list` — The selected item shows in full

When the user selects an item, the program MUST show its whole text beside the list: the question, the context, the options, the notes, and the messages.

#### Scenario: The user reads without another window

- GIVEN a decision with a context of forty lines
- WHEN the user selects it
- THEN the text shows beside the list, and the user scrolls it there

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::item_opens_beside_the_list)'`

### `inbox:filter-narrows-the-list` — A filter narrows the list

When the user presses `/` and types, the program MUST show only the items whose id, soldier, or title holds the text, until the user clears it.

#### Scenario: The items of one captain

- GIVEN twenty items of six soldiers
- WHEN the user presses `/` and types `shop`
- THEN only the items of `captain-shop` and those with `shop` in the title show

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::filter_narrows_the_list)'`

### `inbox:item-opens-in-the-editor` — An item opens in the editor of the user

When the user presses the edit key, the program MUST open the file of the item in `$VISUAL`, else `$EDITOR`, and show the dashboard again when the editor ends.

While the editor is open, a change by a soldier waits and lands after it.

When the editor ends and the item is in another box, the dashboard opens that box with this item selected, so the next key counts for it. The tab stays, and a filter that hides the item ends. When the text was sent, and for each other move of the selected item, the list selects the next one, by `board:keys-reach-only-one-target`.

#### Scenario: A soldier replies during the edit

- GIVEN the user has the item `d12` open in the editor
- WHEN its soldier sends a reply
- THEN the text of the user is unchanged, and the reply stands below it after the editor ends

#### Scenario: The user submits after the edit

- GIVEN the questions `d12` and `d13` in `Inbox`, and `d12` is selected
- WHEN the user edits `d12`, closes the editor, and presses the submit key
- THEN the box `Drafts` is open, and the confirmation shows the change of `d12`

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::item_opens_in_the_editor)'`

### `inbox:edit-can-be-the-answer` — An edit of the file is an answer

When the user submits an edited item, the program MUST send the soldier the exact difference that the user made, as the final answer, after one confirmation that shows it.

#### Scenario: The user writes the answer into the text

- GIVEN the user changed option 1 and added a note in the file of `d12`
- WHEN the user submits it and confirms
- THEN the soldier gets both changes, and the item is in `Sent`

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::edit_can_be_the_answer)'`

### `inbox:message-keeps-the-item-open` — A message keeps the item open

When the user sends an edit as a message, the program MUST send it to the soldier and leave the question unanswered.

To a soldier in the archive, the key sends nothing and says so, by the contract.

#### Scenario: The user needs a number first

- GIVEN the decision `d12`
- WHEN the user sends the message `What does option 1 cost?`
- THEN the soldier gets it, the task that waits for `d12` stays blocked, and the item is in `Sent`

#### Scenario: The soldier is in the archive

- GIVEN the open question `d12` of `worker-shop-1`, which a prune archived, and an unsent edit of the user in it
- WHEN the user presses the message key
- THEN nothing is sent, one line beside the list names `agents-army resume worker-shop-1`, and the item is still in `Drafts` with the edit
- WHEN the user resumes the soldier, and presses the message key on this item again
- THEN the soldier gets the edit, no editor opens, and the item is in `Sent`

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::message_keeps_the_item_open)'`

### `inbox:history-is-kept` — Each change of an item is kept

When the user or a soldier changes an item, the program MUST record the change with its author and its time, and show the history on request.

The items are files in a git repository that the program owns. Each change by the user or a soldier is a commit of its own, with its author and its time. A command reports the change as done when the change, its author, and its time are safe on the disk. The commit can follow later, in the order of the changes, also after the next start of the service. While a commit waits, the program tries again at the next change of an item, at the start of the service, and once a minute. A try of each minute that fails counts as no new failure. Until then, the change counts in each place that shows or reads the history. So a git that fails or is missing stops no question, no answer, and no other change of an item. It counts as failed work of the service, by `program:failure-without-a-screen-is-seen`, and a damaged history stays as it is, by `service:damaged-file-stops-only-itself`. If the change does not reach the disk, the command or the key fails with the cause, and the item stays as it was. A text that the user wrote in the editor stays as the unsent edit. Changes that the program itself makes, such as a stuck item, can share a commit. The items never hold a text from the input line of an agent, by the contract.

#### Scenario: Who changed the options

- GIVEN an item that its soldier changed after a message of the user
- WHEN the user opens the history
- THEN it shows both versions, their authors, and their times

#### Scenario: The service is killed after a reply

- GIVEN a soldier whose `agents-army reply` ended with 0, and the service that is killed a moment later
- WHEN the user opens the history of this item after the new start
- THEN it shows the reply with its author and its time

#### Scenario: The history is damaged

- GIVEN the open question `d12`, and a history that git cannot write
- WHEN the user answers `d12`, and git can write the history again later
- THEN the soldier gets the answer at once, one item names the cause, and the history then holds a commit with the answer, its author, and its time

#### Scenario: The item of an unsent text ends

- GIVEN a refused close, and the dashboard that shows the unsent text `blue harbor 42` in its item
- WHEN the user clears the input line, and then opens the item in `Done`
- THEN it shows `draft: unsent text in the input line`, and no file of the state and no commit in the history holds `blue harbor 42`

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::history_is_kept)'`

### `inbox:go-to-a-stuck-soldier` — One key goes to a stuck soldier

When the user presses the go key on a stuck soldier, the program MUST show the terminal of that soldier.

A soldier is stuck in the cases of the table in the contract. An unsent draft makes an item only when it stops a close or a refresh. This item goes away when the input line is empty.

#### Scenario: A worker waits for a permission

- GIVEN a worker at a permission prompt
- WHEN the user presses the go key on its item
- THEN the tab of the worker is in front, and the item goes away with the next event after the user answered the prompt

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::go_to_a_stuck_soldier)'`

### `inbox:help-finds-and-runs` — The help finds an action and runs it

When the user presses `?`, the program MUST show every action of the current view with its key, narrow the list as the user types, and run the selected action on Enter.

#### Scenario: The user forgot the key of the history

- GIVEN a selected decision
- WHEN the user presses `?`, types `hist`, and presses Enter
- THEN the history of that decision shows

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::help_finds_and_runs)'`

### `inbox:main-keys-stay-visible` — The main keys stay visible

The program MUST show the main keys of the current view in the last line of the screen.

#### Scenario: Another view, other keys

- GIVEN the tab of the decisions
- WHEN the user changes to the tab of the scripts
- THEN the last line shows the keys of the scripts

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::main_keys_stay_visible)'`

### `inbox:one-notification-for-all` — One notification covers everything

While items wait, the program MUST keep at most one desktop notification, with the count and a button that opens the dashboard, and remove it when nothing waits.

The notification names each item, and stays until nothing waits or the user closes it. After the user closed it, the next new item shows it again, and so does a command of the user that fails again, by `program:failure-without-a-screen-is-seen`. While the dashboard has the focus, no notification shows.

#### Scenario: Three questions within a minute

- GIVEN a closed dashboard
- WHEN three soldiers ask one question each
- THEN one notification shows the count 3 and names the three questions, and its button opens the dashboard

#### Scenario: The user is away

- GIVEN one waiting question and its notification
- WHEN the user comes back after an hour
- THEN the notification is still there

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::one_notification_for_all)'`

### `inbox:focus-stays-with-the-user` — The focus stays where the user left it

When an item arrives or a soldier changes, the program MUST keep the window, the tab, and the desktop that the user has in front.

#### Scenario: The user writes in another window

- GIVEN the user types in a browser
- WHEN a script needs input
- THEN the browser keeps the focus

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::focus_stays_with_the_user)'`

### `inbox:text-is-shown-safely` — Text of a soldier cannot disturb the screen

When the program shows text that a soldier wrote, it MUST print each control character other than a line end or a tab in a visible form.

The contract of `SPEC-messages.md` names the characters that count, and the marks of the lines.

#### Scenario: A reason with an escape code

- GIVEN a script whose reason holds a code that clears the screen
- WHEN the user selects it
- THEN the code shows as text, and the screen stays as it is

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::text_is_shown_safely)'`

### `inbox:marks-work-without-color` — Each mark is readable with no color

When the program shows a state, it MUST use a word or a sign for it, and color only as an addition that `NO_COLOR` turns off.

#### Scenario: A terminal with no color

- GIVEN `NO_COLOR` is set
- WHEN the user looks at a failed and a running script
- THEN each one has its own sign and word

Verify: `cargo nextest run --test acceptance -E 'test(=inbox::marks_work_without_color)'`
