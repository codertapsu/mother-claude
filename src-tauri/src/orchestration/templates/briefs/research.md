Research question: for a small team (three developers, one Node.js web app with a PostgreSQL database, about 50,000 requests a day), which is the better place to run it for the next two years — a platform as a service (Render or Fly.io), a managed container service (Google Cloud Run or AWS App Runner), or one virtual server we manage ourselves (Hetzner or DigitalOcean)?

For each option I need to know:
1. The monthly cost at today's traffic and at five times as much, the database and its backups included: show the arithmetic, and the price pages you used with the date you read them.
2. What we would still run ourselves: deploys, TLS certificates, backups, monitoring, operating system updates.
3. How a deploy and a rollback work, and how long each takes.
4. The limits that would hurt us: cold starts, connection limits, regions, the cost of outbound traffic.
5. How hard it would be to leave: what is proprietary.

Use the official documentation and price pages first; use a blog post only for experience, and say so. Every number in the report needs its source and the date it was read; when two sources disagree, give both.

The report (reports/hosting-comparison.md): the answer in one paragraph first, then a table comparing the options on the five points, a section per option, and what is still uncertain. At most 2,500 words.

Ask me to approve the plan of questions before the research starts. The fact-checker checks every number and claim against its source before you accept the report.
