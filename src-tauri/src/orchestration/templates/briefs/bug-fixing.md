Fix the bugs listed in BUGS.md at the root of this project.

For each bug:
1. Reproduce it first. If you cannot, say what you tried and leave it to me: don't fix what you could not see.
2. Find its cause, and name it in the task (the file and the line).
3. Write one task for the fixers (kind "fixer"): the steps to reproduce it, what should happen instead, and the test that must fail before the fix and pass after it.

Rank the tasks: data loss and security first, then what most users run into. Two fixes in the same file never run at the same time: make the second depend on the first.

A fix changes only what its bug needs: no refactoring, renaming or dependency upgrades on the way. If a fix needs a bigger change, propose it as a task of its own and ask me.

Ask me to approve the plan (the ranked tasks). When every fix is accepted and the final review approves the goal, close it with a report: for each bug its cause, the fix and its test, and the bugs you could not reproduce.
