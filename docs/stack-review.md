# Stack Review

Stack Review handles a confirmed linear branch stack in a channel's GitHub tab.
It does not infer a stack from titles or enqueue independent reviews and assume
the agents will coordinate. The owner previews 2–20 PRs in base-to-tip order,
confirms the pinned commits, and chooses one agent for the entire sequence.

## Scope and UI

Open **Review stack**, use the multi-selection or enter PR numbers, then
**Preview stack**. Existing single-PR tasks do not prevent including that PR;
the stack stores its own per-layer reports and does not reassign or overwrite
those tasks. The base of each layer must be the preceding PR's current head
branch and SHA. Each head must contain its current base commit, checked through
GitHub's compare API. Reordering invalidates the preview and confirmation.
Diverged branches, unrelated PRs, DAGs, and same-base cumulative patch series
must be rebased into a linear branch stack before using this first version.

The inline workspace retains the GitHub page, supports narrow phone screens,
and lists saved stacks after reload. Reports are selected in the phase list.
One parent task/thread contains the manifest, stage assignments and reports.
No GitHub review, comment, approval or merge is posted by these operations.

## Persistence and execution

`github_stack_reviews` stores a versioned JSON record with the repository,
agent, parent task/thread, ordered base/head snapshots, stage tokens, inbox IDs,
reports and cursor. Create uses an idempotency UUID; unfinished overlapping
stacks in the same channel are rejected. Existing PR task review anchors are
never advanced by stack dispatch or completion.

The supervisor owns a background worker. Each stage assignment inserts its
source message and inbox item together with the stage cursor state in one
`BEGIN IMMEDIATE` transaction. Ordinary inbox scheduling then executes it.
A crash after insertion recovers the existing inbox rather than creating a new
assignment. Managed parent tasks are excluded from generic agent-restart
backlog dispatch so that restarting cannot bypass stage ordering.

Execution is: whole-stack reading, PR 1 through PR N, synthesis. Assignments
include fixed base/head commits, explicit incremental diff instructions and all
previous reports, so a provider session rotation does not lose shared context.
The agent must fetch these exact commits into an isolated checkout. It must not
replace them with moving tips or post results to GitHub without authorization.

The `stack_review_stage_complete` event must come from the assigned agent's
active run attached to that stage's inbox, with its current token. The complete
Markdown report and next cursor are committed together. The worker waits until
the prior work item is terminal before dispatching the next. A task status
change, ordinary final message or successful process exit does not count as a
review report. The synthesis completion moves the parent task to `in_review`.

## Recovery and version drift

**Pause after current stage** lets an assigned stage finish, then waits for
**Resume**. A terminated stage without an accepted receipt becomes `failed`;
**Retry stage** preserves earlier reports and creates a fresh token. Old tokens,
wrong agents, unrelated runs and duplicate completion events cannot advance it.

Before each new stage and before declaring the stack complete, the worker
re-reads every PR's open state, base/head SHA and branch names. A changed manifest
becomes `changed`; it retains its reports at the old versions and offers no
resume/retry. Cancel it and preview a new stack. Transient GitHub verification
errors become `failed` and can be retried without discarding earlier reports.
Reports saved during a concurrent push remain explicitly tied to their pinned
commits; they never claim to cover the updated version.

**Cancel remaining stages** stops future dispatch and invalidates further
receipts. It does not kill an already executing agent turn. The parent task
moves to `in_review` so the owner can inspect partial results. Closing or
refreshing the browser has no scheduling effect.

## Validation

Backend tests use fresh synthetic SQLite databases and simulated provider runs.
They cover manifest validation, idempotency, overlap rejection, explicit receipt
authorization, serial execution, pause/resume, recovery, retry tokens and drift.
The synthetic GitHub browser suite covers desktop and phone preview/start,
report display, reload recovery, pause/resume/retry and changed-version controls.
No test dispatches a real review agent or writes to GitHub.
