Move this project from JavaScript to TypeScript, folder by folder, without changing what it does.

Goal 1: docs/migration/map.md (the parts, who uses whom, what is loaded only at run time, what no test covers), tests that record what its public interface does today, then docs/migration/plan.md with the slices and their order. Ask me to approve it.

Goal 2, the first slice: the build understands both languages at once, and one small folder is moved all the way: its types, its tests, the package as others install it.

Then one folder at a time, a goal for every few of them:
1. "strict" is on from the start. No any without a comment that says why, and no @ts-ignore.
2. The code goes on doing what it does. A fault the types reveal is a task of its own, and a question to me when its repair would be noticed.
3. The package exports what it did, in the ways it did, until I say otherwise.
4. The tests that record the old behaviour pass unchanged.
5. After every slice the project builds, its tests pass, and it could be released.

The old settings (Babel, the lint rules for JavaScript) go last, in a task of their own.

Close each goal with a report: which folders have moved, which are left, the faults the types found, and what you need from me.
