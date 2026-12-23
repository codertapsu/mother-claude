Bring two mini-apps into the shell in this repository: Pay and Ride. Each has a repository of its own and a team of its own.

The shell is a web page without a build step: index.html shows a tile for every mini-app and opens it. Pay belongs at apps/pay and Ride at apps/ride. Neither folder is in this repository: Mother Claude puts the version you accepted there when it runs the checks on the whole.

This team, first and merged before the mini-apps start:
1. contracts/mini-app.md: what a mini-app offers, a manifest.json with its id, title, version and entry page, and the message it sends when it is done.
2. The page that reads apps.json (the ids it shows) and each one's manifest.
3. test/whole.test.js: every folder under apps/ keeps the contract, and its entry page is there. Without any mini-app it passes as well. It runs with node --test, from package.json with its package-lock.json.

The Pay team: a page that takes an amount and a note, checks both, and sends the done message with a receipt number.
The Ride team: a page that takes two places, shows a made-up fare, and sends the done message with it.
Each finishes in its own repository, with its own tests.

Done means:
1. npm test passes here with both mini-apps in place.
2. A person opens the page, uses Pay and Ride, and comes back to the tiles.

Ask me to approve the plan. Close the goal with a report on the application, and the version of each mini-app it was checked with.
