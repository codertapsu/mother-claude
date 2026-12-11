Build csv-summary, a small command-line tool in Node.js (version 20 or later, no dependencies beyond Node's own modules).

It reads a CSV file and prints, for each column, its name, its type (number, date or text) and a summary:
- numbers: count, minimum, maximum, mean and the number of empty cells;
- dates (ISO 8601): the earliest and the latest;
- text: the number of distinct values and the three most common, with their counts.

Requirements:
1. Usage: csv-summary <file.csv> [--json] [--delimiter <character>]. --json prints the same summary as JSON. A missing file or a malformed row ends with exit code 2 and one line that names the problem and the line number.
2. Quoted fields, delimiters and quotes inside quotes, and CRLF line endings are read correctly. The first row is the header.
3. A file of 100 MB is read as a stream, never whole into memory.
4. package.json with "bin": {"csv-summary": "bin/csv-summary.js"} and "scripts": {"test": "node --test"}.
5. Tests with node:test for the parser, each type's summary, both output formats and every error.

Write the spec first, in specs/csv-summary.md: the modules (parser, column types, summaries, output), each function's signature, and every error message word for word. Then one task per module for the implementers (kind "implementer"), each with the files it touches, what it depends on, and npm test as its check. The output task depends on the others.

Ask me to approve the plan. Accept a task only against the spec. When the final review approves the goal, close it with a report that shows the tool's output on one of the sample files the tests use.
