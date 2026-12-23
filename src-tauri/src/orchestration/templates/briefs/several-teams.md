Build daybook, a command-line app for a person's day, as an application of two modules in this repository. Node.js 20 or later, no dependencies.

- Tasks (src/tasks/**, test/tasks/**): daybook task add <text> --due <date>, daybook task list, daybook task done <number>.
- Journal (src/journal/**, test/journal/**): daybook journal write <text>, daybook journal show [<date>], daybook journal search <word>.
- What they share is this team's: where a person's data is kept and how a file is written safely, what a date looks like on the command line, and how a module offers its commands. contracts/ says it, src/shared/** does it, and bin/daybook.js runs the module that was asked for.
- One thing joins them: daybook today shows the tasks due today, then what was written today.

How to go about it:
1. The contracts, the shared code and an empty shell, by your own roles, merged first: with package.json ("test": "node --test"), its package-lock.json and .gitignore.
2. Then ask me for two teams from the Module team template, Tasks and Journal, each owning its files above. Give each its part; they may work at the same time.
3. daybook today, once both parts are merged, here.

Done means:
1. npm test passes on the whole.
2. A person adds a task due today, writes a line in the journal, and daybook today shows both.
3. No team changed a file of another's.

Ask me to approve the plan. Close the goal with a report on the application: what works, what was checked and tried, and what is left.
