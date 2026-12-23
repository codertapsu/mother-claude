# ChatGPT in Mother Claude

**Status: approved on 2026-12-23, grounded in v0.22.0 (main at `7e9e0a00`), built without its
team role (M4) and its video tool (M5), and released as v0.23.0 on 2026-12-24. The
[Progress](#progress) section says what came out of each step.** This is the plan the work
followed. Where
the implementation has to depart from it, the departure and its reason are written under
[Changes to this plan](#changes-to-this-plan) in the same commit. What ships is described in
[CHATGPT.md](CHATGPT.md), which each milestone updates.

## Context

**The request.** Claude stays the one that builds your software. ChatGPT should join it in
Mother Claude for writing, images and promotion, and the two should work together. The
example: after an app's release, ChatGPT learns from the app's Claude session what is new,
writes the Facebook post, makes the pictures or a short video, and publishes through the
browser extension.

**Your answers.** Videos are made on this Mac. Posts go to the product's Page. You approve
each post. Later, on 2026-12-23: the post was an example, not a feature to build
([M3](#changes-to-this-plan)).

**What I checked** (on this Mac, in the code and in OpenAI's own documents):

| Question | Answer |
|---|---|
| Can Mother Claude talk to ChatGPT? | Yes. The ChatGPT app brings Codex 0.180, whose *app-server* is the interface OpenAI documents for "a deep integration inside your own product". I connected to it beside the open ChatGPT app, read only: 0.15 s, the plan, its two usage windows, 9 models. An earlier bridge used the same engine through Python; Rust can speak to it directly |
| Is that allowed? | For a local app on your own computer and plan, I read it so. OpenAI's words: "If you've built a local or open-source application using Codex app-server authentication, you can continue using it, though we recommend migrating to Sign in with ChatGPT", and it "has never been permitted for commercial or hosted services". The newer sign-in **cannot make images** (listed as unsupported), so it does not fit your use today |
| Images | Built in, on your ChatGPT plan, no API key. OpenAI says an image uses about 3 to 5 times as much of the plan as a normal answer |
| Videos | OpenAI ended them: the Sora models and the Videos API closed on 24 September 2026, "no one-to-one replacement". ChatGPT can still understand videos, and has a *Sound* plugin for voice and music |
| Facebook | Meta's terms, as far as I could read them, limit automated *collection of data* and do not mention assisted posting. Its official Pages interface is the sturdier way, for later |
| Does it fit our code? | Well. The session list, the transcript, approval cards, the phone, session tools and the browser tools all work on one session model, so ChatGPT can join them instead of getting a separate corner |

## What you will be able to do

1. **Talk to ChatGPT in Mother Claude**, on the Mac and the phone: new conversation, choose
   *Claude* or *ChatGPT*, a project, a model. It looks and works like any session, with a
   ChatGPT mark. Pictures appear in the conversation.
2. **Let the two work together.** In a ChatGPT conversation: *"Ask the app's session what is
   new in this release, then write a Facebook post in Vietnamese with a picture."* It asks that Claude
   session, writes, draws, and shows you the post. The other way round, any Claude session can
   ask ChatGPT for a text or a picture.
3. **Approve and publish.** A finished post comes to you as a card: exact text, pictures or
   video, the Page. You approve, change or decline it, also on the phone. Only then does a
   session publish it in your browser, and the link comes back.
4. **Run a whole campaign as a team**: the new template *Launch campaign*. Claude writes the
   facts and checks every claim, ChatGPT writes and designs, you approve each post.
5. **Short promo videos** (vertical, square or wide) from your app's real screens, ChatGPT's
   pictures and texts, and voice or music where your plan has the *Sound* plugin.

## Decisions I made that you may want to change

| # | Decision | Why | The alternative |
|---|---|---|---|
| 1 | Use the ChatGPT sign-in this Mac already has, through Codex | The only one of the two that makes images on your plan; nothing to pay or set up | OpenAI's newer *Sign in with ChatGPT*, which they recommend: texts only for now. The sign-in sits in one place in the code, so we can switch once it can do images |
| 2 | ChatGPT conversations live among your sessions | One list, one phone app, one place for approvals | A separate ChatGPT area: simpler to build, not one workflow |
| 3 | They use your normal ChatGPT/Codex data, so they also show in the ChatGPT app | One history, your skills and instructions apply | A separate profile with its own sign-in |
| 4 | Your older ChatGPT conversations are not listed; you can bring one in | Keeps the list about your work | List them all |
| 5 | ChatGPT works through our browser extension; its own browser and computer control stay off in these conversations | One set of rules for sites, approvals and Stop | Allow both |
| 6 | Never through the HTTP API servers or the Linux server | OpenAI does not permit hosted use of this sign-in | None |
| 7 | A team's lead stays Claude; ChatGPT takes the other roles | Planning and checking facts need the project's code, and leads rely on Claude Code features | A ChatGPT lead, later |
| 8 | Posting goes through Meta Business Suite in your browser | Made for Pages: choose the Page, preview, see the result | Meta's official Pages interface, later |
| 9 | One release at the end, v0.23.0, with the two Windows fixes already on main | As asked for before | One per milestone |

## The plan at a glance

| Step | You get | Commits |
|---|---|---|
| **M0** The connection | Mother Claude finds ChatGPT, shows plan and limits, signs in | 6 |
| **M1** ChatGPT conversations | Talk to it on Mac and phone, with pictures and approvals | 10 |
| **M2** Working together | Claude and ChatGPT read, ask and start each other; browser tools; pictures for Claude sessions | 7 |
| **M3** Speaking in your name | Sessions publish on the site itself, once you allow it on the browser's own card ([changed](#changes-to-this-plan)) | 2 |
| **M4** Campaign teams | ChatGPT as a role, the *Launch campaign* template | 7 |
| **M5** Promo videos | Clips from screens, pictures, text and sound | 4 |
| **M6** Finish | Review, help in English and Vietnamese, v0.23.0 | 3 |

**You can stop after any step** and have something whole:
after M2 the two already work together, after M3 they can publish.

---

## M0 — The connection

New module `src-tauri/src/chatgpt/`, the only place that knows Codex's protocol (as
`claude/` is for Claude Code). Every field is read tolerantly.

- **Finding it** (`install.rs`): `MOTHER_CLAUDE_CODEX`, then the ChatGPT app's own
  (`/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex`), then `codex` on the
  `PATH`; the newest wins. Too old or missing: the page says what to install. Where the
  Windows app keeps it is checked in this step.
- **Speaking to it** (`rpc.rs`): one `codex app-server` child per computer, JSON lines over
  its private pipe, `clientInfo.name = "mother_claude"`. Started only when something needs it,
  restarted when it ends, stopped with the app. Someone without ChatGPT gets no new process.
- **Its environment** is scrubbed as `control::SCRUBBED_ENV` does, and without
  `OPENAI_API_KEY` / `CODEX_API_KEY`: it uses your plan and never a paid key by accident.
- **Sign-in** (`account.rs`): Codex's own (`account/login/start`), its link opened by
  `claude/browser.rs` under the same rule as Claude's (`https` links to OpenAI's own sites
  only). We never read `~/.codex/auth.json` and never write into `~/.codex`. There is no
  *Sign out* button: it would sign out the ChatGPT app too.
- **Limits**: ChatGPT's 5-hour and weekly windows beside Claude's on the usage page.

**Six facts proved first, with your plan** (a few short messages, about five pictures in all
while I build). If one fails, I tell you before going on:

1. the key our tools are called with is not written into Codex's files (the code says so);
2. a picture arrives with the path it was saved at;
3. our own tools run without a second question from Codex;
4. what happens when the ChatGPT app has the same conversation open (Codex allows one writer:
   then we offer a copy);
5. whether your plan has *Sound*;
6. Business Suite accepts a text and an uploaded picture from the extension. This one stops
   before *Publish*.

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(chatgpt): find the installed Codex` | Fake installs in temp folders; versions compared with `setup::checks::older` |
| 2 | `feat(chatgpt): speak to its app-server` | `tests/fixtures/fake-codex.py`, as `fake-claude.py`; a crash, a restart, an unknown message |
| 3 | `feat(chatgpt): the account, its plan and its limits` | Signed out, signed in, a limit reached |
| 4 | `feat(chatgpt): sign in from Mother Claude` | Only OpenAI's links open; tests record the opener |
| 5 | `feat(ui): ChatGPT on the Accounts and usage pages` | Specs on the mock, phone-sized too |
| 6 | `docs(chatgpt): the plan and the connection` | `docs/PLAN-CHATGPT.md`, `docs/CHATGPT.md`, CLAUDE.md |

## M1 — ChatGPT conversations

- **One session model**: `SessionSummary.assistant` (`chatgpt`; absent for Claude, so every
  Claude answer stays as it is today). `monitor.rs` adds these conversations to the snapshot as
  it adds the HTTP API's, so the list, the phone, paired computers, pins, search and push
  messages work.
- **One way to send**: `routes::control::route_for` gets `Route::ChatGpt`. Message, interrupt,
  send now (`turn/steer`), queue, model, effort, rename, stop and continue go to `chatgpt/` for
  these ids. What ChatGPT cannot do is not offered (`caps::compute`).
- **Transcript**: Codex's items become `UiEvent`s (text, reasoning summary, commands, file
  changes, web searches, tool calls, plans, pictures), read back through the app-server and
  never by parsing its files. Live text uses the same `StreamFrame`s.
- **Approvals**: Codex's questions become `pending::raise` items (`PendingSource::ChatGpt`),
  so cards, the phone, your saved permissions and the danger rules apply.
- **Access**: *Read only*, *Work in this folder* (the default: Codex's sandbox, asks for more)
  and *Full access* (needs the dangerous right, as bypass does).
- **What Mother Claude keeps**: `<app data>/chatgpt.json` (0600): which conversations are its
  own, their folder, settings and role. The conversation itself stays with Codex.
- **Pictures**: served with the headers `data::media` uses, opened in the image viewer, saved
  into the project with one button (never over a file).

| # | Commit |
|---|---|
| 1 | `feat(chatgpt): start a conversation and follow its turns` |
| 2 | `feat(chatgpt): its items as transcript events` |
| 3 | `feat(chatgpt): approvals and questions as cards` |
| 4 | `feat(chatgpt): steer, interrupt, queue, continue and stop` |
| 5 | `feat(chatgpt): model, effort and access` |
| 6 | `feat(chatgpt): pictures in the conversation and in the project` |
| 7 | `feat(chatgpt): in the session list, on the phone and on paired computers` |
| 8 | `feat(chatgpt): bring in a conversation from the ChatGPT app` |
| 9 | `feat(ui): new conversation, marks and controls for ChatGPT` |
| 10 | `docs(chatgpt): talking to ChatGPT` (help in English and Vietnamese) |

## M2 — Working together

- **ChatGPT gets Mother Claude's tools** through the same `/mcp` server, given to each
  conversation when it starts. It is recognised by a secret of its own, kept in memory and
  valid only from our Codex process (`mcp/identity.rs`, a third kind of caller beside the pid
  and the owned session). It never becomes a login for anything else.
- **`session_*` tools**: the list says which assistant a session is; `session_start` takes
  `assistant: claude | chatgpt`; `session_ask` waits for ChatGPT's turn to end as for
  Claude's. Your permissions for sessions talking to each other apply unchanged, and one that
  runs without prompts still needs its explicit permission.
- **Before Claude's words first go to ChatGPT in a project**, the card says so: they leave for
  OpenAI. Saved with *Allow for…*, it does not ask again.
- **`browser_*` tools**: a tab group, site rules, approvals and Stop as for Claude.
- **`image_create`** for every session: prompt, reference pictures, where to save it. Claude
  gets pictures without you switching apps.

| # | Commit |
|---|---|
| 1 | `feat(mcp): a ChatGPT conversation is a known caller` |
| 2 | `feat(mcp): session tools for both assistants` |
| 3 | `feat(mcp): start and ask ChatGPT from a Claude session` |
| 4 | `feat(permissions): what goes from one assistant to the other` |
| 5 | `feat(browser): ChatGPT works in your browser` |
| 6 | `feat(mcp): image_create` |
| 7 | `docs(chatgpt): Claude and ChatGPT together` (help en + vi) |

## M3 — Posts, and your approval

**Changed on 2026-12-23, and built as two commits** ([Changes to this plan](#changes-to-this-plan)).
What was planned:

A **post** is a thing of its own (`src-tauri/src/posts/`, `<app data>/posts/`, 0600): text,
pictures or video, destination, who wrote it, who checked its facts. States: *draft →
waits for you → approved → published (with its link)*, or *declined* with your words.

- **What you approve is what goes out.** The files are copied and hashed when the post is
  proposed. A changed word or picture is a new approval.
- **The card is always yours**: no permission, no team and no session can answer it
  (`PendingSource::Post`, a new push kind). You can edit the text on the card, on the phone
  too.
- **Publishing needs a pass.** On Facebook and Business Suite the browser tools refuse a
  publishing click unless the session holds an approved post, the text on the page is that
  post's, and the pass is unused (`extension/danger.rs`, a new kind of danger). When Mother
  Claude is unsure, it asks you. **Nothing is ever published twice**: if the outcome is
  unclear, it asks you to look.
- **Tools**: `post_propose`, `post_status`, `post_publish` (gives the exact text and files, and
  the pass), `post_published` (the link).
- **A checklist for sessions** (as the team playbooks are): open the composer, choose the Page,
  put in the text and files, compare, publish, read the link.
- **A Posts page**: what waits, what is approved, what is out, by project.

| # | Commit |
|---|---|
| 1 | `feat(posts): a post, its files and its states` |
| 2 | `feat(posts): propose one from a session` |
| 3 | `feat(posts): the approval card, on the phone too` |
| 4 | `feat(browser): publishing takes an approved post` |
| 5 | `feat(posts): publish to a Page and keep the link` |
| 6 | `feat(ui): the Posts page` |
| 7 | `feat(ui): "Write a post about this" on a session and a project` |
| 8 | `docs(posts): from an idea to a published post` (help en + vi) |

## M4 — Campaign teams

- **A role may run on ChatGPT** (`RoleDef.assistant`), never the lead. `orchestration::launcher`
  starts it through `chatgpt/` with its charter as instructions, the team tools, and its tasks
  as messages.
- **What it may change** is its folder: Codex's sandbox makes only that writable, so such a
  role's `paths` are whole folders (`social/**`), checked when the template is saved.
- **Room and limits**: it takes a place like any role, and waits when ChatGPT's window is
  used up (`capacity::admit`). Its cost shows as part of the plan, not in dollars.
- **Template *Launch campaign***: *lead* (Claude), *product expert* (Claude, read only in the
  app's code: the facts, and checks every claim), *copywriter* and *designer* (ChatGPT),
  *publisher* (Claude, in the browser). Every post passes the fact check, then you. The start
  sheet asks which existing session knows the product.

| # | Commit |
|---|---|
| 1 | `feat(teams): a role may be ChatGPT's` |
| 2 | `feat(teams): start, wake, stop and resume it` |
| 3 | `feat(teams): its folder, its tools and its charter` |
| 4 | `feat(teams): ChatGPT's limits in admission and outcomes` |
| 5 | `feat(teams): Launch campaign` |
| 6 | `feat(ui): the assistant of a role, in templates, start and roster` |
| 7 | `docs(teams): Claude and ChatGPT in one team` (help en + vi, *How it works*) |

## M5 — Promo videos

- **`video_compose`**: scenes in order (a screenshot, a picture or a recording of yours; text;
  seconds; a slow zoom or pan), a format (9:16, 1:1, 16:9), voice and music files, one MP4.
  Mother Claude runs `ffmpeg` itself with fixed arguments, never a shell. Texts are drawn with
  your Mac's fonts, so Vietnamese accents are right. `ffmpeg` is not bundled: if it is missing,
  the page says how to install it (this Mac has it).
- **Screens** come from `browser_screenshot` or your own recordings; **pictures** from
  ChatGPT; **voice and music** from *Sound* when your plan has it, else captions only.
- Videos play in the post card, in a team's deliverables and on the phone.

| # | Commit |
|---|---|
| 1 | `feat(video): put a clip together` |
| 2 | `feat(ui): watch a video before you approve it` |
| 3 | `feat(teams): a video role in Launch campaign` |
| 4 | `docs(video): promo videos from your app` (help en + vi) |

## M6 — Finish

1. An independent review of everything since v0.22.0 by readers who did not write it; fixes,
   each with a test.
2. **A real campaign with the person**: one post with a picture, one short video. They
   approve each before it goes out.
3. Release v0.23.0 on both computers, when you say so.

---

## Rules that become part of CLAUDE.md

- All of Codex's protocol lives in `src-tauri/src/chatgpt/`; ids are validated as Claude's are.
- ChatGPT is never reachable through an API server, the Claude API or `mother-claude-server`.
- Nothing of ours reads Codex's sign-in file or writes into its folder.
- A post is published only with its own approval by a person, once, exactly as approved.
- Tests never start the real Codex; they use `fake-codex.py`, as Claude's use `fake-claude.py`.

## Critical files

| Area | Files |
|---|---|
| New | `src-tauri/src/chatgpt/{mod,install,rpc,wire,account,threads,events,approvals,images,roles}.rs`, `src-tauri/src/posts/`, `src-tauri/src/video.rs`, `src-tauri/tests/{chatgpt,posts}.rs`, `docs/{CHATGPT,PLAN-CHATGPT}.md` |
| Sessions | `src-tauri/src/claude/{model,caps}.rs`, `server/monitor.rs`, `server/routes/{control,data}.rs`, `state.rs` |
| Tools | `mcp/{identity,mod}.rs`, `mcp/sessions/{mod,target,talk,approve}.rs`, `pending.rs`, `pending/rules.rs` |
| Browser | `extension/{danger,mcp,upload,sites}.rs` (the extension itself should not need a change) |
| Teams | `orchestration/{launcher,capacity,charter,teams}.rs`, `orchestration/templates.rs`, `templates/{validate,builtins}.rs` |
| Screens | `src/app/core/models.ts`, `pages/{new-session,session-detail,accounts,teams,inbox}`, `shared/{pending-card,session-card,media-image}`, a new `pages/posts` |

## Existing code this reuses

| Need | Already there |
|---|---|
| A second kind of conversation in the list | The HTTP API's conversations in `monitor.rs` and `Route::Bridge` |
| One process, many conversations, live events | `bridge/host.rs` (the sidecar host) as the pattern for `rpc.rs` |
| Cards, permissions, danger, phone | `pending.rs`, `pending/rules.rs`, `shared/pending-card` |
| Sessions talking to each other | `mcp/sessions/*`, unchanged in its rules |
| Files into a web page | `extension/upload.rs`, up to large files by path |
| Showing files safely | `orchestration::deliverables`, `data::locked_down` |
| Opening only trusted sign-in links | `claude/browser.rs` |
| Plan windows and waiting for them | `claude/usage.rs`, `capacity::admit` |

## Risks

1. **OpenAI calls this interface experimental**, and the ChatGPT app updates often. Unknown
   messages are ignored, missing abilities are hidden, and the page says which version works.
   An update can still break something until we adapt.
2. **OpenAI recommends the newer sign-in** and may close this way one day. Texts could then
   move to it; pictures would need it to support images by then, or a paid API key.
3. **Your ChatGPT plan is shared with the ChatGPT app**, and pictures use it faster. The limits
   are always visible, and roles wait instead of failing.
4. **What ChatGPT reads goes to OpenAI.** The product expert hands over facts, not code or
   customer data.
5. **Facebook changes its pages** and may question unusual activity. So: few posts, each
   approved by you, no reading of other people's data. If it proves shaky, the official Pages
   interface is the next step.
6. **Texts from the web or another assistant can try to steer a session.** Publishing therefore
   never depends on what a session believes, only on your approval.

## Verification

Every commit: `cargo fmt --check`, `clippy -D warnings`, the full `cargo test`,
`scripts/release/check-windows.sh`, and for screens `npm run lint`, `npm test`,
`npm run i18n:check`, `npm run build`.

- **`fake-codex.py`** plays the app-server: turns, streaming, approvals, pictures, limits, a
  crash in the middle, unknown messages. Its messages are checked against the schema the real
  Codex writes (`codex app-server generate-json-schema`).
- **Before anything is published** (M3 as changed): the press waits for the card, a text that
  changed meanwhile is refused, and nothing is posted (a local test page plays Facebook).
- **The Windows suite** on the PC before the release.
- **With the real ChatGPT**: the six facts of M0, then one conversation of each kind at the
  end of M1, M2, M4 and M5. The real campaign in M6 is the end-to-end test.

The release waits for the person's word, and nothing is posted anywhere without their approval on
its card.

## Not in this plan

- Video made by an AI model, Instagram, TikTok or Zalo, comments and messages on Facebook,
  scheduled publishing, statistics of posts.
- Moving ChatGPT conversations between computers, and backing them up (Codex keeps them).
- ChatGPT writing your code in teams: possible later, the parts will be there.

---

## Progress

- 2026-12-23: approved. The six facts were tried first, with the real Codex 0.180 and a few short
  messages:

| # | The fact | What came out |
|---|---|---|
| 1 | The key our tools are called with is not written into Codex's files | **Holds.** A conversation with a key in its settings was searched for in every file of Codex's folder, databases included: neither the key nor its header's name is there |
| 2 | A picture arrives with the path it was saved at | **Holds.** `imageGeneration` has `savedPath` (and the picture itself, inline): 12 s for a simple one |
| 3 | Our own tools run without a second question from Codex | **Holds** with `default_tools_approval_mode: approve`, also for a tool that says it is destructive. A conversation has to name the person as the reviewer (`approvalsReviewer: user`): with *auto review* in Codex's settings its own reviewer would answer instead |
| 4 | What happens when the ChatGPT app has the same conversation open | One process writes a conversation: another is refused ("already has an active writer"), can still read it and can copy it. Letting go is not enough, the writer has to end. So Mother Claude ends its Codex when no conversation needs it |
| 5 | Whether the plan has *Sound* | **It does** (Plus): a three-second sound took 15 s and came as a WAV file |
| 6 | Business Suite accepts a text and an uploaded picture from the extension | **Not with the extension of today.** Its editor rebuilds itself while text goes in: typing kept the first letter, filling the last line, and *Publish* could be pressed on both. Its picture button opens the system's file dialog, with no file field on the page. See [Changes to this plan](#changes-to-this-plan) |

- **M0** (2026-12-23): done, seven commits: the six planned and a fix of an old fault the tests
  met on the way (a moved session asked for many times at once was started more than once).
- **M1** (2026-12-23): done, the ten commits planned. Tried once with the real ChatGPT: a
  conversation that takes a message in the middle of a turn, is told no for something outside
  its folder, makes a picture that is saved into the project, is interrupted, goes on after
  Codex ended, and goes on in a copy.
- **M2** (2026-12-23): done, the seven commits planned. Tried once with the real ChatGPT: it
  found a session of Claude's, asked it what is new and wrote from the answer, answered a
  Claude session that asked it, and made a picture for one, in about 20 seconds.
- **M3** (2026-12-23): done as changed, in two commits.
- **M4** and **M5**: left out, the person's decision (2026-12-24). See
  [Changes to this plan](#changes-to-this-plan).
- **The review of M6** (2026-12-24): three readers who had not written it went through everything
  since v0.22.0. What they found is fixed, each with a test. The ones that mattered most:
  a phone without the right to dangerous actions could write into a turn that still ran with
  full access; a moved file's destination and the folder a command runs in were not on the card;
  a text meant for one paragraph could replace a whole document kept in one editor; real keys
  could reach a button that had the focus; and an agent's questions were refused unasked. A
  fourth reader went through the fixes. The full test suite then ran on a Windows PC as well: a
  command's quotes were read another way there, and some tests only held on a Mac.

## Changes to this plan

- **No posts of their own** (M3): publishing a post was the person's example, not a feature to
  build. The extension and the browser tools are there, so a session works on the site itself,
  with the person's permission: before anything is published, commented or sent on a social
  site, the browser's own approval card asks and shows what is written there. No store of posts,
  no tools for them and no page.
- **No team role for ChatGPT and no video tool** (M4, M5): both came from the same example. A
  role of a team can already ask ChatGPT for a text or a picture through the session tools, and
  a session can put a clip together with `ffmpeg` where it is installed. Both stay possible.
- **The extension needs a change after all** (M3): text goes into a rich text editor with real
  key events, or as a paste, and is read back; and a button that opens the system's file dialog
  is given the files through the browser instead. Found by the sixth fact, before anything was
  built on it.
- **ChatGPT is turned on once** (M0): *Use ChatGPT* on the Accounts page, on the desktop. Codex
  never starts for someone who has the ChatGPT app and does not use it here, and what goes to
  OpenAI is said before anything does.
- **What goes between Claude and ChatGPT is a permission's own word** (M2), `crossing`, beside
  the one for sessions without permission prompts. The plan had the card say it once per project;
  now a permission saved before, for sessions talking to each other, never quietly covers words
  that leave for the other company, and one switch in Settings turns the asking off for good.
- **ChatGPT asks before it sees the list of sessions** (M2): their names are Claude's and yours,
  and may be of other projects. It never gets their folders.
- **`image_create` is for Claude's sessions only** (M2), not for every session: a ChatGPT
  conversation draws by itself.
- **A folder is never made trusted in Codex by a conversation of ours** (M1): Codex trusts a
  folder by itself when a conversation that may write starts there, and loads that project's own
  settings and hooks from then on. Mother Claude starts it as untrusted, for that conversation
  only, so the person's Codex settings stay as they are.
- **A message sent while ChatGPT works goes into that turn at once**, and *Send now* interrupts the
  turn (M1). The plan had it the other way round: *Send now* as the message into the turn. Codex
  takes a message at its next step by itself, so waiting for a button would only have been slower.
- **Interrupting and steering were built before the approval cards** (M1), not after them: the
  cards' tests interrupt a turn that waits for an answer.
- **What a ChatGPT conversation is not allowed asks for every file it names** (M1): one of Codex's
  questions can be about several files, or about folders and the network together, which Claude's
  never are. A saved permission has to cover each file, and an ask for more access is never
  remembered.
