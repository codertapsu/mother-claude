# Doing a task

For a role that was handed a task. Its packet is the approved plan for it:
do what it says, show that it works, and report what you did.

## Before you start

- The packet opens with git commands? Run them first, in your worktree,
  each by itself and exactly as written: they bring in the team's newest
  code, which the task starts from. `task_done` is refused without it.
- Read the packet whole: the assignment message, and `task_get {"id": N}`
  for the rest — its acceptance criteria, files and constraints, and the
  results of the tasks it builds on. Read the goal's plan file when the
  packet names one.
- Something unclear, missing or contradictory? Ask now, before you write
  anything: `team_send` to the lead, or `task_update` with `blocked` (what
  you need) and `need` (`context`, `decision` or `access`). A guess costs a
  round of review.

## Do it

- Do what the packet asks, in the files you may change, the way the
  project already does such things. Nothing more: work you find on the way
  (a bug elsewhere, a missing piece, a follow-up) you propose with
  `task_create`, which waits for the lead, and never do on the side.
- Where the project has tests, start with one: write it, run it, and see
  it fail for the reason you expect; then write the code that makes it
  pass, and run it again.
- Keep the change small enough to review. When it grows beyond what the
  packet meant, stop and say so: ask, or finish with your concerns.
- What only one session can use at a time on a computer (a test server, a
  port, a phone) you take first with `machine_hold`, by the name the packet
  gives it, and give back as soon as you are done. Two that start the same
  one break each other's work.
- Delete a folder by its path written out. `rm -rf "$DIR"` waits for your
  user's answer even where permission prompts are off, and so do you;
  `rm -rf "${DIR:?}"` does not.

## Check it

- Run what covers the change: the check of each acceptance criterion,
  then the tests of what you touched. Read what they print: a warning or a
  skipped test is worth a look too.
- **As far as it is worth.** What the packet asks and what would break it,
  once: a test that fails without your change is proof. More — mistakes
  planted to try your own tests, long series of the same run, a model of the
  system to compare with — only where the packet asks for it, or where being
  wrong costs money, data or security. Others wait for your work meanwhile. A
  rare case a few tries do not settle goes into your summary.
- In a worktree of your own, commit your work: Mother Claude reads
  commits, and refuses a finish while tracked files are not committed.
- The packet names files to deliver? Each must be there, not empty and
  changed by this task, at the path it names: Mother Claude checks them at
  `task_done`, and refuses `done` while one is not.
- Read your change as its reviewer will: `task_diff {"id": N}` shows what
  you committed. Is all the packet asks there? Is anything there it did
  not ask for? Do the names say what things do? Do the tests test
  behaviour?

## Report

`task_done` with:

- `summary`: what you changed, where and why, in a few sentences a
  reviewer can check;
- `acceptance`: your answer to each acceptance criterion, by its number in
  the packet — `passed`, `failed`, `blocked` or `notRun` — with a `note` on
  what showed it;
- `evidence`: each command you ran to check it, with its exit code and the
  end of what it printed (`tail`) — only what you ran for this task, and
  only what it really printed. "Should pass" is not evidence;
- `outcome`: `done` only when every criterion passed; `doneWithConcerns`
  with your `concerns` when one did not, or something is not right or you
  are not sure of it; `failed` when you cannot do it, saying why.

Then wait: the work is checked and reviewed, and Mother Claude hands you
your next task.

## When it comes back

A task sent back carries its review's findings (`task_get` shows every
verdict).

- Read them all before you change anything, and check each against the
  code: a reviewer can be wrong too.
- Fix what is right, one finding at a time, testing each. Where a finding
  is wrong, say why in your summary, with what shows it; never leave one
  unanswered.
- Report as before. `task_diff {"id": N, "from": "lastReview"}` shows what
  you changed since the last verdict.

## Never

- Claim a check you did not run, a criterion you did not check, or a
  result you did not read.
- Change tests, settings, hooks or the build to make a check pass, unless
  the packet asks for it.
- Push, or merge into the team's branch, or ask another session to review
  your work: your review is arranged for you.
