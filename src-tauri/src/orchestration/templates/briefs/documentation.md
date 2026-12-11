Write the reference documentation of this project's HTTP API, for the developers who call it.

Today the routes are described only in code comments. I want docs/api/ with:
1. docs/api/README.md: how to authenticate, the base URL, errors (their JSON shape and their codes), pagination and rate limits, as the code does them today.
2. A page per resource (docs/api/<resource>.md): each route's method and path, what it does, its parameters and body with their types and limits, an example request with curl and its response, and the errors it can return.
3. docs/api/CHANGELOG.md, starting at the version in package.json.

The librarian first lists every route the code defines (file and line), what the code says about it, and what is already documented elsewhere (the README, comments, tests). The writer then writes the pages from that list and the code, never from guesses: where the code is unclear, ask me.

Every example must be one the tests or the code show to work; take values from the tests where you can. Plain language and short sentences.

Ask me to approve the plan (the resources and their pages) first.
