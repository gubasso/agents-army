# Refresh Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`refresh:soldier-or-user-decides` — The soldier or the user decides on a refresh](#refreshsoldier-or-user-decides--the-soldier-or-the-user-decides-on-a-refresh)
  - [`refresh:work-is-never-cut` — A refresh never stops work in the middle](#refreshwork-is-never-cut--a-refresh-never-stops-work-in-the-middle)
  - [`refresh:size-gives-one-notice` — A large context gives one notice](#refreshsize-gives-one-notice--a-large-context-gives-one-notice)
  - [`refresh:refresh-needs-a-passed-handoff` — A refresh starts only from a passed handoff](#refreshrefresh-needs-a-passed-handoff--a-refresh-starts-only-from-a-passed-handoff)
  - [`refresh:refresh-needs-the-end-of-a-turn` — A refresh needs a known end of the turn](#refreshrefresh-needs-the-end-of-a-turn--a-refresh-needs-a-known-end-of-the-turn)
  - [`refresh:next-generation-takes-over` — The next generation takes over the same seat](#refreshnext-generation-takes-over--the-next-generation-takes-over-the-same-seat)
  - [`refresh:messages-wait-for-the-next-generation` — A message during a refresh is not lost](#refreshmessages-wait-for-the-next-generation--a-message-during-a-refresh-is-not-lost)
  - [`refresh:superior-sees-the-generation` — The superior sees a refresh without a turn](#refreshsuperior-sees-the-generation--the-superior-sees-a-refresh-without-a-turn)
  - [`refresh:stopped-refresh-waits` — A refresh that cannot finish waits](#refreshstopped-refresh-waits--a-refresh-that-cannot-finish-waits)
  - [`refresh:compaction-gives-the-story-back` — A compaction by the agent gives the story back](#refreshcompaction-gives-the-story-back--a-compaction-by-the-agent-gives-the-story-back)
  - [`refresh:earlier-generations-stay` — The earlier handoffs stay](#refreshearlier-generations-stay--the-earlier-handoffs-stay)

<!--TOC-->

## Purpose

How a soldier continues its work with an empty context, for better work and fewer tokens. What it carries over belongs to `SPEC-handoff.md`. The commands and the configuration are in [the interface contract](./SPEC-refresh/interface-contract.md).

## Requirements

### `refresh:soldier-or-user-decides` — The soldier or the user decides on a refresh

When a soldier asks for its own refresh, or the user asks for it, the program MUST accept it with no authorization, and refuse a request of any other soldier.

A superior can propose a refresh in a message. If the soldier does not run, the program refuses the request of the user, and names `agents-army resume`.

A refresh is accepted when `agents-army refresh` of the soldier passed the check. A request of the user alone is no accepted refresh. From then on, and until the next generation starts, the program refuses another request, and names the cause and `agents-army restart`, except where `refresh:stopped-refresh-waits` asks the soldier for its story again. A second request of the user before the refresh is accepted changes only the next scope, when it names one, and the count of the failed checks stays.

#### Scenario: A captain wants a fresh worker

- GIVEN a worker in the middle of its task
- WHEN its captain runs `agents-army refresh worker-login`
- THEN the command fails, and the worker works on

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::soldier_or_user_decides)'`

### `refresh:work-is-never-cut` — A refresh never stops work in the middle

When the user asks for a refresh, the program MUST tell the soldier once, and let the soldier choose the point where it writes its handoff.

The user can name the next scope with the request. The text to the soldier then shows it, and says that it belongs into `## Next steps` of the story. When a second request names another scope, the soldier gets one more text, with the new scope.

#### Scenario: The user asks during a hard problem

- GIVEN a worker that looks for the cause of an error
- WHEN the user asks for its refresh
- THEN the worker finds the cause first, and then writes its handoff

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::work_is_never_cut)'`

### `refresh:size-gives-one-notice` — A large context gives one notice

When the context of a soldier passes the size in `refresh.notice_at`, the program MUST tell that soldier once, and nobody else.

Where an agent cannot tell its size, no notice comes, and `agents-army doctor agents` says so.

#### Scenario: A captain passes the size

- GIVEN a captain with a context just below the size
- WHEN two more turns take it above
- THEN it gets one notice, and works on until a clean point

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::size_gives_one_notice)'`

### `refresh:refresh-needs-a-passed-handoff` — A refresh starts only from a passed handoff

When a soldier asks for its refresh, the program MUST check its handoff first, and refuse the refresh with each problem while the check fails.

The soldier works on with its full context until the check passes. Only the checks of `agents-army refresh` count, not those of `agents-army handoff check`. After three failed checks in a row, the program ends the request and lists the soldier as stuck with the problems, so that the user can look.

#### Scenario: A story without its next steps

- GIVEN a handoff with no next steps
- WHEN its soldier runs `agents-army refresh`
- THEN the same conversation goes on, and the output names `## Next steps`

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::refresh_needs_a_passed_handoff)'`

### `refresh:refresh-needs-the-end-of-a-turn` — A refresh needs a known end of the turn

If the profile maps the end of a turn, and neither the event `started` nor `turn_ended` arrived from the running process of the soldier, then the program MUST refuse its refresh and name `agents-army agent settings`, and `agents-army restart` for a soldier that started before its settings.

A restart and a resume start a new process, and an event of an earlier one does not count.

If the agent reports a value of `status.idle` while an accepted refresh waits, the turn counts as ended, and the refresh goes on. If the profile maps the end of a turn and has no `status`, only an event ends the turn. The event `interrupted` ends a turn too.

For an agent that cannot report the end, the command `agents-army refresh` itself is the end: the soldier stops its work after it.

#### Scenario: The settings of the agent are not installed

- GIVEN a soldier whose agent never sent an event
- WHEN it asks for its refresh after a passed handoff
- THEN the same conversation goes on, and the error names the settings

#### Scenario: The settings go away before a restart

- GIVEN a soldier whose earlier process sent its events, and whose settings no longer call the program
- WHEN it restarts, and then asks for its refresh after a passed handoff
- THEN the same conversation goes on, and the error names the settings

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::refresh_needs_the_end_of_a_turn)'`

### `refresh:next-generation-takes-over` — The next generation takes over the same seat

When the turn ends after an accepted refresh, the program MUST start a new conversation from the handoff, with the same name, rank, superior, tasks, questions, scripts, scratch folder, and place.

#### Scenario: A captain with three workers

- GIVEN a captain with three workers and an open question
- WHEN it refreshes
- THEN the three workers stand under it, the answer reaches it, and its context holds the handoff and no earlier message

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::next_generation_takes_over)'`

### `refresh:messages-wait-for-the-next-generation` — A message during a refresh is not lost

While a refresh runs, the program MUST keep each message and answer for the next generation.

#### Scenario: An answer at the wrong moment

- GIVEN a captain whose old conversation ended a second ago
- WHEN the user answers its question
- THEN the next generation gets the answer

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::messages_wait_for_the_next_generation)'`

### `refresh:superior-sees-the-generation` — The superior sees a refresh without a turn

When a refresh ends, the program MUST show the new generation in the heading of each later message of the soldier, and send no message about the refresh.

A message would start a turn of the superior for nothing. `agents-army list` shows the generation of each soldier too.

#### Scenario: A report after a refresh

- GIVEN a worker that refreshed once, and its captain, which got no message about it
- WHEN the worker sends its captain `done: the login works`
- THEN the heading of that message names the worker and its second generation

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::superior_sees_the_generation)'`

### `refresh:stopped-refresh-waits` — A refresh that cannot finish waits

If the next generation cannot start, then the program MUST keep the handoff, list the soldier as stuck with the cause, and finish the refresh when the cause is gone.

When unsent text was the cause, the next step depends on what the user does with it:

- If the user deletes the text, the refresh goes on by itself.
- If the user sends the text, the handoff is older than the last words of the user, so no generation starts from it. The soldier answers first. The program then asks it once to write the story of the handoff again, and the refresh goes on after the handoff passes its check. Until then, each message reaches the soldier as usual.

If the program cannot tell which of the two happened, it treats the text as sent. For each other cause, the next restart or resume finishes the refresh, with no authorization.

#### Scenario: The user typed in the tab

- GIVEN an accepted refresh, and unsent text in the input line
- WHEN the turn ends
- THEN the old conversation stays, the stuck item shows the text, and the refresh goes on when the user deletes the text

#### Scenario: The user sends the text

- GIVEN a refresh that waits, because the input line holds `use the blue design`
- WHEN the user sends that text
- THEN the soldier answers it, writes its story again, and the next generation starts from the new story, with that text as the last message

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::stopped_refresh_waits)'`

### `refresh:compaction-gives-the-story-back` — A compaction by the agent gives the story back

When the agent shortens its own context, the program MUST give the soldier its name, its rank, its superior, its tasks, its open questions, and the story of its last handoff again, with each text of the user since that handoff.

The texts of the user are those of `handoff:words-of-the-user-are-kept`, and they stand word for word. Where the agent does not take the whole text, its first line says how many bytes are missing, and names `agents-army whoami --words` and `agents-army handoff show`. The first one prints all texts of the user, and the second one the story. Where the profile has no `conversation.author`, these texts are the answers, the messages, and the brief of the user. A soldier with no handoff gets the texts since its start, and no story. Where the agent got its rules from a hook, the text starts with the request to read them again with `agents-army whoami --rules`, before it goes on with its work. When a part is missing, the line on the missing bytes comes first, and the request follows it.

Where the agent does not report a compaction, `agents-army whoami` gives the same text.

#### Scenario: An agent compacts in a long task

- GIVEN a worker of the second generation
- WHEN its agent compacts the conversation
- THEN its next turn starts with its name, its rank, its task, and the story

#### Scenario: An agent with its rules in the conversation

- GIVEN a worker whose agent got its rules from a hook at the start
- WHEN its agent compacts the conversation
- THEN its next turn starts with the request to run `agents-army whoami --rules`, and the story follows

#### Scenario: The user changed the plan after the last handoff

- GIVEN a captain whose user wrote `use the blue design` after its last handoff
- WHEN its agent compacts the conversation
- THEN its next turn starts with the story and with these words

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::compaction_gives_the_story_back)'`

### `refresh:earlier-generations-stay` — The earlier handoffs stay

When a refresh ends, the program MUST keep the story, the evidence, the log, the state, and the words of the user of each earlier generation, and the copy of the conversation of the last three.

They stay as long as the program has a record of the soldier, also after its retirement. Only the older copies of the conversation go, because they are large.

#### Scenario: A detail from last week

- GIVEN a captain of the sixth generation, with a log in the handoff that generation 2 started from
- WHEN it runs `agents-army handoff list`, and then shows that log
- THEN the handoffs of the generations 2 to 6 show, and the log is there

Verify: `cargo nextest run --test acceptance -E 'test(=refresh::earlier_generations_stay)'`
