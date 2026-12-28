Look for security holes in this web application before it goes online, and repair the ones I choose.

People sign in, see their own orders and upload pictures; a few of us are administrators. What must never happen: somebody sees another person's orders, makes themselves an administrator, or gets at the database or the keys.

Goal 1: security/scope.md with what there is to protect, who may do what, every place where something comes in, and what you will not look at. Ask me to approve it.

Goal 2, look, one area at a time:
- who may see and change what: every route, tried in a test with somebody else's number in it;
- what comes in: forms, uploads, addresses, headers;
- sign-in, sessions, forgotten passwords;
- secrets in the code, in its history and in its settings;
- the packages;
- what an error and a log give away.
Then security/report.md: each finding with what somebody could do, how easily, and the smallest repair, the worst first. Ask me which ones to repair.

Goal 3: repair those, each with a test that shows the hole first.

Only this code, on this computer: nothing is tried on the running site or on anybody else's service. Of a secret you find, tell me where it is, not what it is.

Close it with a report: what was looked at and how, what was found and repaired, what stays and why, the settings the server needs, and what a person from outside should try before we go online.
