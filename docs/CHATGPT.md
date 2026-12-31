# ChatGPT beside Claude

Mother Claude can use the ChatGPT on this computer next to Claude Code. It
speaks to **Codex**, the program behind the ChatGPT app, through its
*app-server*: the interface OpenAI documents for a local application
([app-server](https://learn.chatgpt.com/docs/app-server.md)). The plan it
follows, with what was tried first, is [PLAN-CHATGPT.md](PLAN-CHATGPT.md).

Everything that knows Codex's protocol is in `src-tauri/src/chatgpt/`, as
everything that knows Claude Code's files is in `src-tauri/src/claude/`.

## What it uses

- **The person's own ChatGPT**: their sign-in, their plan, their Codex
  settings, skills and instructions (`~/.codex`, or `CODEX_HOME` when they
  set it). There is nothing to pay for or set up besides the ChatGPT app.
- **Never an API key.** Codex is started with `--forced-login-method
  chatgpt`, so a key saved in it does not count, and without
  `OPENAI_API_KEY`, `CODEX_API_KEY` or `CODEX_ACCESS_TOKEN` in its
  environment; the Anthropic tokens and Mother Claude's own are left out too.
- **The person's own computers only.** A paired computer they let drive this
  one's sessions uses its ChatGPT too ("From your other computers"). ChatGPT
  is never reachable through an API server,
  the Claude API or `mother-claude-server`: OpenAI permits this sign-in for a
  local application and "has never" permitted it "for commercial or hosted
  services". A server without a desktop never looks for Codex, and a
  conversation of an API server gets nothing from ChatGPT through Mother
  Claude's tools either (`not_supported`).
- Mother Claude never reads Codex's sign-in file and never writes into its
  folder.

What ChatGPT reads goes to OpenAI, as in the ChatGPT app.

## Turning it on

*Accounts* shows whether ChatGPT is on this computer and has **Use ChatGPT**
(the desktop only). Until then nothing of Codex runs. The setting is
`<app data dir>/chatgpt.json` (0600).

Codex is looked for in the ChatGPT app
(`/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex`, also
under `~/Applications`), then as the `codex` command: on the `PATH` and where
Codex's own installer puts it (`~/.local/bin`; on Windows
`%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`). The newest wins, and it has to be
0.180.0 or newer. `MOTHER_CLAUDE_CODEX=/path/to/codex` names one instead, and
then only that one is looked at.

On Windows the ChatGPT app keeps its Codex inside the app's package, which
other programs cannot count on starting: install the Codex command there. This
has not been tried on a PC with ChatGPT yet.

## The process

One `codex app-server` for the whole computer, JSON lines over its own pipe
(`chatgpt/rpc.rs`). The first thing that needs it starts it (about 0.2 s), and
it ends when nothing has needed it for 90 seconds, when ChatGPT is turned off
or with Mother Claude. Codex lets **one process write a conversation**: ours
lets go of one nobody uses (`thread/unsubscribe`, with
`thread_unload_delay_secs=2` on our start line so it is free a moment later),
and the ChatGPT app can go on with it.

- An answer that does not come in time, a refusal and a Codex that ended are
  three different errors, the last two in Codex's own words.
- What Mother Claude does not know (a newer Codex says more) is passed over; a
  question it does not know is refused, so Codex never waits for it.
- Nothing Codex says is logged: it carries conversations.
- Whoever asked may go away (a page closed while it loaded): what was begun is
  finished all the same, so no message is cut off in the pipe, no history
  stays half read and no Codex is left that nobody looks after.
- One Codex may still be ending while the next runs. What it tells, asks and
  leaves behind counts for its own conversations only.

## The account

*Accounts* and *Accounts › Usage* show who is signed in, the plan and its
windows (5 hours, weekly, and a model's own when it has one), read through
Codex when somebody looks and what is known is older than a minute, and kept
current by running conversations. The ChatGPT app uses the same plan. **Used up**
(`usedUp`) is one of the plan's own two windows at its end, until it resets: a
window of one model's keeps nothing else waiting. A turn OpenAI refuses for the
plan's sake says it too, at once: the windows are a little behind and may still read
99 %. It holds until the fullest window opens again, or for a quarter of an hour when
none is nearly full, and ends with the next turn that runs. What happens then:
[When its plan is used up](#when-its-plan-is-used-up).

**Signing in** is Codex's own: it opens OpenAI's page in the default browser
and waits for it on this computer. Mother Claude opens only an `https` link to
`openai.com` or `chatgpt.com` (or a subdomain) and ends a sign-in nobody
finishes after 10 minutes. There is no *Sign out*: it would sign the ChatGPT
app out too.

| Route | Who | Does |
|---|---|---|
| `GET /api/chatgpt` | anyone signed in | whether it is there and turned on, the account, the plan's windows, `usedUp` and `usedUpUntil`, `error` |
| `PUT /api/chatgpt {enabled?, folder?, fallback?}` | the desktop | turn it on or off (`409 chatgpt_unavailable` with why); where conversations about no project work; `{on, model, effort?, permissionMode}`: how Claude goes on once the plan is used up |
| `POST /api/chatgpt/refresh` | anyone signed in | look for Codex and read the account now |
| `POST /api/chatgpt/sign-in` · `DELETE` | the desktop | start or stop signing in |
| `POST /api/chatgpt/sign-in/open {browser}` | the desktop | open the page again |

`state` is `missing`, `tooOld`, `broken`, `off`, `checking`, `signedOut`,
`ready` or `failed`. A change goes to every client as `{t:"chatgpt",
what:"status"}`. The changes are audited (`chatgpt.enabled`,
`chatgpt.sign_in`, …), without the account's email.

## Conversations

A ChatGPT conversation is a session like the others: the same list, page,
cards and phone, `assistant: "chatgpt"` and `surface: "chatgpt"` in its
summary (both absent, and nothing else different, for Claude's). It runs
through the session routes, which send what is about one to
`chatgpt::threads` (`Route::ChatGpt`).

**What is kept where.** The conversation is Codex's (`~/.codex`), so it is in
the ChatGPT app too. Mother Claude keeps which ones are its own, with their
folder, name, model, effort and access, in `<app data dir>/chatgpt.json`
(0600) — and, for the list, the beginning of the first and the last message
and of the last answer (240 characters each, as its index keeps of Claude's).
It reads what was said from Codex when somebody looks (`thread/items/list`,
`chatgpt/transcript.rs`), never from its files.

**Sending** (`chatgpt/threads.rs`). A message starts a turn; one sent while a
turn runs goes into that turn at once (`turn/steer`), shows as waiting until
Codex says it took it, and starts the next turn if an interrupt left it
behind. *Send now* is that interrupt. A turn that takes no message (it
summarizes earlier ones) gets it afterwards, and it can be taken back until
then. Nothing is lost and nothing is sent twice. A message two turns began
with and did not take (a hook of the person's refuses it) stays in the queue,
with a line that says so, until somebody sends it or takes it back.

Writing to a conversation that asks nobody needs the dangerous right. That is
looked at when the message goes in, not only when it is sent: one that waited
is withdrawn when *Full access* is chosen meanwhile, and the desktop is told.

**What it may do** is Codex's own sandbox:

| Access | Codex's sandbox | Beyond it |
|---|---|---|
| `read` | read only | it asks |
| `folder` (the default) | writes in its folder and the temporary ones, no network | it asks |
| `full` | none | it never asks: the dangerous right to choose, and shown and treated as a session without permission prompts everywhere |

Model, effort and access can be changed at any time and hold from the next
turn. The one that runs keeps the access it began with: while that is `full`,
the conversation counts as one that asks nobody, whatever was chosen since.
For each conversation Mother Claude also tells Codex:

- the **person** answers its questions (`approvalsReviewer: user`), never
  Codex's own automatic reviewer;
- the ChatGPT app's own **browser and computer control stay off**;
- its folder is **not trusted**: Codex would otherwise mark it trusted for
  good as soon as a conversation that may write starts there, and load that
  project's own settings and hooks from then on. The person's Codex settings
  stay as they are.

**Its questions are cards** (`chatgpt/approvals.rs`, `source: "chatgpt"`): a
command, a change of files with every file's diff, a site, more access for one
answer, a question of its own, an app's tool. The card names the command or
the files, never only the reason ChatGPT gives:

- a command says the folder it runs in when that is not the conversation's,
  and what it may do besides (`additionalPermissions`);
- a moved file is a change at both ends, and lines that are not shown are
  counted;
- more access is named in words (`read`, `write`, what is left out, the
  network). What this build has no words for is not given, and a command that
  brings such a thing is refused.

The rules about dangerous actions and the saved permissions apply as to
Claude's, with four differences: a permission for files covers a change of
several only when it covers **each** of them; a permission for a project covers
a command that runs in that project, wherever the conversation is; a site its
commands want to reach is a permission of its own (`Network`), not the one for
reading web pages; and an ask for **more access** is always asked, dangerous
when a folder it names holds a sensitive place. A question nobody answers, or
that this build does not know, is refused.

**Agents** a conversation starts work in threads of their own, which show
nowhere. What one asks is a card of its conversation (*Asked by a subagent*),
and waits on after the conversation's own turn. *Close it here* stops them too.

**Pictures** (`chatgpt/images.rs`) come from Codex's image tool, on the plan.
Each is served from the file Codex names (only inside its own folder of
pictures) or from the conversation itself, only PNG, JPEG, GIF or WebP by its
first bytes. *Save to the project* writes it into `pictures/` of the
conversation's folder, never through a link and never over a file. Only what
that tool made counts as a picture it made: one the person sent, or a screenshot
it took of a page, is neither handed to whoever asked nor saved by `image_save`.

**Letting go.** Mother Claude lets go of a conversation 10 minutes after its
last turn, or at once with *Close it here*. After a day without a message it
leaves the running ones. While another program has it open, it can be read
here, and writing answers `409 chatgpt_open_elsewhere`: *Go on in a copy*.

**From the ChatGPT app.** *New session* › *Go on with a conversation from the
ChatGPT app…* lists the app's own, asked for each time, never kept. One
brought in stays the same conversation in both.

What there is only for Claude's sessions answers so (`409`): permission mode,
ultracode, thinking, a pause, another account, moving or copying it to another
computer. The usage guard, backups and the deleting of data leave these
conversations alone; Claude's plan is not theirs.

| Route | Who | Does |
|---|---|---|
| `POST /api/sessions {assistant: "chatgpt", cwd, prompt?, images?, model?, effort?, access?}` | as for Claude's | start one, in a folder the same rules allow |
| `GET /api/chatgpt/models` | anyone signed in | the models of this plan, with their efforts: what every form that chooses one offers, by id |
| `POST /api/sessions/{id}/access {access}` | anyone signed in (`full`: the dangerous right) | what it may do |
| `POST /api/sessions/{id}/continue {fork: true}` | as for Claude's | go on in a copy |
| `POST /api/sessions/{id}/rm` | anyone signed in | out of the list here; ChatGPT keeps it |
| `GET /api/sessions/{id}/pictures/{turn}/{item}/{n}` · `POST …/save {folder?, name?}` | anyone signed in | a picture; into the project |
| `GET /api/chatgpt/conversations?q=&after=` | anyone signed in, never another computer | the ChatGPT app's own |
| `POST /api/chatgpt/conversations/{id}/bring {access?, folder?}` | the same | go on with one here (`409 folder_elsewhere` when its folder is not here) |

A paired computer sees and drives them as it does Claude's sessions (`view`,
`control`), and may start one where the other computer gives it `control`.

## Claude and ChatGPT together

**ChatGPT's tools.** Each conversation gets Mother Claude's own MCP server
([MCP.md](MCP.md)) when Codex opens it, while *Settings › Claude Code tools* is
on: the server `mother_claude` in that conversation's settings, on this
computer's loopback port, with a secret of its own (`chatgpt/tools.rs`,
`mcg_…`). The secret is kept in memory only and is in none of Codex's files. It
opens `/mcp` and nothing else, as that conversation, and only on a connection
our Codex or what it runs holds: another process that has it is nobody. It ends
with the conversation, when ChatGPT is turned off, and with Mother Claude.

| ChatGPT has | It does not have |
|---|---|
| `session_list`, `session_read`, `session_send`, `session_ask`, `session_start` | `machine_*` (the person's other computers) |
| `browser_*`: the person's browser, through the extension; `page_read`: a public page without it ([BROWSER.md](BROWSER.md#13-public-pages-without-your-browser)), asked on a card unless the conversation may do everything or a permission for web pages covers it | `task_*`, `team_*`, but a worker's ones while it is a role of a team |
| `image_save`: a picture it made, as a file; `image_show`: a picture file, however large | `image_create`: it draws itself |
| `mc_ping`, `mc_session` | |

What the tools are for is said in the conversation's instructions, after the
person's own (`developer_instructions` in Codex's settings stay). Codex asks for
their list once, as the conversation opens (verified on 0.180.0-alpha.5): what a
conversation may call later is looked at with each call.

**Sessions of both kinds** find, read, message, ask and start each other
([MCP.md](MCP.md) "Sessions working together"). `session_start {assistant:
"chatgpt"}` starts a conversation that works in its folder (never with full
access). Without a computer it starts where ChatGPT is; without a
folder or project, in the calling session's own project there, else in the
folder for conversations about none. A folder named without a computer is one of
this computer's: another one starts in the same project there (by the named
folders of *Computers*), or it is refused before anybody is asked
(`folder_not_there`). `session_ask` waits for the turn that took
the question to end, as for an owned session's, and answers with the files of
the pictures it made (`pictures`).

**What crosses is asked** (`Card::crosses`, `Rule::crossing`). Between Claude
and ChatGPT words leave for the other one's company: what a Claude session is
called or said for OpenAI, what ChatGPT said for Anthropic. The card says which,
and a permission for *talking to other sessions* covers it only when it says so:
saved from such a card, or in *Settings › Sessions working together* › *Also
between Claude and ChatGPT*. That is also why ChatGPT asks before it sees which
sessions there are, and gets their names, never their folders. Nor does an
error name to it a session, a project, a computer or a folder it did not name
itself.

**Pictures for Claude** (`image_create {prompt, references?, folder?, name?, size?}`,
`chatgpt/draw.rs`, `mcp/sessions/picture.rs`): ChatGPT makes one picture in a
conversation that is kept nowhere, with Codex's read-only sandbox, none of its
tools that run a command or look at a file (`shell_tool`, `unified_exec`,
`view_image`) and none of the person's servers, plugins or apps — so that a
description, whoever wrote it, cannot have it read this computer's files. Mother
Claude saves it into the calling session's folder (`pictures/` unless asked
otherwise), never over a file and never outside. References are files the
session could upload to a page: its own project's, never one that usually holds
secrets, and pictures by their first bytes. A role of a team saves only where
its role may write. The tool is listed only while ChatGPT is turned on here or
can be used on another computer ("From your other computers"). Codex keeps the
picture in its own folder too. A picture nobody waits for any more is stopped.

**Its own pictures as files** (`image_save {name?, folder?, which?, replace?, size?}`,
`mcp/sessions/picture.rs`). A picture ChatGPT makes is in its conversation and in
Codex's folder; this puts it into the conversation's folder, for the project or
for another session: the newest unless `which` says another, never over a file
unless `replace` does. It is a change of a file like any other: a conversation
that works in its folder saves without asking, one that only reads there asks on
a card, and a team's guard answers for a role — each about the very name it is
saved under, a free one when the one asked for is taken.

**A picture file, however large** (`image_show {file, part?}`, `chatgpt/show.rs`).
Codex's own viewer hands on the whole file, and Codex drops what is more than one
answer of its may hold (*output limit reached*, 0.180.0-alpha.5): of a large picture
nothing arrives. This shows it a smaller copy — a JPEG, 1280 pixels on its longer
side and 220 KB at most — and says how large the picture is; `part` shows a part of
it in its own pixels, to read small print. PNG, JPEG and WebP, up to 64 MB, only
from the conversation's own folder (links resolved; never a file that usually holds
secrets). It could open the file itself, so nobody is asked.

**At an exact size** (`size` of either, such as `1200x630`; `chatgpt/fit.rs`).
ChatGPT chooses a size near the one it is asked for, and a post, a cover or a
page takes exactly one. The picture (a PNG, its sides up to 4096) is scaled, its
proportions kept, until it covers that size, and what stands over is cut off,
half on each side; the answer says from what size it was made, how much it was
scaled and what was cut off. `image_create` also asks ChatGPT for those
proportions, so that little is. A file written anew no longer carries what
ChatGPT signs its pictures with (Content Credentials), so it says itself that it
was made by AI (the IPTC's `trainedAlgorithmicMedia`, as XMP). One that has the
size already stays as it is.

**In a team** ([TEAMS.md](TEAMS.md#who-runs-a-role)) ChatGPT can run any role but
the lead: its conversation changes only its role's own files, and has a worker's
tools on the team's board. A template may leave a role to ChatGPT where a computer
has it and to Claude otherwise. A team may also ask sessions the user already has,
without a card for each question ([Sessions a team may
ask](TEAMS.md#sessions-a-team-may-ask)): the start says when their answers reach
ChatGPT.

**The browser** ([BROWSER.md](BROWSER.md)) is one for both: the same site modes,
approvals and Stop, a tab group of the conversation's own (*ChatGPT · its name*),
and the side panel connects it like any session. A site that may be read may be
read by ChatGPT too, and what it reads there goes to OpenAI; the Browser page
says so while ChatGPT is turned on.

## When its plan is used up

Claude goes on (`chatgpt/fallback.rs`), unless you turn that off: *Accounts* ›
*ChatGPT* › *When its plan is used up, Claude goes on*, with the model, the effort and
the permission mode it goes on with. As it comes: the newest Opus, effort *Max*,
*Bypass permissions*. The setting is this computer's and the desktop's to change
(`chatgpt.json`, `fallback`; `effort: null` is the model's own).

**When that is** (`chatgpt/account.rs`): one of the plan's windows is full, or OpenAI
refused a turn for it, which it does while its windows still say 99 %. A refusal holds
until the window opens again that was as good as full then. Was none, it holds for 15
minutes, and twice as long each time it is refused again after that (several turns that
are refused at the same time are one refusal). It ends sooner once a turn that began after
it ran to its end, or OpenAI says itself that the plan may be used again, which is asked
every ten minutes while somebody goes by it (after a second refusal in a row that is
believed only once the refusal has held). A restart changes nothing of it. A single
model's own limit is that model's alone.

**A conversation** goes on in a Claude session of its own, in the same folder, with
*(Claude)* behind its name. That one is told what was said, as Codex has it (its beginning
and its end, 60,000 characters at most, with a line for each thing ChatGPT did), and then,
whole and with its pictures, what ChatGPT was asked and has not answered: the message
OpenAI refused, and what waited behind it. The conversation stays ChatGPT's and says where
it went on (`wentOn`), with a link.

* **While the plan is used up**, whatever is said to it goes to that session — from the
  page, a phone, another session or a scheduled prompt, also when it was closed here —,
  and the answer names the session (`session`). (A turn of ChatGPT's that still runs takes
  what is said until it ends.) That session's rules hold then: nobody without the
  dangerous right writes to one without permission prompts, and what they had asked
  ChatGPT waits without holding anybody else up; another session asks as it asks before it
  writes to that one; a pause of it holds a scheduled prompt, and ends by what a person
  writes, not by what OpenAI refused; and a browser's side panel does not write to it.
* **Once there is room again** it is ChatGPT's as before, which has not heard what Claude
  did meanwhile: go on in the one that has what you need. Refused before it has said or
  done anything again, it goes on in the same Claude session; after that, or when it went
  on in the ChatGPT app, in a new one, which hears what was said since. So it does when
  that session was deleted, is on another computer by now or is open in another app that
  takes no message. One that still works in a process from before Mother Claude restarted
  is waited for.
* **A conversation somebody starts then** goes the same way with its first message, and
  the page says so before.

**A role of a team** is Claude's until there is room again, and ChatGPT's then:
[TEAMS.md](TEAMS.md#when-chatgpts-plan-is-used-up).

* **Pictures wait.** What only ChatGPT can do is not made up for: Claude is told so, and
  `image_create` says until when there is none.
* **What it may do.** A mode without permission prompts holds where everybody whose
  messages go along may choose one; else — a device without that right, a script, another
  session, the browser's side panel — Claude goes on with *Accept edits*. One in which
  ChatGPT only reads goes on with *Ask*: Claude asks before each change, too.
* **Where.** Claude Code runs what a folder's own settings say, which ChatGPT never did.
  So it goes on only in a folder Claude Code trusts, or in the one for conversations about
  no project as long as there is no `.claude` folder and no `.mcp.json` in it. Elsewhere the
  conversation says why it does not: what was asked goes along as soon as it can, with the
  next thing you write (after a restart of Mother Claude, as a part of what was said).
* **What was said goes to Anthropic** then, as what a Claude session says to ChatGPT
  goes to OpenAI.

Each time the plan runs out on a conversation is an audit line (`chatgpt.fallback`: both
sessions and the mode, no text) and a notice on this computer.

## From your other computers

A computer without ChatGPT uses the one of a paired computer
(`chatgpt/elsewhere.rs`). That computer decides: it takes the **Drive**
permission it gives the other one ([MACHINES.md](MACHINES.md)), which starting
a conversation there takes too. The plan used is the one signed in there.

**Which one** (`elsewhere::find`): the computer somebody names; else this one's
own, when it is ready; else the paired computer whose ChatGPT is ready and whose
plan has the most left; else this one's own that has not said yet whether it is.
One that is turned on here but too old, signed out or not answering stands in
nobody's way. Never one that is off, signed out, used up or not allowed: the card
says which it is, and when there is none, the answer says what each of them
lacks. What is known of another computer's ChatGPT is what it says it
has ([MACHINES.md](MACHINES.md#what-each-computer-has)): asking starts nothing
there.

**A picture** (`image_create`) is drawn there as it would be here, in a
conversation kept nowhere, and comes back as bytes: it is saved into the calling
session's folder on this computer (`POST /peer/chatgpt/picture {prompt,
references}`, the capability `chatgptShared`, 30 MB at most). There it leaves an
audit line with the asking computer's name (`chatgpt.picture`, the description
only as its SHA-256), also when nobody waited for it to the end; nothing is
written into a folder there but Codex's own.

**The pictures of an answer.** What a conversation there made for `session_ask`
or a `session_start` that waited is fetched too: into Mother Claude's data folder
here (`pictures/<computer>/<conversation>/`, kept a week, and no longer than the
pairing), as a local answer names files in Codex's folder. Whoever asked copies
what it keeps into its project: reading them there is asked about no more than
any file.

**On the screens.** *New session* offers ChatGPT when any of the computers has it
and picks that computer until the person picks one; *Accounts* names the computer
whose ChatGPT is used and how full its plan is.

## Without a project

A conversation about none of the projects works in a folder of its own, the same
for all of them (`chatgpt/home.rs`): `~/Mother Claude`, or the one the desktop
chose on *Accounts* (`PUT /api/chatgpt {folder}`, kept in `chatgpt.json`; an empty
one is the first again). It is made when the first conversation starts, never
inside a config directory or Mother Claude's data folder, and nothing of ours
removes anything from it. `POST /api/sessions {assistant: "chatgpt"}` without a
`cwd` starts there, for whoever may start one, while ChatGPT is turned on:
Claude Code's trust is not asked for, as the folder is the desktop's choice and
not the caller's.

**ChatGPT in the menu** (`#/chatgpt`, shown while one of the computers uses it)
starts one with its first message; the conversations there are, on every
computer, are below. **Work with ChatGPT on this…** in a Claude session's ⋮ menu
opens *New session* with that session named (`?about=<session>&on=<computer>`):
the first message then tells ChatGPT which session to ask with `session_ask`,
which is asked about on a card as ever.

## Tests

No test starts the real Codex: it is looked for only once `lib.rs` called
`chatgpt.enable_for_real()`, and the tests name `tests/fixtures/fake-codex.py`
(`chatgpt.use_program`), which plays the app-server. Its messages follow the
schema the real one writes (`codex app-server generate-json-schema
--experimental --out <dir>`).

One test is for the real one and runs only when asked for, after an update of
the ChatGPT app or of what we say to it. It takes a few short turns of the
lightest model and one picture of the plan, and deletes its conversations:

```bash
cargo test --manifest-path src-tauri/Cargo.toml --test chatgpt -- --ignored --nocapture
```
