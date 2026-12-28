Make a small daily puzzle for the browser, called Seven. Everybody gets the same puzzle on the same day, and a new one at midnight.

The idea: a row of six numbers and one target number. Tap numbers and + - x to reach the target; each number may be used once. It should take somebody between one and five minutes.

Keep the research short: how the daily puzzles people share work (what makes them come back, what annoys them), at most one page with sources. Then docs/concept.md, and ask me before you build.

What it must do:
1. The day alone decides the puzzle: the same on every device, without a server. Every puzzle has at least one solution, with a test that proves it for the next 3,650 days.
2. Steps can be undone one at a time. A wrong step is never punished.
3. A finished puzzle shows the way I took and how many steps the shortest has, and a text to share that gives nothing away.
4. It works on a phone with a thumb, on a computer with the keyboard alone, and with a screen reader. Colour never carries a meaning alone.
5. It remembers the days I played on this device, and nothing leaves the device.
6. Plain HTML, CSS and JavaScript, no framework; npm test with node:test.

Close the goal with a report: how to open it, three days' puzzles with their solutions, and what you left out.
