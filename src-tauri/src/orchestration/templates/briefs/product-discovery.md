Find out whether a small booking page for a tennis club is worth building, and build it if it is.

The club has two courts, about 80 members and one volunteer who keeps the list. Today members write into a group chat, the volunteer copies it onto a sheet at the court, and twice a month two pairs stand there at the same hour. The club can spend about 10 euros a month.

Work in goals, each with its plan for me to approve.

Goal 1, is it worth building?
- research/market/: what clubs of this size use (booking products, shared calendars, paper), what each costs, and what its users complain about. With sources.
- research/users/: what members and volunteers write about booking a court: what goes wrong, and what they do about it. And interviews.md: at most ten questions for three members and the volunteer, and which decision each answer changes.
- docs/problem.md: the problem, the four risks, and your recommendation: build it, use something that exists (which, and how to set it up), or leave it.
Then ask me. If something that exists does it for 10 euros, that is a good result.

Goal 2, only if I say go: the smallest version worth using, in docs/spec.md, with its screens in design/. What nobody is sure of is tried first: can a member book without an account, and nobody else in their name?

Goal 3, build it:
1. On a phone one sees both courts for the next 14 days, books a free hour and gives it back.
2. Never two bookings for one hour, also when two people press in the same second: with a test.
3. The volunteer blocks hours and sees who booked.
4. It keeps a member's name and nothing else, and forgets it after 30 days.
5. One small server that keeps its data in a file, nothing else to run. npm test passes, and the README says how to start it.

Close it with a report: what each requirement does now, what is still only assumed, and what to look at in the first month.
