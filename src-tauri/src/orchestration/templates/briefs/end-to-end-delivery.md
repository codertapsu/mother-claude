Add three functions to src/calc.js, each with tests in test/calc.test.js:
1. mul(a, b): the product of two numbers.
2. pow(x, n): x to the power n for a non-negative integer n, built on mul; pow(x, 0) is 1. A negative or non-integer n throws a RangeError.
3. sumOfSquares(list): the sum of pow(v, 2) over a list of numbers; 0 for an empty list.

The project is new. The first task also sets it up: package.json with "type": "module" and "scripts": {"test": "node --test"}, src/calc.js exporting the functions, and the tests written with node:test and node:assert/strict. No dependencies.

Write a short spec first, in specs/calc.md: each function's signature, what it returns and its edge cases. Then one task per function for the implementers (kind "implementer"), each depending on the one before and naming npm test as its check.

Ask me to approve the plan.

Each finished task goes through the gate (npm test, which Mother Claude runs in the implementer's worktree), then to the reviewer, who reads its diff against the spec. Once every task is accepted and the final review approves the goal, merge the team's branch into main as the finish step says, and close the goal with a short report: the functions, their tests, and any decision you made without me.
