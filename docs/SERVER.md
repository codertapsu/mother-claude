# Mother Claude's HTTP API on a Linux server

`mother-claude-server` is Mother Claude's server without the desktop app:
the [HTTP API](BRIDGE.md) and [the Claude API](CLAUDE-API.md) answered by
Claude Code, on a Linux computer nobody sits at. It runs in a Docker
container, listens on **127.0.0.1 only** (the API on `5612`, its own
dashboard API on `6725`), and a tunnel or a reverse proxy on that computer
is what makes it reachable from elsewhere. It has no window, tray,
dashboard, Machines or browser extension; everything else the API does, it
does the same way.

It is built for linux/amd64 from a commit (`scripts/server/build.sh`) and
put on the server with `scripts/server/deploy.sh`. Its data lives in a
Docker volume: Claude Code's config directory (`/home/mc/.claude`) and
Mother Claude's data folder (`/home/mc/.local/share/motherclaude`: the
sign-in's record and token, the API's key, the clients' conversations).

## What it needs

- Linux on x86-64 with Docker.
- About 60 MB of memory idle, and about 50 MB more for each Claude Code
  process an open conversation or a ready one keeps. Measured with a fake
  model on a 2-vCPU server: 142 MB and 9 % of one CPU at one read in flight
  (15 reads a minute), 364 MB and 27 % at four in flight (57 a minute). A
  real conversation's process grows to about 130 MB. The container is
  capped at 1 GB and one CPU by default.
- A Claude account to sign it in with (below).

## Building and deploying

On the Mac, from a commit (uncommitted changes are not in the image):

```bash
scripts/server/build.sh                         # mother-claude-server:<sha>
GROUP_CLIENTS_BY=header scripts/server/deploy.sh root@server
```

`deploy.sh` streams the image over SSH (`docker save | docker load`),
writes the container's settings at the first deploy (below), stops the
container it replaces, keeps it as `<name>-previous`, starts the new one
on the same volume and waits until its API runs. It then prints the
listeners — only `127.0.0.1:5612` and `127.0.0.1:6725` — and fails unless
the API groups its clients as the settings say and
`mother-claude-server status --check` passes. It touches nothing else on
the server — no prune, no other container, no restart of Docker. It runs
only images that carry `mother-claude-server`'s commands (the label
`dev.motherclaude.server-commands`), and never asks an older one's binary
anything: that would start a second server on the same data.

| Setting | Default | |
|---|---|---|
| `NAME` | `mother-claude-api` | The container |
| `VOLUME` | `NAME` | Its data; kept across updates |
| `GROUP_CLIENTS_BY` | `none` | How the Claude API tells clients apart (`none`, `ip`, `key`, `user`, `header`), written into the settings at the first deploy |
| `MEMORY`, `CPUS` | `1g`, `1` | The container's caps |

### Settings

The container's environment is `~/<NAME>/server.env` on the server (0600),
written by the first deploy and kept by every later one; edit it there and
deploy again. A deploy never takes a setting away.

```
MOTHER_CLAUDE_BRIDGE_AUTOSTART=1
MOTHER_CLAUDE_API_SPARES=1
MOTHER_CLAUDE_BRIDGE_CWD=/home/mc/work
MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY=header
```

The API starts with the container (`AUTOSTART`) and groups its clients as
`GROUP_CLIENTS_BY` says after every restart ([BRIDGE.md](BRIDGE.md#starting-it)).
`API_SPARES` is how many Claude Code processes it keeps ready for new
conversations ([CLAUDE-API.md](CLAUDE-API.md#ready-processes)). For an
application with sparse traffic, two more are worth adding:

```
MOTHER_CLAUDE_API_KEEP_READY=xiangqi-solver
MOTHER_CLAUDE_API_IDLE_CLOSE=xiangqi-solver=30m
```

And one for an application that sends its users' pictures: what it deletes
(`DELETE /v1/conversations/{id}`) then goes for good, the transcript and
Claude Code's copies of the pictures
([CLAUDE-API.md](CLAUDE-API.md#deleting-a-conversations-files)):

```
MOTHER_CLAUDE_API_DELETE_FILES=1
```

Without it they stay in the volume until somebody deletes them: Claude Code's
own clean-up of old conversations never runs on such a server. `status` says
what is still being deleted, and `status --check` fails when that takes more
than an hour.

Claude Code's temporary files are in the volume too (`/home/mc/tmp`), so
deleting a conversation finds its pictures after an update as well. What is
left there of a conversation that is gone goes once a day. An image from
before v0.24.0 had them in the container instead (`/tmp`): they go with that
container, which stays as `<name>-previous` until the deploy after.

`KEEP_READY` keeps one process ready at all times for the clients in that
folder (`X-Client-Id: xiangqi-solver/…`), with their latest settings, and
starts it again after every restart; `IDLE_CLOSE` keeps their idle
conversations open 30 minutes instead of 10. Count what that holds against
the container's `MEMORY`: each open conversation and each ready process is
a Claude Code process, and a server keeps up to 8 conversations open. With
a process kept ready, `API_SPARES=0` is enough, and a server with few
clients may keep fewer open:

```
MOTHER_CLAUDE_API_SPARES=0
MOTHER_CLAUDE_API_MAX_OPEN=5
```

Past that many, the one used longest ago is closed; its next request
resumes it from its transcript. Any other variable of
[BRIDGE.md](BRIDGE.md#where-it-listens) goes here too.

### Updating and going back

Build and deploy again: the volume keeps the sign-in, the key and the
conversations. If the new one is not ready, put the one before back:

```bash
scripts/server/deploy.sh root@server --rollback
```

The container a deploy replaces is kept, stopped, until the next deploy,
which removes it and its image.

## Signing in

The server uses one Claude account's sign-in, for a time you choose. Sign
it in from any computer:

```bash
ssh -t root@server docker exec -it mother-claude-api mother-claude-server login
```

It asks how, and for how long:

1. **In a browser** (the default): Claude Code shows a link; open it on
   your computer, sign in to the account the server should use, and paste
   the code back. Claude Code keeps that sign-in on the server until its
   own end, 30 days after it (Claude Code 2.1.348; using it does not move
   it): `login` warns when the time you choose goes past it, and `status`
   shows it. When it is signed in already (an earlier `login`, or a plain
   `claude auth login`), you may keep that sign-in and only set its time.
2. **With a token**: run `claude setup-token` on a computer signed in to
   that account and paste the token (it is not shown as you type, and is
   kept in the server's data folder, 0600).

Then the time: `10m` to `365d` — `12h`, `1d`, `7d` (the default), `30d`.
Both questions can be answered up front:
`mother-claude-server login --token --for 1d`, or a token from a file:
`docker exec -i … mother-claude-server login --token --for 7d < token`.
A new browser sign-in needs the terminal (`ssh -t`, `docker exec -it`) to
paste its code into; without one, `login` refuses it. While it runs,
Claude Code listens on a loopback port for the browser's answer.

**At that time the server signs out on its own**: a token is deleted, a
browser sign-in signed out (`claude auth logout`). Within 30 seconds the
server lets go of what still holds it: the processes kept ready, and each
open conversation as soon as it is idle (its next request resumes it).
Until you sign in again, requests are answered that Claude is not signed
in. One sign-in at a time: a browser sign-in deletes a stored token, and
a token sign-in signs Claude Code's own sign-in out.

> **A token outlives the server's time.** `claude setup-token` makes a
> token Anthropic keeps valid for a year, and Claude Code 2.1.346 has no
> way to ask for less or to revoke one token. The time you choose is how
> long *this server* keeps and uses it; a copy taken from the server before
> then would work for the rest of the year. Prefer the browser sign-in: its
> credentials are made on the server and never leave it, and signing out
> removes them.

```bash
docker exec mother-claude-api mother-claude-server status    # the sign-in, its time, its end, the API
docker exec mother-claude-api mother-claude-server logout    # sign out now
```

`status --check` is for a watcher: it exits 1 when Claude is not signed
in, its sign-in has ended or a turn could not sign in since (sign in
again), Claude refuses the account's turns (below), or the API does not
run with a key. It asks no model and uses no plan usage.

A sign-in can be valid while Claude refuses to serve it: a subscription
with a payment past due, an account on hold. The API then answers each
request `403 permission_error` in Claude Code's words, and `status` shows
the refusal the server saw on its last turn until a turn works again
(`status --check` fails meanwhile). Pay, or sign in to another account.

A plain `claude auth login` in the container works too, with no time: the
server then uses it until someone signs it out.

## The API's key

Every request carries the server's key (`x-api-key` or a bearer), on this
computer too. Set or change it from a file, never on a command line:

```bash
docker exec -i mother-claude-api mother-claude-server start-api < api-key
```

It keeps how the API runs (its grouping among the rest) and is kept in the
volume: an update or a restart starts the API with it again.

## What runs where

| Path in the container | |
|---|---|
| `/usr/local/bin/mother-claude-server` | The server and its commands |
| `/opt/mother-claude/sidecar` | The HTTP API's host and the Agent SDK; `claude` is its Claude Code |
| `/home/mc` (the volume) | `.claude` (Claude Code's), `.local/share/motherclaude` (Mother Claude's), `work` (the conversations' folder) |

The container runs as `mc` (uid 10001) with no capabilities, under `tini`,
on the host's network (so `127.0.0.1` is the server's own loopback).
