# The Claude API, answered by Claude Code

Every API server of the HTTP API ([BRIDGE.md](BRIDGE.md)) also speaks the
**Claude API** (platform.claude.com/docs/en/api): the same endpoints, request
bodies, answers, streamed events and errors as `https://api.anthropic.com`. A
client written for the Claude API — Postman, the Anthropic SDKs, curl, your
own code — works here with **only its base URL changed**. Claude Code on this
computer answers, signed in as the server's account: no Anthropic API key is
needed, and a key a client sends is never used, kept or passed on.

Code: `src-tauri/src/bridge/claude_api/` (`wire.rs` the request and error
shapes, `routes.rs` `/v1/messages`, `stream.rs` the events, `convert.rs`
fingerprints and history, `store.rs` conversations and clients, `access.rs`
who may call and `network.rs` the listeners beyond this computer,
`extras.rs` count_tokens, models and `/v1/conversations`, `admin.rs` the
dashboard's routes, `sweep.rs`), the bare sessions in
`sidecar/src/bridge-host.ts` (`bareOptions`, `clientToolsServer`). Tests:
`src-tauri/tests/claude_api.rs` (offline, the fake host), the unit tests
beside each module, and `live_claude_api_messages` in `tests/bridge.rs`
(real Claude Code, `--ignored`).

---

## Use it

Start the API on **HTTP API** (or tick *Start when Mother Claude opens*,
[below](#start-when-mother-claude-opens)). Then point a client at it:

```bash
curl -sS http://127.0.0.1:5612/v1/messages \
  -H 'anthropic-version: 2026-10-21' \
  -H 'content-type: application/json' \
  -d '{"model":"claude-sonnet-5-6","max_tokens":1024,
       "messages":[{"role":"user","content":"Hello, Claude"}]}'
```

```python
import anthropic
client = anthropic.Anthropic(base_url="http://127.0.0.1:5612", api_key="unused")
print(client.messages.create(model="claude-sonnet-5-6", max_tokens=1024,
      messages=[{"role": "user", "content": "Hello, Claude"}]).content[0].text)
```

```typescript
import Anthropic from '@anthropic-ai/sdk';
const client = new Anthropic({ baseURL: 'http://127.0.0.1:5612', apiKey: 'unused' });
```

In Postman, keep the Claude API's collection and change the base URL. The
`anthropic-version` and `x-api-key` headers may stay: the key is ignored
unless the server was started with one ([Access](#access)) — then it is that
key.

| Endpoint | As in the Claude API | Notes |
|---|---|---|
| `POST /v1/messages` | yes — JSON or `stream: true` (SSE) | Claude Code answers ([what differs](#what-differs)) |
| `POST /v1/messages/count_tokens` | yes | an estimate here: `x-mother-claude-estimate: true` |
| `GET /v1/models` | yes, with an `anthropic-version` header (or `?format=anthropic`) | the models Claude Code offers the server's account, by their ids, also while no conversation is open; without the header, the bridge's own list (`value`, `displayName`, …) |
| `GET /v1/models/{model_id}` | yes; a name (`opus`) is the model it means now | `created_at` is not known here: the Unix epoch stands in |
| `GET /v1/conversations`, `GET`/`DELETE /v1/conversations/{id}` | Mother Claude's own | [Conversations](#conversations) |

The base URL is the server's own port (`http://127.0.0.1:5612` for the main
one unless another is chosen, its own for others), with the routes at
`/v1/…` and at `/…`. From another computer or through a tunnel, the same
port at the addresses its [Access](#access) opens (`http://<address>:<port>`,
or the tunnel's URL); or the app's TLS address with `/v1`
(`https://<lan-ip>:6725/v1/messages`, Mother Claude's local CA, and a paired
device's token or the server's key). An added server is also at
`/servers/<id>/v1/…` on the main ports ([BRIDGE.md](BRIDGE.md) "Several API
servers").

Every answer carries `request-id` and `x-conversation-id`; an error is the
API's envelope, `{"type":"error","error":{"type","message"},"request_id"}`,
with the API's types and statuses (`invalid_request_error` 400,
`authentication_error` 401, `billing_error` 402, `permission_error` 403,
`not_found_error` 404, `conflict_error` 409, `rate_limit_error` 429,
`api_error` 500/503, `overloaded_error` 529) — plus Mother Claude's own
`error.code` when it has one (`bridge_not_started`, `api_key_required`, …),
which an API client ignores. A request that names the API (its `/messages`
paths, or an `anthropic-version` header) gets this envelope for the bridge's
own refusals too: not started, no key, an unknown path.

An error Claude Code reports for the turn keeps Claude Code's words and gets
the status its kind has at Anthropic, **never an `error.code`** (a code means
the request was refused before any turn):

| Claude Code's kind | Answer |
|---|---|
| `authentication_failed` (not signed in, the sign-in or token no longer works) | `authentication_error` 401 |
| `oauth_org_not_allowed` (its subscription refused, usually a payment past due), `account_on_hold`, `verification_required` | `permission_error` 403 |
| `cloud_credential_error` (a cloud provider's credentials) | `authentication_error` 401 |
| `billing_error` | `billing_error` 402 |
| `rate_limit` | `rate_limit_error` 429 |
| `overloaded` | `overloaded_error` 529 |
| `model_not_found` | `not_found_error` 404 |
| `invalid_request` | `invalid_request_error` 400 |
| `server_error`, `unknown`, any other | `api_error` 500 |

The account-wide ones (`oauth_org_not_allowed`, `account_on_hold`,
`verification_required`, `billing_error`, `cloud_credential_error`) are also
kept on the account until a turn of it works: its ready processes are let go
and the accounts' view shows it (`refused`). Requests are never refused
because of it: the next turn is what tells.

---

## Conversations

**A conversation is a Claude Code session**, kept going across requests: it
shows on the dashboard, its transcript is Claude Code's own, and it resumes
after Mother Claude restarts.

**Which one a request goes on in.** A client of the Claude API sends the
whole history every time. Each message gets a fingerprint that survives how
clients send an answer back (SDK objects add `citations: null`, `caller`,
cache marks; thinking blocks may be dropped), and a request whose history
before its last message is one of this client's conversations' continues
it. So an unchanged client keeps one conversation going without knowing it.

- **Named**: `x-conversation-id: <id>` (or `conversation_id` in the body or
  in `metadata`). Then the request may carry **only its next message** — the
  conversation keeps the rest. A named conversation that is answering another
  request is `409 conflict_error`; one the client does not have, `404`.
- **`latest`**: `x-conversation-id: latest` names the conversation `latest`
  used last in the client's folder with the same settings (system prompt,
  tools, thinking, output format, effort, `max_tokens`; the model may
  differ), and starts one when there is none — a client that sends only its
  next message needs to remember nothing. With a folder per day
  ([Clients](#clients)), that is one conversation per day. A conversation a
  request began without `latest` (a one-off) is never picked, so a client
  can start one-offs in the same folder without splitting its day. One
  still ending its last turn is waited for 10 seconds (35 for a named one),
  then the answer is `409`.
- **Other settings, same history** (a new system prompt, other tools,
  thinking, output format, effort or `max_tokens` — what a process starts
  with): a **new conversation forked from it** (`--resume --fork-session`),
  the history carried over as it is, the new settings in force. The answer's
  `x-conversation-id` is the fork's.
- **A history no conversation has** (a conversation begun elsewhere, an
  edited earlier message): a new conversation, its first message carrying
  that history, written out as labelled turns (images and documents where
  they were, tool calls and results described, thinking left out). The
  conversation is marked `seeded`.
- **A model change** goes on in the same session (`session.setModel`).
- A conversation idle for 10 minutes has its process closed; the next request
  resumes it from its transcript. A client folder may have a time of its own
  (`MOTHER_CLAUDE_API_IDLE_CLOSE=xiangqi-solver=30m`: that folder and every
  folder inside it; `90s`, `30m`, `2h`, from a minute to a day; several
  separated by commas). Each API server keeps at most 8 open at once
  (`MOTHER_CLAUDE_API_MAX_OPEN` lowers it, 1 to 8, for a computer with
  little memory: each holds its own Claude Code process): past that, its
  own one used longest ago is closed, never another server's. A transcript
  that is gone (deleted, pruned) is replaced by a session of the same id
  with the history written in.
- **A new conversation** starts in a Claude Code process kept ready for its
  settings when there is one ([Ready processes](#ready-processes)).

`GET /v1/conversations` lists the caller's (`limit`, `after_id`; the models
list's page shape), `GET /v1/conversations/{id}` one with its messages (the
bytes of images and documents left out), `DELETE /v1/conversations/{id}`
forgets one: its record goes and its process closes, while its transcript
stays on this computer until it is deleted in Mother Claude (an API client is
not the person at the dashboard: Mother Claude deletes transcripts only on
the user's own action, docs/ACCOUNTS.md §14.3) — unless that person had the
server delete them too:

### Deleting a conversation's files

Every picture a client sends is in two places: in the conversation's Claude
Code transcript, and as a file of its own among Claude Code's temporary files
(`<temp>/claude-<uid>/<project>/<id>/images/`). Both outlive the
conversation in Mother Claude. On a computer where Claude Code is used by
hand it cleans up by itself, its transcripts after 30 days (unless its
settings say otherwise) and those files after a week. The processes that
answer an API do not: on a server that runs nothing else, what is not deleted
stays.

For an application that sends what it must not keep — its own users'
pictures, say — start the server with **Delete a conversation for good when
its app deletes it** (`deleteFiles`, on the HTTP API page under *Claude API*;
`MOTHER_CLAUDE_API_DELETE_FILES=1` for a server its environment starts — only
`1`, `true`, `on` or `yes` turns it on). Then:

- `DELETE /v1/conversations/{id}` takes both away, with the rest of Claude
  Code's files of that conversation. There is no undo copy. The answer is the
  same as without it. (A backup you made while it was there still has it.)
- So goes a conversation that never got an answer, which no client can name —
  also when Mother Claude stopped before it.
- Its process has to end first, and a backup or a move that runs is waited
  for, so the files go a moment after the answer. Claude Code may write the
  whole conversation again while it ends: Mother Claude looks again for a
  minute, and only then counts it as gone, with an audit line. Which ones are
  still to go is kept in `<app data>/api-deletions.json` (ids only, 0600)
  from before the client hears of it: Mother Claude stopping in between does
  not lose one. If that cannot be written, the answer is a `500` and the
  conversation stays. `GET /api/bridge` counts them (`deletions`).
- What a client never deletes stays: delete each conversation once its last
  answer is read. A `DELETE` right after it waits for the turn to end, one
  sent while a request is answered (or was given up a moment ago) for that —
  35 seconds at most, then it is a `409` and nothing is deleted. It is carried
  out also when the client hangs up before that.
- **Who may:** a client with the server's key; without a key, a program on
  this computer. A web page of another site, a request from the network to a
  server without a key, and a paired device without the dangerous right get a
  `403`, and nothing changes.
- **Whose:** a conversation goes by the setting of the server it was held on.
  One of a server that deletes for good is deleted there, not through another
  one that shares its folder (`403`).
- One that somebody went on with (in a terminal, say) stays, with their work.

It is off by default. Only the desktop app (or a device with the dangerous
right) turns it on, or gives such a server another key: it hands a delete
without undo to whoever may call the server.

**Nothing else writes into one.** A conversation of the Claude API is its
client's: the dashboard's composer, a session's `session_send` and anything
else that would add a turn are refused (`409 claude_api_conversation`;
`SessionSummary.control` says so, `claude_api`), since the model would then
hold an exchange the client never saw. It can be read (`session_read`), its
turn interrupted, and it can be stopped. Continuing one that no process has
open makes a copy, a session of your own: the client's stays as it was.

## Tools

**The client's own tools** (`tools[]` with `input_schema`) are the API's:
the model's call ends the answer with `stop_reason: "tool_use"` and a
`tool_use` block; the client runs the tool and sends a `tool_result` in its
next request, which goes to the very turn that waits for it. Under the hood
the tools are an in-process MCP server of the conversation's session
(`mcp__client__<name>`, the prefix taken off before the client sees a name);
a call becomes a `client_tool` request that never shows as a card. A result
the client never sends is given up after 30 minutes (the turn ends; results
sent later are read as a message).

`tool_choice: none` leaves the tools out; `any` and `tool` cannot force a
call in Claude Code, so the system prompt asks for it and
`x-mother-claude-ignored` names `tool_choice`. Server tools (`web_search_*`,
`code_execution_*`, `bash_*`, `text_editor_*`, computer use, memory, tool
search) run on Anthropic's servers and are refused with a 400 that says so.

A conversation has **no Claude Code tools** — no files, no shell, no MCP
servers but the client's, no settings, hooks, plugins or `CLAUDE.md` — and
the client's system prompt replaces Claude Code's (an empty one is "You are
Claude, an AI assistant made by Anthropic."). It runs in its client's folder
([Clients](#clients)), which it cannot reach.

## What differs

| | Here |
|---|---|
| Input tokens | Claude Code adds several hundred of its own (its environment note, the tools' framing); `usage` counts them. Answers count against the account's Claude plan, like any session. |
| `temperature`, `top_p`, `top_k`, `service_tier`, `inference_geo`, `cache_control`, `context_management`, `diagnostics` | accepted, cannot be applied: named in `x-mother-claude-ignored` |
| `speed` | `fast` runs the conversation in Claude Code's fast mode (`fastMode`, the Agent SDK's opt-in): on a Claude subscription it is billed to the account's usage credits, beyond the plan. Where the account or the model cannot use it (credits off or spent, a cooldown), Claude Code answers at standard speed, and `usage.speed` says which speed answered. A different `speed` is other settings: the conversation goes on in one of its own. |
| `stop_sequences` | honoured here: the text is cut where one begins, `stop_reason: "stop_sequence"`, the turn interrupted. The model's own record of that answer may run past the stop. |
| `max_tokens` | the process's output cap (`CLAUDE_CODE_MAX_OUTPUT_TOKENS`); `0` answers an empty message (the API's cache warm-up) |
| `thinking` | `enabled` (`budget_tokens` ≥ 1024, below `max_tokens`), `adaptive` (with `display`), `disabled` (`between_tools` too). Left out, as in the API: adaptive on the Claude 5 models (and Claude Code's aliases, which name them), off on the models before them. Where a model cannot turn thinking off, Claude Code leaves it on rather than fail. |
| `output_config` | `effort` and `format` (`json_schema`) as in the API: a structured answer is a text block of the JSON, `end_turn`. Claude Code writes it through its StructuredOutput tool and checks it against the schema, trying again when it does not match (within the same message), so the JSON comes whole once checked rather than token by token, and words the model writes before it are left out. |
| A last `assistant` message (prefill) | refused (400): Claude Code takes user messages only |
| `container`, `mcp_servers`, Files API `file_id` sources | refused (400) |
| `count_tokens` | an estimate (four bytes of text a token; an image by its size) |
| `models` | what this account can select (`resolvedModel` as `id`); `created_at` the Unix epoch |
| `metadata.user_id` | names the client when the server groups by it |

**Backends.** A server with **Answered by: The Anthropic API**
(`messagesBackend: "anthropic"`), or a request with `x-mother-claude-backend:
anthropic`, sends `/v1/messages` and `count_tokens` to the Anthropic API with
the key Mother Claude was started with (`ANTHROPIC_API_KEY`; the server
refuses to start with it otherwise) — the bridge's pass-through, unchanged
([BRIDGE.md](BRIDGE.md) "The Anthropic API directly"), at the API version the
client's `anthropic-version` names (`2026-10-21` when it names none: then
`temperature`, `top_p` and `top_k` are refused there). Before this, that was
what `/messages` did.

---

## Access

Who may call an API server is set when it starts, on the HTTP API page
(**Access**) or the start routes (`POST /api/bridge/start`, `POST
/api/bridge/servers/{id}/start`): from where, and with which key. Code:
`bridge::claude_api::access`, `bridge::claude_api::network`,
`require_bridge_auth` (`bridge/mod.rs`). Each API server has its own reach,
port and key, so one server per reach keeps a port on this computer while
another is open ([BRIDGE.md](BRIDGE.md) "Several API servers"); the page's
list says, for each, who can use it without its key.

**Reachable from** (`access` in the server's defaults):

| | Listens on | Who reaches it |
|---|---|---|
| **This computer** (the default; unset) | `127.0.0.1:<port>` | programs on this computer; a tunnel to the port only with a key or *Open to tunnels* |
| **Local network** (`lan`) | also each private address, `<lan-ip>:<port>` | other computers on your network |
| **Anywhere** (`all`) | also every other address of this computer, public ones included | anyone who can reach one of them — a public address such as `171.254.176.94:5678`, a router's port forward — and tunnels such as ngrok or cloudflared pointed at the port |

Beyond this computer the listeners are **plain HTTP** (no certificate to
trust: a client changes its base URL and nothing else). They are bound per
address, re-read every 30 seconds, so a server started at login before the
network is up is reachable once it is; none while Mother Claude is kept to
loopback (`MOTHER_CLAUDE_HOST`). They serve the server's own routes — never
another server's `/servers/<id>/` — under the ingress `ApiNetwork`: never
local, so never the dangerous right, and no Mother Claude token is read
there (one sent over plain HTTP opens nothing). A client there is its TCP
peer's address. Opening a server beyond this computer is the desktop's
choice; a device may keep it open when it restarts it. `GET /api/bridge`
(and a server's status) lists the addresses in `networkUrls` while it is.

**Port**: an added server's is set under *Manage*; the main server's can be
chosen at its start (`port`, saved in `api-servers.json`) unless
`MOTHER_CLAUDE_BRIDGE_PORT` names one (`portFromEnv` in its status).

**Key** (`key` on the start routes): optional. Blank, or never given: no
authentication. Given: every request to that server must carry it —
`x-api-key: <key>` or `Authorization: Bearer <key>`, what the Claude API's
SDKs send — from this computer too (Mother Claude's own tokens, the
desktop's and paired devices', still work where they always did). Absent
on a later start keeps it; `""` takes it off (from a server open beyond this
computer, the desktop only). A key is 1–256 visible characters; the page
can generate one (`mck-` and 40 letters and digits). It is kept in the
secret store (the Keychain, Windows Credential Manager, a 0600 file
elsewhere), never in a file of ours: `api-servers.json` keeps its last four
characters (`keyHint`), which the status shows. A start whose key cannot be
read back fails (`409 key_unavailable`) — a server meant to take its key
never starts open. Requests without it answer `401 api_key_required`, with
another `401 invalid_api_key`; a caller past its failed-auth budget is
refused (`429`) on every path of an API port. The context middleware leaves
a bearer that is a server's key to the API servers rather than count it as a
failed Mother Claude credential.

**Without a key**, from beyond this computer — the network listeners, or
the loopback port through a proxy or tunnel when the server is reachable
from anywhere — the **Claude API answers** (`/messages`,
`/messages/count_tokens`, `/models`, at `/` and `/v1`): its conversations
have no tools, so nothing out there reaches this computer's files. The rest
of the HTTP API — conversations that run Claude Code with its tools here —
needs the key (`401`), or the desktop's **Open to tunnels**, which takes
every call without a key (dangerous actions still stay with callers on this
computer). A client's conversations (`/v1/conversations`) are read and
deleted from beyond this computer only with a key: without one nothing tells
two callers apart. The app port's `/v1` (TLS) always needs a Mother Claude
token or the server's key.

**ngrok** (or any tunnel): `ngrok http <port>`, the server reachable from
anywhere, and the tunnel's `https://…` URL is the base URL — HTTPS from the
client to ngrok, so a key never travels in the clear. Tunnel detection shows
it on the page (`tunnelUrl`). Kept to this computer, a tunneled request gets
`401 tunneled_request_requires_token` unless it carries the key.

**A public address**: the server reachable from anywhere listens on it as
on any other; give it a key — anyone can find an open port — and prefer a
tunnel or a reverse proxy with TLS in front of it, since requests, answers
and the key otherwise cross the internet unencrypted. On Windows the firewall
rule Windows offers for Mother Claude itself covers the port; one kept to
port 6725 would not. A router's port forward reaches the server once it is
reachable from the local network or anywhere.

With **Tell clients apart by: API key**, each key a client sends is its
client — on a server without a key any key is only a name — told apart by
the first 12 characters of its SHA-256, never kept.

## Clients

**Tell clients apart by** (`groupClientsBy`): `none` (the default — one
folder for every client), `ip` (the address a request comes from, through a
tunnel its `X-Forwarded-For`), `key`, `user` (`metadata.user_id`, else the
IP), `header` (`X-Client-Id`, else the IP).

**`X-Client-Id` is the application's own folder path.** Many applications
can share one server: each names its folder, and how it splits its own data
inside — by device, user, IP address, date — is its choice, set in the
application:

```text
X-Client-Id: xiangqi-solver/7f3c9e2a/2026-11-18
  → <Clients' folder>/xiangqi-solver/7f3c9e2a/2026-11-18/
```

Parts are separated by `/`, six at most; each is a folder name as below
(lower case), and empty or dot-only parts are left out, so a path never
leaves the Clients' folder. With `x-conversation-id: latest` on each request,
such a folder keeps one conversation going.

Each client has a folder under the server's **Clients' folder**
(`apiDataDir`; empty: `<app data>/claude-api`), named after it (letters,
digits, `.-_`; IPv6 as `ip6-…`; Windows device names prefixed): its
`client.json` (label, first and last seen, requests) and
`conversations/<id>.json` (0600, atomic) — the conversation's settings
fingerprint, the history's fingerprints, its usage, and the exchange as the
client saw it. Conversations run with that folder as their working
directory, so their transcripts are grouped per client in Claude Code's
`projects` too. A client sees and continues only its own conversations.

A new folder is chosen from the desktop (or a device with the dangerous
right): it must be an absolute path, outside every Claude configuration
directory; it is made at the start.

## Managing clients

**HTTP API › Clients and conversations** (`admin.rs`): every folder an API
server keeps clients in, each client with its conversations, requests, usage
and state (answering, waiting for tool results, open, idle).

| Route | Who | Does |
|---|---|---|
| `GET /api/bridge/clients` | signed in | `{roots: [{path, default, servers, clients: […]}]}` |
| `GET /api/bridge/clients/{client}?root=` | signed in | its conversations |
| `GET /api/bridge/api-conversations/{id}` | signed in | one, with its messages (`messageList`) |
| `POST /api/bridge/api-conversations/delete` `{ids, transcripts}` | `ManageData` | forgets them (one answering a request is left, `busy`) |
| `DELETE /api/bridge/clients/{client}?root=&transcripts=` | `ManageData` | everything of a client: its conversations, and the files Mother Claude wrote in its folder (the folder goes when that empties it) |

`transcripts: true` also deletes their Claude Code transcripts through the
data delete — the dangerous right, an undo copy for seven days, an audit line
(docs/ACCOUNTS.md §14.3). A conversation can also be opened as a session.

## Start when Mother Claude opens

`POST /api/bridge/autostart {server, on}`: a server with it on starts at
every launch, with the defaults of its last start, closed to tunnels ("Open
to tunnels" is never saved) — its reach and key too. Turning it on is the
desktop's (the port opens unattended); anyone signed in turns it off. Saved
in `api-servers.json`: an added server's entry gets `autostart: true`; the
main server is written as `main: {autostart, defaults, port, keyHint}` with
what applies (its defaults only while it starts at launch). `GET
/api/bridge` and a server's status say `autostart: true` (left out while
off, so the answer reads as before).

---

## How an answer is made

1. The request is read field by field into what Claude Code can run
   (`wire::MessagesRequest::parse`), or refused in the API's words.
2. Its conversation is found or made (above); a new or reopened one is a
   **bare** session in the bridge host: `systemPrompt` the client's,
   `tools: []`, `settingSources: []`, `strictMcpConfig`, the client's tools as
   an SDK MCP server, `canUseTool` allowing those only, `thinking`,
   `effort`, `outputFormat`, `CLAUDE_CODE_MAX_OUTPUT_TOKENS`,
   `includePartialMessages`.
3. The last message becomes a turn (`begin_turn_blocks`: the API's blocks,
   no bridge text limit). Claude Code passes on the API's own stream events
   (`stream_event`): the message id, model, blocks and usage are the API's.
   `stream::Translator` passes them on — a client tool's prefix taken off,
   stop sequences cut, pings Mother Claude's own every 10 seconds — and
   builds the whole message for a request that does not stream.
4. The answer is recorded **before its last event goes out**
   (`message_stop`), so a client that sends its next request at once finds
   its conversation; that request waits (≤ 35 s) while the turn ends. A turn
   that ends on its own is let end; one cut short (a stop sequence,
   `max_tokens`, a refusal) is interrupted; one waiting on client tools
   waits.
5. A client that goes away before the answer is whole: the turn is
   interrupted and a conversation that never answered is forgotten. So for
   one that goes while its conversation still opens (`routes::take`, a task
   of its own: the handler ends with its connection, wherever it is): Claude
   is asked nothing, a new conversation is closed and forgotten, one there
   was is free again. Errors Claude Code reports (signed out, a rate limit,
   billing) become the API's.

### Ready processes

Starting Claude Code is most of a new conversation's wait (`open` and
`start` below): its process, configuration, sign-in and tools. So once a
request with the same settings comes a second time to an API server — its
account, model, system prompt, tools, thinking, effort, output format and
`max_tokens`: what a process starts with but its folder — Mother Claude
keeps one Claude Code process started with them for that server, waiting
in an empty folder of its own (`<app data>/api-spares`; the Agent SDK's
`prewarm()`, `claude_api::spares`). The server's next **new** conversation
with those settings starts in it: Claude Code moves to the client's folder
and takes the first message at once, and the conversation has the id the
process was started with. Another is then kept for the one after. A fork or
a resumed conversation starts from its transcript, as before.

- At most 2 for each API server (`MOTHER_CLAUDE_API_SPARES`: a number up to
  8, `0` turns them off); a new one puts out that server's one whose
  settings were asked for longest ago. Each server has its own: one
  server's clients never take or put out another's, so a server kept for
  one application keeps its processes ready whatever the others do. Each
  holds about 250 MB of memory while it waits.
- One whose settings nobody asked for in an hour is closed, as are a
  server's when it stops, all when the bridge host stops, and an account's
  when its sign-in fails (none for it until one of its turns works again).
  One that could not start is not tried again for those settings for 10
  minutes.
- A process that cannot take the conversation (it died, Claude Code refused
  the folder) is let go and the conversation starts as before; nothing of it
  ran. The answer's `Server-Timing` says which: `open` with `desc="a ready
  Claude Code"`.
- A client that changes its settings at every request (a time in its system
  prompt, say) gets none; one that keeps them gets one from its second
  request on.
- **A client folder can keep one of its own**, for an application whose
  traffic is sparse, so that its first read after a quiet hour still finds
  one: `MOTHER_CLAUDE_API_KEEP_READY=xiangqi-solver` (that folder of the
  Clients' folder and every folder inside it, whole parts only:
  `xiangqi-solver/pc/2026-12-20`, never `xiangqi-solver-lab/pc`; several
  separated by commas). On each API server its requests come to, it has one
  process with the settings of its latest request, from its first request
  on, apart from the limit above: never closed for being idle, started again
  at once when a new conversation takes it, and within half a minute after
  it died or its host stopped. A request from inside the folder with other
  settings replaces it: never two for one folder, and the first request
  with the new settings starts as usual. What it keeps is saved in
  `<app data>/api-keep-ready.json` (0600: the settings, never a key or a
  token), so it is back as soon as its server starts again (a restart, a
  deploy). Like the others, it goes while its account's sign-in has failed,
  and comes back within half a minute of a working turn or a new sign-in.

Measured with `node scripts/spare-check.mjs` (Claude Code 2.1.346, the
version the bridge host bundles; medians of five, docs/BRIDGE.md,
Verification), from opening a new conversation to its first API request:

| Computer | Cold start | Ready process |
|---|---|---|
| Mac (Apple silicon, SSD) | about 0.45 s (250 ms to open, 200 ms more) | about 35 ms (25 ms, 10 ms) |
| Windows 11 (Defender on) | about 1.0 s (280 ms, 720 ms); 3–4 s for the first start in a while | about 0.4 s (110 ms, 300 ms) |

On Windows the first message still costs a ready process about 0.3 s:
what waits for the claim (the folder's context, the session's
registration) runs then.

**Where the time went.** Every answer carries a `Server-Timing` header
(`claude_api::timing`), in milliseconds:

| Phase | What it measures |
|---|---|
| `mc` | Mother Claude's own work: reading the request, finding its conversation, handing the turn over |
| `queue` | waiting for the conversation to end its last turn (only when it waited) |
| `open` | starting or resuming the conversation's Claude Code process (only when one was started), or handing a new one to a [ready process](#ready-processes) (`desc="a ready Claude Code"`) |
| `start` | Claude Code beginning the turn (its `system/init`): a new process's start-up lands here |
| `ttft` | from then to the answer's first event — the API's first byte |
| `gen` | the rest of the answer, thinking included |
| `total` | from the request's arrival to the answer's end |

A streamed answer's header goes out with its first event, so it stops at
`ttft`. Thinking can't be turned off on the Claude 5 models (the API refuses
`disabled`, so Claude Code runs them adaptive): `effort` is what makes an
answer think less.

## Security notes

- The Claude API is a **second consumer of the bridge**, not a second server:
  the same listeners, `ClientContext`, token policies, started gate and
  `MountPolicy` (an `accountOnly` server answers `404` for another account's
  conversation, as everywhere).
- A server's key is a credential for that API server only (never a
  principal of the dashboard's routes, never the dangerous right), kept in
  the secret store; a key a client sends to a server without one — an
  Anthropic key, say — is ignored: never logged, stored or forwarded (only a
  hash prefix tells clients apart).
- Beyond this computer, without a key, only the tool-less Claude API
  answers; everything else needs the key or the desktop's *Open to
  tunnels*.
- Conversations have no Claude Code tools, so a client cannot reach this
  computer's files through one; dangerous actions stay where the bridge puts
  them.
- Nothing is written under a Claude configuration directory by our code:
  transcripts are Claude Code's own; our records live in the clients' folders
  (never inside a config directory).
