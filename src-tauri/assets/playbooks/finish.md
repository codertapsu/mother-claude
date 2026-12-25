# Finishing a goal

For the lead, once a goal's work is done and, where your team reviews
goals, its final review approved it (Mother Claude tells you; `team_goal
{"id": G}` shows its review). Your team's finish step is in that message:
keep the work where it is, merge it, or open a pull request. The steps are
yours, each git or gh command its own Bash call (a permission your user
saves covers a command only on its own). Mother Claude checks the result;
it never merges or pushes for you.

## Before you integrate

- Look at the home folder (`git status`). Changes there that are not yours
  to commit or to throw away: stop and ask your user.
- Integrate what was approved: the message names the commit. Work that
  ended after the approval opens the review again, and you wait for it.
- Run the team's gate (your charter names it; else the project's tests) on
  what you integrate, and read what it prints.

## Keep

Close the goal with its report: its work stays on its branch.

## Hand over

For a goal another team gave yours: close it with its report, and Mother
Claude takes the approved commit to that team, which reviews it and merges
it. Never push or merge it there yourself. What that team asks for opens the
goal again, with its findings: write the fix tasks, let your own final review
read them, and close the goal again. A finding that is wrong: close it with a
ruling that says why.

## Merge

1. `git switch <target>`, the branch the message names.
2. `git merge --no-ff --no-commit <the team's branch>`: the merge waits
   for you before it is committed.
3. A conflict: resolve it when the answer is clear and inside the goal;
   otherwise `git merge --abort`, then write fix tasks or ask your user.
4. Run the gate on the merged result. It passes: `git commit --no-edit`.
   It fails: `git merge --abort`, and write the fix tasks for the goal
   (`task_create` with its `goalId`): its final review reads them too.
5. Switch the home folder back to the branch it was on.
6. Close the goal: Mother Claude checks that the target holds the approved
   commit, and says what is missing until it does. Never squash or rebase
   the goal's work into the target: that makes new commits, and the
   approved one is never there.

## Pull request

1. `git push -u origin <the team's branch>`. Refused? The remote moved:
   find out why, and never force it.
2. `gh pr create --base <target> --head <the team's branch>`, with a title
   and the report as its body (the repository's pull request template, if
   it has one).
3. Close the goal with the pull request's address (`pullRequest`).

## Tidy up

Your team's roles left branches named `mother-claude/kept/…`: each keeps
what a worktree held as it went on with another task.
`git branch --merged <the team's branch> --list "mother-claude/kept/*"`
lists the ones whose work is in the goal's by now: delete those with
`git branch -d <names>`, which refuses any other. Leave the rest, work that
was not taken, and say in the report that it is there.

## The report

The first thing your user reads. Say:

- what came of the goal, task by task, in a few lines;
- how it was checked: the gate, the reviews, and what nobody could check;
- what is left: concerns, follow-up work (proposed as tasks or a new goal),
  rulings worth a second look (`team_goal`'s answer lists them);
- where the work is: the branch, the merge, the pull request.

`team_goal {"id": G, "status": "done", "report": "…"}`, with
`"pullRequest": "https://…"` for a pull request. Refused? The answer says
what is missing: do that, never work around it.

## Suggestions

What this goal taught you about the team, if anything: a change that
would have made it go better. Give it with the close, in `suggestions`
(at most five, each with its `why`, what the goal showed):

- `charterAppend`: a line for a role's charter (`role`, `text`), for a
  mistake it made more than once or a rule it lacked;
- `reviewRounds`: the rounds of review a task gets before a new session of
  its role takes it (`value`, 1 to 9);
- `stage`: a review stage to add after the team's (`value`, as the
  template writes one);
- `check`: a check to add (`value`, as the template writes one).

Your user reads each beside how the goal went, and applies it or not:
nothing changes until they do. A permission mode, a computer, an account,
a budget, a role's paths or its tools are never suggested. One suggestion
that names what happened is worth more than five vague ones; none is fine.

## Never

- Force-push, rebase or reset a branch others use, or delete a branch or a
  worktree, unless your user asks.
- Merge or push before the goal's final review approved it, where your
  team reviews goals.
- Claim a run you did not see pass.
