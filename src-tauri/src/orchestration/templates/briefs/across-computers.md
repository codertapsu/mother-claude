Make the notes command-line tool in this project work on Windows as well as on macOS.

Today notes keeps its data in ~/.notes/notes.json, opens the editor named by $EDITOR, and its tests pass only on macOS. On Windows it should:
1. Keep its data in %APPDATA%\notes\notes.json (on macOS and Linux it stays in ~/.notes/notes.json, and nothing that exists is moved).
2. Open the editor named by %EDITOR%, else notepad.exe.
3. Print paths the way the system writes them.
4. Pass the same tests: tests that use paths work on both systems, and new tests cover the data folder on each.

The plan:
- the builder, here: the data folder and the editor behind one function per platform, with tests that run on both;
- then "Check on another computer", once the builder's task is accepted: npm install and npm test on that computer at that commit, a fix for whatever fails only there, and the test summary in its report.

Ask me to approve the plan. Accept the work once the tests pass on both computers, and close the goal with a report that quotes the test summary from each.
