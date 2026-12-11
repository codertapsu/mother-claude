Add a health check to the print service on the other computer, and show its state in the app here.

The print service is the project in the folder "On another computer": it runs on that computer only. The app is this project.

1. The contract first, in docs/print-service-health.md here: GET /health answers 200 with {"ok": true, "printer": "<name>", "queue": <jobs waiting>}, or 503 with the same shape and "ok": false when the printer is offline.
2. The worker there: the /health route in the print service, with a test for each answer. Commit it there and give its branch and commit in the report.
3. The builder here, once that task is accepted: a status dot in the app's header that asks /health every 30 seconds — green, amber when more than 10 jobs wait, red on a 503 or no answer — with a tooltip that says why, and tests against a mocked answer.
4. "Check on another computer": the app's tests on that computer too.

Ask me to approve the plan. Close the goal with a report per computer: what changed there, and how to try it.
