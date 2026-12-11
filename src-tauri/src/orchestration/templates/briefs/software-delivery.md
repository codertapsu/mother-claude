Add saved filters to the orders page.

Today the orders page (the list with its status, date and customer filters) forgets the filters on every visit. Users want to save a combination under a name and apply it again later in one click.

What to build:
1. API: GET, POST and DELETE /api/saved-filters, for the signed-in user only. A saved filter has a name (1–40 characters, unique per user) and the filter values exactly as the orders page sends them today. At most 20 per user: the 21st is a 422 with a clear message, and so is a duplicate name.
2. Storage: a new table with its migration. Deleting a user deletes their saved filters.
3. Interface: on the orders page, a "Save filters" button beside the filters that asks for a name, and a "Saved" menu that applies one in a click and deletes one after a confirmation. Usable with the keyboard and a screen reader.
4. Tests: API tests for each route, the limit and the duplicate name; a component test for saving and applying a filter; everything that passes today still passes with npm test.

Before you plan, have the scout find where the orders page builds its query and how the API checks who is signed in, so that each task names the real files. Split the work so that the backend task lands first and the frontend task depends on it.

Don't change the orders query itself, the sign-in or the design system's components.

Ask me to approve the plan. When the final review approves the goal, close it with a short report: what changed, how to try it, and anything you decided without me.
