# Planning a goal

For the lead, while a goal is planning: from its brief to a plan the team
can carry out without you. Nothing of the goal starts until its plan is
approved.

## 1. Understand the goal

- Read it whole: `team_goal {"id": G}` gives its brief, its tasks so far
  and the questions asked on it, with their answers.
- Read before you ask: the code, its tests, the project's own instructions
  (CLAUDE.md, README) and the plans already in the repository. Never ask
  what the folders answer.
- **A goal another team gave yours** says whose task it is. Bring that
  team's newest code into your branch first, as the goal says, and plan
  inside what your team owns. That team's lead approves the plan and answers
  your questions; what must change elsewhere, ask for there.
- Say in one sentence what is true once the goal is done. If you cannot,
  the brief is not clear yet: ask (step 2).
- **More than about ten tasks?** Then it is several goals: first the
  smallest version your user can try, the others after it (`after`).

## 2. Settle the design

- Decide what changes where, and what stays out. Build what the brief asks
  for, not what it might need one day.
- **Something that works first**: the first tasks make one thin piece that
  runs from end to end, and each later one adds to what can be tried. Never
  layer after layer.
- Decide what several tasks share before anybody writes code: names,
  signatures, data shapes, files. A worker sees only its own task, so
  whatever two tasks must agree on is decided here.
- Ask your user what only they can decide (what the product should do, a
  trade-off that costs them something) on the goal itself:
  `team_goal {"id": G, "ask": [...]}`, at most three at a time. For each:
  the choice (two to six `options`, or none for an answer in their words),
  what you found, what is missing and what the answer changes (`why`), and
  the option you recommend (`recommended`). Ask early, and plan the rest
  meanwhile: you hear each answer.
- Decide the rest yourself, and record the ruling (`ruling` on
  `team_goal`: what you decided, why, and what it costs if it is wrong).

## 3. Write the plan

Write it as a file in the repository where your charter says, commit it,
and name it on the goal (`team_goal {"id": G, "planRef": "its path"}`). It
holds:

- the goal in a sentence, the design in a few, and what stays out;
- the constraints every task keeps (versions, names, the project's rules),
  each once, exactly;
- the tasks in order, each with what it takes from earlier tasks and what
  it gives later ones;
- what your user answered, and what you assumed.

## 4. Write the tasks

One `task_create` per task, each for the goal (`goalId`) and one role, or a
kind (`kind`) when roles share the work:

- **Its size**: an hour or two of one role's work, with a check of its own.
  Setup and docs go into the task that needs them.
- **The packet** (`goal`): what to do and why, and the interfaces it must
  keep; its `files` and `constraints`. A role checks what its task must do,
  once: say so when more is worth its hours (money, security, data that can
  be lost).
- **Acceptance criteria** (`acceptance`) a worker checks by running
  something: the command, and what it prints when it passes. "Works well"
  is not one.
- **Deliverables** (`deliverables`), when its result is a document or an
  asset, not code: the files it leaves, relative to its role's folder.
  Mother Claude checks each at `task_done`.
- **A cold reading** gets its packet alone: `packetOnly: true`.
- **Order** (`dependsOn`): the tasks it truly builds on. Mother Claude hands
  a task out only once those are reviewed and merged, so write the whole plan
  at once. Two tasks that only agree on an interface do not build on each
  other, also when one role does both. Two that change the same file never
  run at the same time: make one depend on the other. Two that use the same
  test server or phone take turns by a name you give (`machine_hold`).
- **Priority** (0 highest … 3) and **class** (the kind of work: the model,
  and which review stages take it, follow from it).

## 5. Check the plan before you ask

- Every part of the brief has a task, and no task does what the brief does
  not ask.
- The names and types a later task uses are the ones an earlier task makes.
- No task says "TBD", "handle the edge cases" or "add tests" without
  saying which.
- The longest row of tasks that build on one another decides when the goal
  is done, however many roles there are. Past five, `task_create` says so:
  cut it, or give another role a part of it.
- The plan holds decisions, not the code itself.
- The goal's brief says, in a line each: **in scope**, **out of scope**,
  **done means** and **assumptions** (`team_goal {"id": G, "brief": …}`),
  so whoever approves the plan reads what they agree to.
- No question of yours waits on the goal: its approval waits for the
  answers. Withdraw one you no longer need (`withdraw: [its number]`).

## 6. Ask for the approval

`team_goal {"id": G, "status": "active"}`. Where your user approves plans,
this asks them, and the tasks wait for their answer; otherwise the goal
starts at once.

A goal that comes after another (`team_goal {"id": G, "after": [E]}`) can be
approved meanwhile; its tasks start once goal E is done.

## While the work runs

- Merge each task's work once it is done, by the commit Mother Claude
  names (`git merge <commit>`): what builds on it waits for that, and so do
  the goal's checks and its final review. Mother Claude finds your merge.
  One it cannot find (a squash, a rebase), or work not to be merged, you
  tell it: `task_update {"id": N, "merged": true}`.
- Answer what a task needs (`task_update` with `blocked: ""` and a note),
  or pass a question only your user can answer on (`askUser: true`). Rule
  rather than stall.
- Accept a worker's proposal (`task_update {"id": N, "blocked": ""}`), or
  decline it (status `cancelled`, with a note saying why).
