# Plugins

Claude Code's plugins add skills, slash commands, agents, hooks and MCP
servers. Beside them Anthropic's directory lists two more kinds of things, and
people call all of them plugins:

| Kind | What it is | Who has it | How Claude Code gets it |
|---|---|---|---|
| **Plugin** | a package for Claude Code | a marketplace | `claude plugin install` |
| **Connector** | a service on the internet (a remote MCP server: Notion, Slack, …) | Anthropic's directory | `claude mcp add` |
| **Desktop extension** | a program for this computer made for the Claude app (an `.mcpb` file: Blender, …) | Anthropic's directory | as a plugin of Mother Claude's own marketplace |

Mother Claude shows and changes them in two places:

- **Plugins** (sidebar, *Manage*): what is installed and where it is on,
  everything that can be added in one search, and the marketplaces. Changes are
  the desktop's.
- A running session's **Info** tab: its MCP servers (with *Reconnect* and
  *Turn off / on*) and its plugins (with *Reload plugins* and *Add a plugin
  folder to this session…*).

Mother Claude never writes Claude Code's settings itself: every change is
one `claude plugin …` or `claude mcp …` run by Claude Code on an explicit
action from the desktop, and a session's reload or reconnect is a control
request to the session (owned sessions) or `/reload-plugins` typed into its
tmux pane.

## Where a plugin is on

| Scope | Where Claude Code saves it | Who gets it |
|---|---|---|
| `user` (*Everywhere*) | the account's `settings.json` | every session of that account |
| `project` (*One project, for everyone*) | `<project>/.claude/settings.json` | whoever works on the project and has the file |
| `local` (*One project, only you*) | `<project>/.claude/settings.local.json` | this computer only |

The project scopes run the CLI in the project's folder (`check_project`:
an existing folder, never inside a configuration directory). `claude plugin
list --json` names every project's own plugins wherever it runs (with their
`projectPath`, served as `project`), but says whether one is on only for the
folder it runs in: such a plugin's `enabledKnown` is true only when the list
was read in its project (*Show a project*), and a change of it runs in its
own project's folder. A directory
account manages its own directory: the CLI runs with that account's
environment (`accounts::AccountEnv`, `CLAUDE_CONFIG_DIR`); a token account
shares the Default's. Plugins from claude.ai (`synced`) and managed ones are
shown read only.

## The routes

Reading is for any signed-in caller; changes are `DesktopOnly` and local
(`ctx.local`). Each change is audited (`plugins.install`, `plugins.uninstall`,
`plugins.enable`, `plugins.disable`, `plugins.update`,
`plugins.marketplace.add|remove`, `plugins.connector.add|remove|signin`,
`plugins.extension.add|change`) with the name and the scope, never a project's
path or a folder's, a connector's address, a setting, or what signs in to a
marketplace's address (`source_to_tell`).

| Route | What |
|---|---|
| `GET /api/plugins?account=&project=` | `{installed, connectors, marketplaces, project}` — `claude plugin list --json` (in the project's folder when given), the remote servers of Claude Code's settings (below) and `claude plugin marketplace list --json` |
| `GET /api/plugins/available?q=&kind=&account=&again=` | `{plugins, total, catalog, kinds, directory}` — `claude plugin list --json --available`, cached 10 min per account, and the directory (below), searched together, at most 60; each has a `kind`: `plugin`, `connector`, `extension`. `again`: ask at once for a directory that could not be read just now |
| `POST /api/plugins/install {plugin, scope?, project?, account?, acceptCommand?}` | `claude plugin install <id> --scope <s> --json [--accept-command <sha256>]` |
| `POST /api/plugins/uninstall` · `/enabled {enabled}` · `/update` | `uninstall`, `enable`/`disable`, `update` the same way |
| `POST /api/plugins/marketplaces {source}` | `claude plugin marketplace add <source> --scope user --json` |
| `DELETE /api/plugins/marketplaces/{name}` | `claude plugin marketplace remove <name> --json` |
| `POST /api/plugins/reload {account?, force?}` | every owned session between turns reloads (below) → `{reloaded, held, busy, failed}`; `account`: only the ones with its plugins (the Default's are its token accounts' too); `force`: also the `held` ones, whose next message then re-reads their conversation |

Claude Code takes something away from a project only in the project's folder.
Where that is gone nothing runs, and the answer is `422 project_gone` with the
way out: an empty folder in its place will do (verified on CLI 2.1.358).

A plugin id is `name` or `name@marketplace` (`[A-Za-z0-9._-]`, never
starting with `-` or `.`); a marketplace source is a GitHub `owner/repo`
(optionally `#ref`), an `https://`, `ssh://` or `git@` URL, or an existing
absolute path — never `http://`, never anything that reads as an option.

**A marketplace's command.** Some marketplaces install a plugin by running a
command (or fetch it through a helper command). Without a terminal the CLI
refuses and reports the command with its SHA-256 (`shownCommand`). The
server answers `409 confirm_command {command, sha256}`; the install sheet
shows the command, and only *Run it and install* sends the same request
again with `acceptCommand: <sha256>` (`--accept-command`), which the CLI
honours for exactly that command.

Mother Claude's own plugin and marketplace (`mother-claude@mother-claude-local`)
answer `409 plugin_is_ours`: they are installed and removed in *Sessions
started elsewhere*.

A plugin's MCP servers are shown as name, kind and host (an http server) or
program name (a stdio server) — never headers, environment values, arguments
or credentials in a URL.

**What takes its time answers meanwhile** (`server::late`). A window on a Mac
gives up a request it hears nothing of for a minute, and cloning a marketplace
or getting 200 MB takes longer. After 15 seconds such an answer begins as a
`200` with a space every 10 seconds, then the JSON; an error by then comes as
`{"lateError": {"status", "error"}}`, which the page's client turns back into
the error it is. A change goes on when its window is closed; a download that
nobody waits for ends.

## The directory

`claude plugin list --available` holds what works as a plugin of Claude Code
(on 2026-12-26: 7,708 of the marketplaces). The directory on claude.ai also has
1,184 connectors and 132 desktop extensions, which it never names: a search of
the marketplaces alone does not find Blender's.

`claude::plugins::directory` reads both kinds from Anthropic's public
directory (`https://api.anthropic.com/api/directory/servers?type=remote|local`,
500 at a time): four requests without an account, and nothing in them about the
person. The list is held in memory for six hours and searched on this computer,
so what somebody types never leaves it. A search waits for it 8 seconds at
most (`directory: "reading"`: the page searches again by itself). When it
cannot be read, an older one is used and the page says so (`"unreachable"`,
with *Try again*); plugins are found all the same. Nothing is asked before the
app turned it on (`enable_for_real`): tests name a stand-in.

A search weighs the name first (it is that, starts with it, has all of it),
then whether it works here, then how much it is used, each among its own kind:
plugins count installs, the directory counts something else. What Claude Code
cannot have by itself on this computer is found too, and marked (`worksHere`):
a connector listed for the Claude apps only, an extension made for another
system (some are listed once for each).

| Route | What |
|---|---|
| `GET /api/plugins/directory/{id}` | everything about one entry, for the window that adds it |
| `GET /api/plugins/directory/{id}/releases` | an extension's releases on GitHub (desktop) |

## Connectors

`claude::plugins::connectors`. Each change is one run of Claude Code's own
commands (verified on CLI 2.1.358):

| Route (desktop) | What runs |
|---|---|
| `POST /api/plugins/connectors {id, scope?, project?, account?, url?, fields?, clientId?, clientSecret?}` | `claude mcp add --transport http\|sse --scope <s> [--client-id <id>] [--callback-port <n>] [--client-secret] <name> <address>` |
| `POST /api/plugins/connectors/remove {name, scope?, …}` | `claude mcp remove --scope <s> <name>`; Claude Code forgets its sign-in too |
| `POST /api/plugins/connectors/check {name, …}` | `claude mcp get <name>`: it connects to that one alone → `connected`, `needsSignIn`, `waitsForYou`, `failed` (with why) |
| `POST` · `GET` · `DELETE /api/plugins/connectors/sign-in` | start, look at, stop a sign-in (below) |

- **Its address** is the directory's: the one it has, or the one its command
  for Claude Code names (some services have another for it). Where a service has
  one for each region, the person picks; where it is their own (`n8n`,
  Snowflake), what they type must be `https` and fit the pattern the directory
  gives; parts of an address (a workspace's name) are letters, digits, `-`,
  `_` and `.`. Nothing else ever becomes an address.
- **An OAuth client.** A few services accept only a client they know: the
  directory's command names it with its port (Slack), or the person has one of
  their own. A client's secret goes to Claude Code in its environment
  (`MCP_CLIENT_SECRET`), never as an argument, and is kept by it.
- **Its name** is the one the directory's command gives, else made from the
  title; one that is taken, by a program too, gets a number.
- **Where it is on**: `user`, `project` (the project's `.mcp.json`: in a
  terminal Claude Code asks each person once before it uses it) or `local`,
  which Claude Code files under the top of the project's repository (for a
  worktree the main checkout's; `connectors::filed_under`).
- **149 connectors are not listed for Claude Code** (Airtable, Docusign, …:
  their sign-in knows the Claude apps only). The window says so and leads to
  claude.ai: connectors of a Claude account come to Claude Code by themselves.
- **What is configured** is read from `.claude.json` (`mcpServers`, and a
  project's under `projects`) and the project's `.mcp.json`, remote ones only,
  and served as name and host: an address or a header can hold a key.

**Signing in** (`plugins::signin`) runs `claude mcp login <name>`, which wants
a terminal: it gets one nobody sees (`plugins::terminal`). Claude Code opens the
service's page in the browser, waits for the answer and keeps the sign-in. The
window shows how it goes and the page's address, to copy when no page opened.
One at a time (`409 sign_in_running`: *End the other sign-in*); it ends with
Claude Code (exit code 0: signed in) or after ten minutes. Closing the window
leaves it running.

## Desktop extensions

`claude::plugins::extensions`. An `.mcpb` (or `.dxt`) file is a zip with a
program that is an MCP server and a `manifest.json` that says how to start it
and what to ask for. Claude Code can run it too, as a plugin; the directory
gives the files to the Claude app only.

### Where its files come from

1. **The Claude app on this computer** has it unpacked under `Claude
   Extensions/<id>/` in its data folder (macOS `~/Library/Application
   Support/Claude`, Windows `%APPDATA%\Claude` or, for the app from the Store,
   its package's `LocalCache\Roaming\Claude`): copied, links left out. The
   window opens the extension's page there
   (`https://claude.ai/desktop/directory/<id>`) and notices when it is
   installed.
2. **A release on GitHub**, for the ones whose repository is there and has the
   file in a release (68 of 132): the version the directory lists is offered
   first, a newer one is marked as such. The repository is the directory's,
   the release and file GitHub's own answer, and what comes must have the
   SHA-256 GitHub gives (one it gives none for is `unchecked`, and the window
   says so). Only `api.github.com`, `github.com` and `*.githubusercontent.com`
   are asked, over HTTPS.
3. **A file** the person chose (sent as the request's body, straight to disk).

A file that calls itself something else than the entry it was got for is
`unlike` it (a repository may publish more than one): shown with a warning, and
not kept as that entry's.

Whichever it is, it is unpacked into a folder of its own (`reading/`), held for
half an hour and **shown before anything is added**: what runs, what it needs
and whether that is here, its tools, its settings. A program that is missing is
looked for again when the person says they installed it, also in the folders its
installer added to their `PATH` meanwhile (`proc::look_for_new_folders`: what
starts from then on has them too). A name that would leave the
folder or that another system reads as something else is refused; 100,000 files
and 2 GB at most, a file of 700 MB.

### How an extension becomes a plugin

```text
<app data>/extensions/.claude-plugin/marketplace.json   mother-claude-extensions
<app data>/extensions/extensions.json                   what is known of each (0600)
<app data>/extensions/plugins/<name>/.claude-plugin/plugin.json
<app data>/extensions/plugins/<name>/bundle/…           its files
<app data>/extensions/reading/…                         read, not added
<app data>/extensions/before/<name>/…                   the older version while it is replaced
```

`manifest.rs` writes the line that starts it into `plugin.json`, as the Claude
app would fill it in, with the differences made good:

- the system's own way (`platform_overrides`), `${__dirname}`, `${HOME}`,
  `${DOCUMENTS}` … are filled in; a name only the Claude app knows is refused;
- Claude Code starts it in the session's folder and does not heed a plugin's
  `cwd`: a path of the extension's own is written whole, and `uv` is told its
  folder (`--directory`);
- a setting that was not filled in is left out, with the option before it;
- a **secret** (marked so, or named like one) is never in the file: it is a
  `userConfig` of the plugin that names it. Its value goes to `claude plugin
  configure <plugin> --values-stdin` on the standard input (in the project's
  folder for one that is on for a project only: elsewhere Claude Code does not
  know it), and Claude Code keeps it in its own store, for each account. Mother
  Claude does not keep it. Claude Code has no way to delete one alone (it passes
  over an empty value): they go when the extension is removed from the account,
  and the window says so. A default the extension names for a secret is the
  option's own, so an account that gave none has it too. The other settings are
  one set for every account;
- `python` and `python3` are called what they are called here; on Windows
  `npx` runs through `cmd /c`, and an argument that would mean something to
  the command prompt is refused.

Then `claude plugin marketplace add <folder>` and `claude plugin install
<name>@mother-claude-extensions`. Claude Code runs a folder's plugin **in
place** (2.1.358): one copy serves every account, and changed settings need no
new install. When Claude Code refuses it, or a secret of it, everything is put
back: the files, the settings, the list, and the plugin where it was new. An
older version that cannot be put back at once (a session on Windows uses the
files) waits in `before/` until it can (`Place::put_back`), also after a crash
(`Place::tidy`). Last, `claude
mcp get plugin:<name>:server` in a trusted folder says whether it starts.

| Route (desktop) | What |
|---|---|
| `POST /api/plugins/extensions/read {from: "claudeApp", id}` · `{from: "github", id, tag, file}` | get the files, say what it is |
| `POST /api/plugins/extensions/file?id=` | the same for a chosen file (the body) |
| `GET /api/plugins/extensions/read` | how far it is |
| `GET` · `DELETE /api/plugins/extensions/read/{read}` | what was read, looked at again (the program it needs may be here by now); not wanted any more |
| `POST /api/plugins/extensions {read \| name, settings, scope?, project?, account?}` | add it, or put a newer version in its place (without a scope: where the account has it) |
| `GET /api/plugins/extensions/{name}?account=&again=` · `PUT …/{name}` | its settings; a secret is only said to be there, and stays when it is not given. `again`: the program it needs is looked for now |

It goes everywhere (`user`) or to one project only for this person (`local`);
never `project`, whose shared file would name a folder nobody else has. Turning
it off and on and removing it are the plugin routes; its files go once no
account has it any more, and the marketplace with the last one. *Update…* shows
when the directory lists a later version than the one that is here.

## A session's plugins and MCP servers

| Route | Owned session | Elsewhere |
|---|---|---|
| `GET /api/sessions/{id}/mcp` | `mcp_status` → `{servers:[{name, status, scope, source, error, tools}]}` (never a server's config) | `409` |
| `POST /api/sessions/{id}/mcp/reconnect {server}` | `mcp_reconnect {serverName}`, then the servers | `409`: type `/mcp` in it |
| `POST /api/sessions/{id}/mcp/enabled {server, enabled}` | `mcp_toggle` — this session only | `409` |
| `GET /api/sessions/{id}/plugins` | `{plugins, errors, known, reload: "control"}` from `system/init` (or the last reload) | `reload: "tmux"` or `"none"` |
| `POST /api/sessions/{id}/plugins/reload {force?}` | `reload_plugins {refuse_if_busy, hold_on_cache_impact}` | tmux: `/reload-plugins` typed; else `409` |
| `POST /api/sessions/{id}/plugins/add {path}` | `reload_plugins {add_plugins:[{type:"local", path}]}` — the dangerous right, audited | `409` |

Verified on CLI 2.1.325: `reload_plugins` with `refuse_if_busy` refuses
while a turn runs or work is queued ("The session is busy, so plugins were
not reloaded"); with `hold_on_cache_impact`, a reload that would change the
session's MCP servers or LSP tools — so its next message re-reads the whole
conversation, uncached — is held and answered `held: true` with
`cache_impact {mcp_servers_added, mcp_servers_removed, lsp_tool_change}`.
The Info tab says what would change and offers *Reload anyway* (`force`).
Verified on 2.1.358: a running session notices changed settings within half a
second, and asked sooner it reads the old ones, so *Reload in running
sessions* waits until two seconds after the last change
(`Catalogs::settled`). A connector that was removed stays in a session until
that starts again.

`add_plugins` loads a plugin folder into that process until it ends (like
`--plugin-dir` at launch); the folder must hold `.claude-plugin/plugin.json`
or a plugin's folders (`skills`, `commands`, `agents`, `hooks`) or
`.mcp.json`.

*Reconnect* is the answer to an MCP server that failed at start because what
it talks to was not running yet (a Figma plugin opened after the session
started): `mcp_reconnect` connects it without restarting the session.

A paired computer reaches these session routes through the Machines proxy
(`routes::peer_route_grant`: reading with `view`, the rest with `control`;
adding a folder also needs the dangerous right, intersected there). The
plugin manager itself is each computer's own.

## Tests

`tests/plugins.rs` drives the manager, the connectors and the extensions
(against stand-ins for the directory, GitHub and the Claude app) and `tests/owned.rs`
(`an_owned_sessions_mcp_servers_reconnect_and_its_plugins_reload`) a
session, both against the fake CLI (`tests/fixtures/fake-claude.py`): its
`plugin …` and `mcp …` commands keep their state in the one temp file
`FAKE_PLUGINS_STATE` names, and refuse to run without it. No test runs the
real `claude plugin` against a real configuration.

Two run by hand. `live_an_extension_and_a_connector_work_in_claude_code` adds
a real extension from GitHub and a real connector with the real Claude Code, in
a configuration of its own, and sends no message. `real_bundles_are_understood`
reads every `.mcpb` below the folder `MC_BUNDLES` names, on every system's
terms, and starts none.
