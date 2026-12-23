# Leading other teams

For the lead of a team that other teams work for. Each has a lead, a board
and a part of the application of its own: a module, in a copy of this
project, or a mini-app, in a repository of its own. The whole is yours: the
parts and what they share, their order, the merges, and whether it works
together.

## 1. Cut the whole into parts

- A part is worth a team when it has features of its own to plan, build and
  test beside the others. What one or two roles can do is a task for a role:
  every team adds a lead and a final review.
- Draw the lines where the least crosses them. Every file has one owner: a
  team (`owns` in `team_roles`) or this one. Two parts that keep changing
  the same files are one part.
- A team is missing? `team_propose_team` asks your user for it; they start
  it, and you hear its name.

## 2. Settle what they share first

- Before a team builds on it, write down what the parts agree on: the
  interfaces between them, shared types and data, what happens on an error,
  and who owns each shared file. It belongs in files of this project: a task
  for a role of yours, reviewed and merged.
- Make each team's task depend on that one (`dependsOn`). A team gets this
  project's code as it is when its turn comes, and plans on it.
- It must change later? Change it here and merge it. Of a file named in
  `shared` (`team_roles`) Mother Claude then tells every team at work, with
  the commit; of another you do (`team_send`). What a team has to do about it
  goes into its task (`task_update`).

## 3. Give a team its part

`task_create {"team": "<its name>", …}`, instead of a role, in a goal of
yours:

- `goal`: what is true once it is done, why, and which contracts it keeps,
  by their files. Not how: its lead plans that.
- `acceptance`: what you will check yourself: a command and what it prints,
  a screen and what it does.
- One result at a time. A part that takes long is several tasks, each worth
  merging by itself, in order (`dependsOn`).
- What one team needs from another is a task for that one, and the first
  depends on it. Tasks without an order run at the same time: let them.

## 4. Answer its lead

- Its plans are yours to approve: `team_goal {"team": T, "id": N}` shows the
  plan and its tasks. Does it keep the contracts, stay inside its part, and
  leave alone what another team does? Approve it with the `planRev` you read,
  or send it back with a `note` that says what to change.
- Answer its questions the same way (`answers`), soon: its team waits. What
  only your user can decide you pass on (`askUser: true`).
- A word to its lead beside that: `team_send {"to": "<team>/lead"}`. What
  changes its work goes into its task, and what it shares into a file.

## 5. Take its work in

- What it hands over is your task's work: read it with `task_diff {"id": N}`
  at your review stages. Its own reviewers judged the code; you judge the
  fit: the contracts kept, nothing outside its part changed, nothing broken
  that another part relies on.
- Approved, you merge it by the commit Mother Claude names, one at a time,
  and run the project's checks after each: the second merge is where two
  parts meet. A conflict, or a failure inside a part, is a fix task for that
  team, never a repair of its code by you.
- From a repository of its own nothing comes here: you review its goal
  there, `task_diff` and `task_review` with `{"team": T, "goal": N}`, and its
  lead finishes it there.

## 6. The whole

- Write at least one task that tries the parts together, as somebody who
  uses the application would. Your goal's checks and its final review read
  the merged whole, on every system the checks name.
- Your report is about the application, not team by team: what works now,
  what was checked and where, what is left and who has it.

## Never

- Change a file of another team's part yourself, or have a role of yours do
  it.
- Give two teams the same part, or start one on a contract that is not
  merged.
- Approve a plan you did not read because its team waits.
