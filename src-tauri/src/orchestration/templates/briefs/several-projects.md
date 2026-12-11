Let customers add a delivery note to an order ("leave it at the back door"), from the app to the API.

This team's folders:
- the app (this project): the checkout's address step and the order summary;
- the API (its own project): the orders service;
- the library both use, if this team has one: the Order type and its validation.

What to build:
1. The contract first, in docs/contracts/delivery-note.md here: an optional deliveryNote on an order, plain text, trimmed, at most 200 characters; empty means none. What the API answers for a note that is too long, word for word.
2. Library: deliveryNote on the Order type and in its validation, with tests. Bump its version as the library does today; publish nothing, but say what you would publish.
3. API: accept, validate (the same rules; a 400 that names the field), store (with a migration) and return deliveryNote, with a test for each case.
4. App: a "Delivery note" field with a character counter on the address step, shown again on the order summary, with tests.

Order: the library, then the API, then the app, each task depending on the one before. While we work, the API and the app use the library from its folder, not a published version.

Ask me to approve the plan. When the final review approves the goal, close it with a report per project: the files changed and the commands to try it.
