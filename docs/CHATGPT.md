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
- **This computer only.** ChatGPT is never reachable through an API server,
  the Claude API or `mother-claude-server`: OpenAI permits this sign-in for a
  local application and "has never" permitted it "for commercial or hosted
  services". A server without a desktop never looks for Codex.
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
or with Mother Claude. Codex lets **one process write a conversation**, so
ending ours is what lets the ChatGPT app go on with one.

- An answer that does not come in time, a refusal and a Codex that ended are
  three different errors, the last two in Codex's own words.
- What Mother Claude does not know (a newer Codex says more) is passed over; a
  question it does not know is refused, so Codex never waits for it.
- Nothing Codex says is logged: it carries conversations.

## The account

*Accounts* and *Accounts › Usage* show who is signed in, the plan and its
windows (5 hours, weekly, and a model's own when it has one), read through
Codex when somebody looks and what is known is older than a minute, and kept
current by running conversations. The ChatGPT app uses the same plan.

**Signing in** is Codex's own: it opens OpenAI's page in the default browser
and waits for it on this computer. Mother Claude opens only an `https` link to
`openai.com` or `chatgpt.com` (or a subdomain) and ends a sign-in nobody
finishes after 10 minutes. There is no *Sign out*: it would sign the ChatGPT
app out too.

| Route | Who | Does |
|---|---|---|
| `GET /api/chatgpt` | anyone signed in | whether it is there and turned on, the account, the plan's windows, `error` |
| `PUT /api/chatgpt {enabled}` | the desktop | turn it on or off (`409 chatgpt_unavailable` with why) |
| `POST /api/chatgpt/refresh` | anyone signed in | look for Codex and read the account now |
| `POST /api/chatgpt/sign-in` · `DELETE` | the desktop | start or stop signing in |
| `POST /api/chatgpt/sign-in/open {browser}` | the desktop | open the page again |

`state` is `missing`, `tooOld`, `broken`, `off`, `checking`, `signedOut`,
`ready` or `failed`. A change goes to every client as `{t:"chatgpt",
what:"status"}`. The changes are audited (`chatgpt.enabled`,
`chatgpt.sign_in`, …), without the account's email.

## Tests

No test starts the real Codex: it is looked for only once `lib.rs` called
`chatgpt.enable_for_real()`, and the tests name `tests/fixtures/fake-codex.py`
(`chatgpt.use_program`), which plays the app-server. Its messages follow the
schema the real one writes (`codex app-server generate-json-schema --out
<dir>`).
