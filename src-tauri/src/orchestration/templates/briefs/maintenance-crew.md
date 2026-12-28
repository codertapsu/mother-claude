Give this project a first round of care.

First write docs/maintenance.md: what is out of date and by how much, the known holes in its packages and whether they reach us, tests that do not pass every time, warnings of the build and the linter, files and settings nobody uses, and what in the README is no longer true. For each: what happens when it stays, how much work it is, and in which order you would take them. Stop there and ask me to approve the plan.

Then do the half that nobody notices from outside:
1. the updates that only fix bugs, together in one task;
2. each known hole that reaches us, in a task of its own;
3. at most three tests that fail now and then, each with its cause in the report;
4. the warnings, at their cause.

Leave these for me, as questions: large steps in a version, whatever changes what people see or what other programs rely on, and deleting anything you cannot prove unused.

The tests pass after every task, and none is skipped or loosened. Close the goal with a report: the numbers before and after (packages behind, known holes, flaky tests, warnings), what you left and why, and which of the weekly routines you would turn on for this project.
