Add tags to the notes in this project, as a module of its own in src/tags/**, with its tests in test/tags/**. Node.js, no dependencies.

1. addTag(note, tag) and removeTag(note, tag) return a new note. A tag is lower case letters, digits and -, at most 32 characters; anything else throws an Error that says so.
2. tagsOf(notes) lists every tag with how many notes have it, the most used first, equal ones by name.
3. withTag(notes, tag) gives the notes that have it, in their order.

A note is a plain object with an id, a text and, once it has any, tags: an array of strings without doubles. The rest of a note is left as it is.

If the project is new, the first task sets it up: package.json with "type": "module" and "test": "node --test". Then small tasks for the developers (kind "developer"), each naming npm test as its check, and src/tags/README.md, which says how other code uses the module.

Ask me to approve the plan. Close the goal with a short report: what the module offers, what was tested, and any decision you made without me.
