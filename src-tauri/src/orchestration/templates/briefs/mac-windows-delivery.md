Build clipnote, a small command-line app for macOS and Windows, in this project. Node.js, no dependencies.
1. clipnote add <text> saves a note with its date.
2. clipnote list shows the notes, numbered, newest first.
3. clipnote copy <number> puts that note's text on the clipboard.

What differs on each system: the notes live in ~/Library/Application Support/clipnote/notes.json on macOS and in %APPDATA%\clipnote\notes.json on Windows, and the clipboard is pbcopy on macOS and clip.exe or PowerShell on Windows.

The first task sets the project up: package.json with a bin entry and "test": "node --test", its package-lock.json, .gitignore, and the interface that both systems' code implements. Then the commands and the macOS side are the developers', the Windows side is the Windows developer's.

Done means, on each system:
1. npm test passes.
2. A note with quotes and accented letters in it is added, listed and copied, and the clipboard gives back the same text.
3. A number that does not exist gives a clear message, and an exit code other than 0.

Ask me to approve the plan. At the goal's final review a tester on each system tries these three. Close the goal with a report that says what was checked and tried on each.
