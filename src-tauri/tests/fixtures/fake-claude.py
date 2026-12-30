#!/usr/bin/env python3
"""A fake `claude` for Mother Claude's owned-session tests (selected with
MOTHER_CLAUDE_CLI). It speaks the stream-json control protocol the way CLI
2.1.282 does and records everything it receives.

* argv, its pid, a few environment variables and the account part of the
  environment (`account`: CLAUDE_CONFIG_DIR, whether CLAUDE_CODE_OAUTH_TOKEN is
  set and its SHA-256, which override variables are present) are appended to
  `<cwd>/fake-claude.log` as the first JSON line, then every line read from
  stdin as `{"in": …}`.
* `stop|rm|respawn <short>` print a line and exit 0; `logs <short>` prints a
  raw TUI screen (escape sequences, no line feeds).
* `auth status|login` and `setup-token` sign accounts in (see below); they
  never open a browser, and write only into a CLAUDE_CONFIG_DIR inside the
  temp directory.
* Otherwise it answers control requests and runs one scripted turn per user
  message, chosen by the message text (see `run_turn`).
"""
import glob
import hashlib
import json
import os
import queue
import re
import sys
import tempfile
import threading
import time
import urllib.parse
import uuid as uuidlib

ARGS = sys.argv[1:]
LOG = os.path.join(os.getcwd(), "fake-claude.log")
ENV_KEYS = [
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CONFIG_DIR",
    "MOTHER_CLAUDE_TOKEN",
    "MOTHER_CLAUDE_OWNED",
    "MAX_THINKING_TOKENS",
]


def log(obj):
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj) + "\n")


def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def arg(name):
    if name in ARGS:
        i = ARGS.index(name)
        if i + 1 < len(ARGS):
            return ARGS[i + 1]
    return None


def folder_plugin(st, plugin):
    """The plugin.json of a plugin whose marketplace is a folder, and where."""
    name, _, market = plugin.partition("@")
    for m in st["marketplaces"]:
        root = m.get("path", "")
        listing = os.path.join(root, ".claude-plugin", "marketplace.json")
        if m["name"] != market or not os.path.isfile(listing):
            continue
        with open(listing, encoding="utf-8") as f:
            for p in json.load(f)["plugins"]:
                if p["name"] == name:
                    at = os.path.normpath(os.path.join(root, p["source"]))
                    with open(os.path.join(at, ".claude-plugin", "plugin.json"), encoding="utf-8") as g:
                        return json.load(g)
    return None


# `claude plugin …` (CLI 2.1.325's argv and --json shapes; `configure` and a
# folder as a marketplace: 2.1.358). Its state lives only in the file
# FAKE_PLUGINS_STATE names, and only inside the temp directory: a test's,
# never the real configuration. Every call is recorded there with its cwd and
# CLAUDE_CONFIG_DIR.
def fake_plugin(args):
    path = os.environ.get("FAKE_PLUGINS_STATE", "")
    root = os.path.realpath(tempfile.gettempdir())
    if not path or not os.path.realpath(path).startswith(root + os.sep):
        print(json.dumps({"ok": False, "error": "no FAKE_PLUGINS_STATE in the temp directory"}))
        sys.exit(1)
    try:
        with open(path, encoding="utf-8") as f:
            st = json.load(f)
    except (OSError, ValueError):
        st = {"installed": [], "marketplaces": [
            {"name": "claude-plugins-official", "source": "github", "repo": "anthropics/claude-plugins-official"}],
            "calls": []}
    st["calls"].append({"argv": args, "cwd": os.getcwd(), "configDir": os.environ.get("CLAUDE_CONFIG_DIR")})

    def save():
        with open(path, "w", encoding="utf-8") as f:
            json.dump(st, f)

    def opt(name):
        return args[args.index(name) + 1] if name in args and args.index(name) + 1 < len(args) else None

    def fail(msg, **extra):
        save()
        print(json.dumps({"ok": False, "error": msg, **extra}))
        sys.exit(1)

    here = os.path.realpath(os.getcwd())
    sub = args[1] if len(args) > 1 else ""
    if sub == "list":
        # Like the CLI: every installation, a project's with its
        # projectPath; whether it is on is for the folder it runs in.
        installed = []
        for p in st["installed"]:
            entry = {k: v for k, v in p.items() if k != "project"}
            ours_here = p.get("project") == here
            if p["scope"] in ("project", "local"):
                entry["projectPath"] = p.get("project")
                entry["enabled"] = bool(p["enabled"] and ours_here)
            entry["projectEnabled"] = bool(p["scope"] in ("project", "local") and ours_here and p["enabled"])
            installed.append(entry)
        save()
        if "--available" in args:
            print(json.dumps({"installed": installed, "available": [
                {"pluginId": "figma@claude-plugins-official", "name": "figma",
                 "description": "Figma design files", "marketplaceName": "claude-plugins-official", "installCount": 900},
                {"pluginId": "needs-command@claude-plugins-official", "name": "needs-command",
                 "description": "Installed by running a command", "marketplaceName": "claude-plugins-official",
                 "installCount": 5},
                {"pluginId": "postman@claude-plugins-official", "name": "postman",
                 "description": "API testing", "marketplaceName": "claude-plugins-official", "installCount": 400},
            ]}))
        else:
            print(json.dumps(installed))
        sys.exit(0)
    if sub == "marketplace":
        verb = args[2] if len(args) > 2 else ""
        if verb == "list":
            save()
            print(json.dumps(st["marketplaces"]))
            sys.exit(0)
        if verb == "add":
            source = args[3]
            name = os.path.basename(source.rstrip("/").replace(".git", "")) or "market"
            listing = os.path.join(source, ".claude-plugin", "marketplace.json")
            if os.path.isfile(listing):
                with open(listing, encoding="utf-8") as f:
                    name = json.load(f)["name"]
                if any(m["name"] == name for m in st["marketplaces"]):
                    save()
                    print(json.dumps({"outcome": "ok", "marketplace": name, "message": "already on disk"}))
                    sys.exit(0)
            st["marketplaces"].append({"name": name, "source": "github" if "/" in source and not source.startswith("/") else "directory",
                                       "repo" if not source.startswith("/") else "path": source})
            save()
            print("Cloning…")
            print(json.dumps({"ok": True, "marketplace": name}))
            sys.exit(0)
        if verb in ("remove", "rm"):
            name = args[3]
            if not any(m["name"] == name for m in st["marketplaces"]):
                fail(f"Marketplace '{name}' not found")
            st["marketplaces"] = [m for m in st["marketplaces"] if m["name"] != name]
            save()
            print(json.dumps({"ok": True}))
            sys.exit(0)
    if sub == "configure":
        plugin = args[2]
        p = folder_plugin(st, plugin)
        # One that is on for a project is known in that project's folder only.
        if not p or not any(x["id"] == plugin and x["project"] in (None, here) for x in st["installed"]):
            fail(f'No installed plugin has the id "{plugin}".')
        options = p.get("userConfig") or {}
        mine = st.setdefault("options", {}).setdefault(plugin, {})
        if "--values-stdin" in args:
            given = json.load(sys.stdin)
            for k in given:
                if k not in options:
                    fail(f'This plugin has no option "{k}".')
                if given[k].startswith("refuse"):
                    fail(f"The store did not take {given[k]}")
            mine.update({k: v for k, v in given.items() if v})
            save()
            print(json.dumps({"pluginId": plugin, "saved": sorted(given),
                              "unconfigured": [k for k in options if k not in mine]}, indent=2))
            sys.exit(0)
        save()
        print(json.dumps({"pluginId": plugin, "schema": options,
                          "configured": [k for k in options if k in mine],
                          "unconfigured": [k for k in options if k not in mine]}, indent=2))
        sys.exit(0)
    if sub in ("install", "uninstall", "enable", "disable", "update"):
        plugin = args[2]
        scope = opt("--scope") or "user"
        project = here if scope in ("project", "local") else None
        mine = [p for p in st["installed"] if p["id"] == plugin and p["scope"] == scope and p.get("project") == project]
        if sub == "install":
            if plugin.startswith("needs-command@") and opt("--accept-command") != "c" * 64:
                fail("This plugin installs by running a command: confirm it",
                     shownCommand={"command": "npx needs-command-installer --global", "sha256": "c" * 64})
            if mine:
                fail(f"Plugin '{plugin}' is already installed")
            if plugin.startswith("broken@"):
                fail("This plugin is broken")
            theirs = folder_plugin(st, plugin)
            if plugin.endswith("@mother-claude-extensions") and not theirs:
                fail(f"Plugin '{plugin}' not found in its marketplace")
            st["installed"].append({"id": plugin, "version": theirs["version"] if theirs else "1.0.0",
                                    "scope": scope, "enabled": True, "project": project,
                                    "mcpServers": theirs["mcpServers"] if theirs else {"srv": {"type": "http",
                                    "url": "https://mcp.example.com/mcp", "headers": {"Authorization": "Bearer t0ken"}}}})
            save()
            print(json.dumps({"ok": True, "plugin": plugin, "scope": scope}))
            sys.exit(0)
        if not mine:
            fail(f"Plugin '{plugin}' is not installed in scope {scope}")
        if sub == "uninstall":
            st["installed"] = [p for p in st["installed"] if p is not mine[0]]
            if not any(p["id"] == plugin for p in st["installed"]):
                st.get("options", {}).pop(plugin, None)
        elif sub == "update":
            theirs = folder_plugin(st, plugin)
            if theirs:
                mine[0].update(version=theirs["version"], mcpServers=theirs["mcpServers"])
        elif sub in ("enable", "disable"):
            mine[0]["enabled"] = sub == "enable"
        save()
        print(json.dumps({"ok": True, "plugin": plugin, "scope": scope}))
        sys.exit(0)
    fail(f"unknown plugin command: {' '.join(args)}")


# `claude mcp …` (CLI 2.1.358): its servers live in the `.claude.json` of
# CLAUDE_CONFIG_DIR and a project's `.mcp.json`, both only inside the temp
# directory. A server says by its name how it stands: `…-signs-in` needs a
# sign-in until `login` made one, `…-down` fails, `…-denied` is refused as it
# signs in, `…-waits` waits for somebody who never comes.
def fake_mcp(args):
    root = os.path.realpath(tempfile.gettempdir())
    config = os.environ.get("CLAUDE_CONFIG_DIR", "")
    here = os.path.realpath(os.getcwd())
    if not os.path.realpath(config or "/").startswith(root + os.sep):
        print("no CLAUDE_CONFIG_DIR in the temp directory", file=sys.stderr)
        sys.exit(1)
    state = os.environ["FAKE_PLUGINS_STATE"]
    try:
        with open(state, encoding="utf-8") as f:
            st = json.load(f)
    except (OSError, ValueError):
        st = {"installed": [], "marketplaces": [], "calls": []}
    call = {"argv": args, "cwd": os.getcwd(), "configDir": config}
    if "MCP_CLIENT_SECRET" in os.environ:
        call["secret"] = hashlib.sha256(os.environ["MCP_CLIENT_SECRET"].encode()).hexdigest()
    st["calls"].append(call)

    def save():
        with open(state, "w", encoding="utf-8") as f:
            json.dump(st, f)

    save()

    def opt(name):
        return args[args.index(name) + 1] if name in args else None

    def read(path):
        try:
            with open(path, encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    own, shared = os.path.join(config, ".claude.json"), os.path.join(here, ".mcp.json")

    def servers(d, scope):
        if scope == "local":
            d = d.setdefault("projects", {}).setdefault(here, {})
        return d.setdefault("mcpServers", {})

    def change(scope, with_):
        path = shared if scope == "project" else own
        d = read(path)
        with_(servers(d, scope))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            json.dump(d, f)

    verb = args[1]
    if verb == "add":
        name, url = args[-2:]
        scope = opt("--scope") or "local"
        if name in servers(read(shared if scope == "project" else own), scope):
            print(f"MCP server {name} already exists in {scope} config", file=sys.stderr)
            sys.exit(1)
        entry = {"type": opt("--transport"), "url": url}
        if opt("--client-id"):
            entry["oauth"] = {"clientId": opt("--client-id")}
        change(scope, lambda s: s.update({name: entry}))
        print(f"Added {entry['type'].upper()} MCP server {name} with URL: {url} to {scope} config")
        sys.exit(0)
    name = args[-1]
    all_ = {**servers(read(own), "user"), **servers(read(shared), "project"), **servers(read(own), "local")}
    if verb == "get" and name.startswith("plugin:"):
        plugin = next((p for p in st["installed"] if p["id"].split("@")[0] == name.split(":")[1]), None)
        options = (folder_plugin(st, plugin["id"]) or {}).get("userConfig") or {} if plugin else {}
        given = st.get("options", {}).get(plugin["id"], {}) if plugin else {}
        if plugin and all(k in given for k, o in options.items() if o.get("required")):
            print(f"{name}:\n  Status: ✔ Connected\n  Type: stdio")
            sys.exit(0)
    elif name in all_:
        if verb == "remove":
            change(opt("--scope"), lambda s: s.pop(name, None))
            print(f"Removed MCP server {name}")
            sys.exit(0)
        if verb == "get":
            signed = name in st.get("signedIn", [])
            how = ("✘ Failed to connect\n  Issue: ECONNREFUSED: nobody is there" if name.endswith("-down") else
                   "! Needs authentication" if name.endswith("-signs-in") and not signed else "✔ Connected")
            print(f"{name}:\n  Scope: User config\n  Status: {how}\n  Type: http")
            sys.exit(0)
        if verb == "login":
            if not sys.stdin.isatty():
                print("this isn't an interactive terminal", file=sys.stderr)
                sys.exit(1)
            print(f'Starting authentication for "{name}"…\nIf the browser didn\'t open, visit:\n'
                  f"  https://auth.example.com/authorize?state={name}\n\nWaiting for authorization… (^C to cancel)")
            sys.stdout.flush()
            if name.endswith("-waits"):
                time.sleep(60)
            time.sleep(0.4)
            if name.endswith("-denied"):
                print(f"Couldn't complete authentication for \"{name}\": OAuth error: access_denied - no thanks\n")
                sys.exit(1)
            st.setdefault("signedIn", []).append(name)
            save()
            print(f'Authenticated with "{name}". Its tools are now available in Claude Code.')
            sys.exit(0)
    print(f'No MCP server named "{name}". Configured servers: {", ".join(all_)}', file=sys.stderr)
    sys.exit(1)


if ARGS[:1] == ["plugin"]:
    fake_plugin(ARGS)
if ARGS[:1] == ["mcp"]:
    fake_mcp(ARGS)

# Job subcommands run in the server's own cwd: answer them without logging.
if ARGS and ARGS[0] in ("stop", "rm", "respawn"):
    print(f"{ARGS[0]} {ARGS[1] if len(ARGS) > 1 else ''}".strip())
    sys.exit(0)
if ARGS and ARGS[0] == "logs":
    sys.stdout.write("\x1b7\x1b8\x1b[2J\x1b[H\x1b[1mfake\x1b[0m screen\x1b[3;1H❯ ok")
    sys.stdout.flush()
    sys.exit(0)

# Sign-in, per account (docs/ACCOUNTS.md). Only ever touches the directory in
# CLAUDE_CONFIG_DIR when it is inside the temp directory (a test's), never the
# real ~/.claude, whatever the environment says.
SIGNED_IN = ".fake-signed-in"
# A test scripts an account's next `auth login` here, in the account's own
# (temp) directory: {"mode": "ok|code|fail|hang|elsewhere", "email": …,
# "code": …}.
LOGIN_SCRIPT = ".fake-login.json"
# What the CLI (2.1.314) says of a whole code it did not accept.
NOT_ACCEPTED = ("That code wasn't accepted. It may be incomplete, expired, already used, or "
                "from an earlier sign-in attempt. Sign in again to get a new code.")


def in_temp(path):
    try:
        root = os.path.realpath(tempfile.gettempdir())
        return os.path.realpath(path).startswith(root + os.sep)
    except OSError:
        return False


def sign_in_facts():
    """What a test checks about a sign-in's environment, carried in its link
    (never a file): the directory it signs in, BROWSER, a terminal, a token."""
    return {
        "fake_config_dir": os.environ.get("CLAUDE_CONFIG_DIR", ""),
        "fake_browser": os.environ.get("BROWSER", ""),
        "fake_tty": "1" if sys.stdout.isatty() else "0",
        "fake_token": "1" if os.environ.get("CLAUDE_CODE_OAUTH_TOKEN") else "0",
    }


def read_code():
    """A line typed at the code prompt, never echoed (the CLI reads it in
    raw mode). Exits when the terminal closes."""
    try:
        import termios
        fd = sys.stdin.fileno()
        attrs = termios.tcgetattr(fd)
        attrs[3] &= ~termios.ECHO
        termios.tcsetattr(fd, termios.TCSANOW, attrs)
    except (ImportError, OSError, ValueError):
        pass
    line = sys.stdin.readline()
    if not line:
        sys.exit(1)
    return line


# When the CLI says a browser sign-in ends (`loginExpiresAt`, CLI 2.1.348);
# it says none for a token.
LOGIN_EXPIRES_AT = "2027-01-12T15:35:50.235Z"

if ARGS[:2] == ["auth", "status"]:
    token = os.environ.get("CLAUDE_CODE_OAUTH_TOKEN")
    cfg = os.environ.get("CLAUDE_CONFIG_DIR")
    if token:
        status = {"loggedIn": True, "authMethod": "oauth_token", "apiProvider": "firstParty"}
    elif cfg:
        marker = os.path.join(cfg, SIGNED_IN)
        if os.path.exists(marker):
            with open(marker, encoding="utf-8") as f:
                email = f.read().strip()
            status = {"loggedIn": True, "authMethod": "claude.ai", "email": email,
                      "subscriptionType": "pro", "configDirectory": cfg,
                      "loginExpiresAt": LOGIN_EXPIRES_AT}
        else:
            status = {"loggedIn": False, "authMethod": "none", "configDirectory": cfg}
    else:
        status = {"loggedIn": True, "authMethod": "claude.ai", "email": "default@example.test",
                  "subscriptionType": "max"}
    print(json.dumps(status))
    sys.exit(0)
if ARGS[:2] == ["auth", "login"]:
    # The CLI's screens in a terminal (2.1.312): it would run `$BROWSER <url>`
    # (or `open <url>`); this fake opens nothing and only shows the link.
    cfg = os.environ.get("CLAUDE_CONFIG_DIR")
    writable = bool(cfg) and in_temp(cfg) and os.path.isdir(cfg)
    script = {}
    if writable:
        try:
            with open(os.path.join(cfg, LOGIN_SCRIPT), encoding="utf-8") as f:
                script = json.load(f)
        except (OSError, ValueError):
            script = {}
    mode = script.get("mode", "ok")
    email = arg("--email")
    query = {"code": "true", "client_id": "fake", "state": "s2",
             "fake_email": email or "", "fake_console": "1" if "--console" in ARGS else "0"}
    query.update(sign_in_facts())
    host = "https://platform.claude.com" if "--console" in ARGS else "https://claude.ai"
    if mode == "elsewhere":
        host = "https://claude.ai.evil.example"
    url = f"{host}/oauth/authorize?{urllib.parse.urlencode(query)}"
    w = sys.stdout.write
    w("Opening browser to sign in...\r\n")
    w(f"If the browser didn't open, visit: {url}\r\n")
    sys.stdout.flush()
    if mode == "fail":
        w("OAuth error: the sign-in was cancelled\r\n")
        sys.stdout.flush()
        sys.exit(1)
    if mode in ("hang", "elsewhere"):
        time.sleep(600)
        sys.exit(0)
    if mode == "code":
        w("The browser can't return the sign-in to Claude Code automatically. "
          "After you sign in, paste the code shown.\r\n")
        w("Paste code here if prompted > ")
        sys.stdout.flush()
        # As 2.1.314: a code without its `#state` is cut short and it asks
        # again (on the prompt's line); one it does not accept ends it.
        while True:
            typed = read_code().strip()
            code, _, state = typed.partition("#")
            if not code or not state:
                w("Invalid code. Please make sure the full code was copied.\r\n")
                sys.stdout.flush()
                continue
            if typed != script.get("code", typed):
                w(f"Login failed: {NOT_ACCEPTED}\r\n")
                sys.stdout.flush()
                sys.exit(1)
            break
    else:
        time.sleep(0.3)  # the browser round trip
    # Whoever signs in in the browser: the script's, else the one asked for.
    who = script.get("email") or email or os.environ.get("FAKE_LOGIN_EMAIL", "work@example.test")
    if writable:
        with open(os.path.join(cfg, SIGNED_IN), "w", encoding="utf-8") as f:
            f.write(who)
    w("Login successful.\r\n")
    sys.stdout.flush()
    sys.exit(0)
if ARGS[:1] == ["setup-token"]:
    # Ink-like output (2.1.314): bracketed paste on, colours, cursor moves,
    # an OSC 8 link, words placed one by one, then the token.
    mode = os.environ.get("FAKE_SETUP_TOKEN", "token")
    w = sys.stdout.write

    def show_link(attempt):
        url = (f"https://claude.ai/oauth/authorize?code=true&client_id=fake&state=s{attempt}&"
               + urllib.parse.urlencode(sign_in_facts()))
        w("\x1b[?25l\x1b[2K\x1b[G\x1b[2mBrowser didn't open? Use the url below to sign in"
          "\x1b[22m\r\n")
        w(f"\x1b]8;;{url}\x1b\\\x1b[2m{url}\x1b[22m\x1b]8;;\x1b\\\r\n")
        sys.stdout.flush()

    w("\x1b[?2004h")
    show_link(1)
    if mode == "fail":
        w("\x1b[31mOAuth error: the sign-in was cancelled\x1b[39m\r\n")
        sys.stdout.flush()
        sys.exit(1)
    if mode == "hang":
        time.sleep(600)
        sys.exit(0)
    if mode == "code":
        # As 2.1.314: a code cut short (no `#state`) or one it does not
        # accept is an "OAuth error" over "Press Enter to retry."; Enter
        # shows the same link again after the first, a new one after the
        # other. "abc#def" is accepted.
        attempt = 1
        while True:
            w("\x1b[2GPaste\x1b[8Gcode\x1b[13Ghere\x1b[18Gif\x1b[21Gprompted\x1b[30G>\r\r\n")
            sys.stdout.flush()
            # Ink takes a code and its Enter arriving together for pasted
            # text and submits nothing: only a bracketed paste goes in.
            line = read_code()
            while "\x1b[201~" not in line:
                line = read_code()
            typed = line.replace("\x1b[200~", "").replace("\x1b[201~", "").strip()
            if typed == "abc#def":
                break
            code, _, state = typed.partition("#")
            cut_short = not code or not state
            why = ("Invalid code. Please make sure the full code was copied" if cut_short
                   else NOT_ACCEPTED)
            w(f"\x1b[38;5;211mOAuth error: {why}\x1b[39m\r\r\n"
              "\x1b[38;5;153mPress \x1b[1mEnter\x1b[22m to retry. \x1b[39m\r\r\n")
            sys.stdout.flush()
            read_code()
            if not cut_short:
                attempt += 1
                w("\x1b[38;5;153mRetrying…\x1b[39m\r\r\n")
            show_link(attempt)
    token = os.environ.get(
        "FAKE_SETUP_TOKEN_VALUE",
        "sk-ant-oat01-" + "Ab1_" * 20 + "-fakeTokenTail0123456789",
    )
    time.sleep(0.1)
    w("\x1b[32m\u2713 Long-lived authentication token created successfully!\x1b[39m\r\n")
    w("Your OAuth token (valid for 1 year):\r\n")
    w(f"\x1b[33m{token}\x1b[39m\r\n")
    w("\x1b[2mStore this token securely. You won't be able to see it again.\x1b[22m\r\n")
    sys.stdout.flush()
    time.sleep(0.5)
    sys.exit(0)

# The variables an account removes (docs/ACCOUNTS.md D5): which are present.
ACCOUNT_OVERRIDES = [
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
]


def account_env():
    """CLAUDE_CONFIG_DIR's value, and only whether a token is set plus its
    SHA-256 (never the token itself)."""
    token = os.environ.get("CLAUDE_CODE_OAUTH_TOKEN")
    return {
        "configDir": os.environ.get("CLAUDE_CONFIG_DIR"),
        "oauthToken": token is not None,
        "oauthTokenSha256": hashlib.sha256(token.encode()).hexdigest() if token else None,
        "overrides": [k for k in ACCOUNT_OVERRIDES if k in os.environ],
    }


log({"argv": ARGS, "pid": os.getpid(), "env": {k: os.environ.get(k) for k in ENV_KEYS},
     "account": account_env()})

SESSION = arg("--session-id") or arg("--resume") or str(uuidlib.uuid4())
MODE = arg("--permission-mode") or "default"
MODEL = arg("--model") or "claude-fake-1"
if MODEL == "fake-exit":
    # A CLI that ends at startup before it reads anything (a resume it
    # refuses): what is written to it next finds its input closed.
    print("No conversation found with session ID: " + SESSION, file=sys.stderr, flush=True)
    sys.exit(1)
STATE = {"mode": MODE, "started": False, "interrupted": False, "busy": None, "newServer": False,
         # What `get_settings` reports (CLI 2.1.284 shapes).
         "model": MODEL, "effort": arg("--effort"), "ultracode": False,
         "thinking": os.environ.get("MAX_THINKING_TOKENS")}


def model_caps(model):
    """(resolved id, has effort, can run ultracode, has max) like the CLI's
    catalog."""
    m = (model or "").lower()
    if "haiku" in m:
        return "claude-haiku-4-5-20251001", False, False, False
    if "opus" in m:
        return "claude-opus-5-5", True, True, True
    if "sonnet" in m:
        return "claude-sonnet-5", True, False, False
    return model, True, False, True
# The session's MCP servers and their status (a server that failed at start
# connects once reconnected), and the plugins it loaded.
MCP = {"gh": "connected", "figma-mcp-node": "failed"}
PLUGINS = [{"name": "figma", "path": "/fake/plugins/figma", "source": "figma@claude-plugins-official",
            "version": "2.2.157"}]
# Claude Code loads no plugin where the session runs (a `fake-no-plugins`
# file there), as in bare mode or under a policy; else each folder given
# inline (`--plugin-dir`: Mother Claude's own copy, a session's own skills)
# loads, named after it.
NO_PLUGINS = os.path.exists(os.path.join(os.getcwd(), "fake-no-plugins"))


def load_inline(path):
    """One folder, once however often it is given."""
    path = path.rstrip("/\\")
    if not any(p["path"] == path for p in PLUGINS):
        PLUGINS.append({"name": os.path.basename(path), "path": path,
                        "source": os.path.basename(path) + "@inline"})


if not NO_PLUGINS:
    for _i, _arg in enumerate(ARGS[:-1]):
        if _arg == "--plugin-dir":
            load_inline(ARGS[_i + 1])


# What the skills of those folders were when they were last read: Claude Code
# reads them at its start and when it is asked to.
SKILLS = []


def read_skills():
    SKILLS[:] = [
        {"name": p["name"] + ":" + os.path.basename(os.path.dirname(md)),
         "description": "", "argumentHint": ""}
        for p in PLUGINS if p["source"].endswith("@inline")
        for md in sorted(glob.glob(os.path.join(p["path"], "skills", "*", "SKILL.md")))
    ]


read_skills()


def mcp_servers():
    """`mcp_status`'s list, a secret in a config the host must never echo."""
    out = []
    for name, status in MCP.items():
        entry = {"name": name, "status": status, "scope": "user",
                 "config": {"env": {"TOKEN": "secret"}}, "tools": [{"name": "t"}]}
        if status == "failed":
            entry["error"] = "Connection closed: the Figma plugin is not running"
        out.append(entry)
    return out


HELD = []  # user messages received while a turn runs
TASKS = {}
REPLIES = {}  # request_id -> host control_response

inbox = queue.Queue()


def reader():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except ValueError:
            log({"bad": line})
            continue
        # Several sessions can share one cwd (a team): say whose line it is.
        log({"in": obj, "session": SESSION})
        inbox.put(obj)
    inbox.put(None)


threading.Thread(target=reader, daemon=True).start()


def sys_msg(subtype, **fields):
    m = {"type": "system", "subtype": subtype, "uuid": str(uuidlib.uuid4()), "session_id": SESSION}
    m.update(fields)
    out(m)


def ok(rid, resp):
    out({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": resp}})


def err(rid, msg, code=None):
    r = {"subtype": "error", "request_id": rid, "error": msg}
    if code:
        r["error_code"] = code
    out({"type": "control_response", "response": r})


def models_listed():
    """The models the account may choose, in the CLI's words (2.1.358): Fable
    only for an account of its own whose sign-in starts with "max"."""
    levels = ["low", "medium", "high", "xhigh", "max"]
    opus = {"resolvedModel": "claude-opus-5-5", "supportsEffort": True,
            "supportsAdaptiveThinking": True, "supportedEffortLevels": levels}
    out = [
        {"value": "default", "displayName": "Default (recommended)",
         "description": "Opus 5.5 · For complex work", **opus},
        {"value": "haiku", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku"},
        {"value": "opus", "displayName": "Opus", "description": "For complex work", **opus},
    ]
    try:
        with open(os.path.join(os.environ.get("CLAUDE_CONFIG_DIR", ""), SIGNED_IN),
                  encoding="utf-8") as f:
            if f.read().startswith("max"):
                out.append({"value": "claude-fable-5-2", "displayName": "Fable 5.2",
                            "supportedEffortLevels": levels})
    except OSError:
        pass
    out.append({"value": "claude-opus-4-6", "displayName": "Opus 4.6", "overflow": True,
                "supportedEffortLevels": levels[:3]})
    return out


def handle_host_request(obj):
    rid = obj.get("request_id")
    req = obj.get("request") or {}
    sub = req.get("subtype")
    if sub == "initialize":
        # Callbacks the host registers (`hooks`, as the Agent SDK sends them).
        STATE["hooks"] = req.get("hooks") or {}
        ok(rid, {
            "commands": [
                {"name": "compact", "description": "Compact the conversation", "argumentHint": "[instructions]"},
                {"name": "review", "description": "Review changes", "argumentHint": ""},
            ] + SKILLS,
            "models": models_listed(),
            "agents": [{"name": "Explore", "description": "Search"}],
            "current_permission_mode": STATE["mode"],
            "fast_mode_state": "off",
        })
    elif sub == "get_settings":
        resolved, has_effort, can_ultra, has_max = model_caps(STATE["model"])
        effort = STATE["effort"] or "high"
        if effort in ("max", "xhigh") and not has_max:
            effort = "high"  # the CLI runs it as high on such a model
        ok(rid, {"effective": {}, "sources": [], "applied": {
            "model": resolved,
            "effort": effort if has_effort else None,
            "advisor": None,
            "ultracode": STATE["ultracode"] and can_ultra,
            "ultracodeRequested": STATE["ultracode"],
            "ultracodeAvailable": can_ultra,
        }})
    elif sub == "set_max_thinking_tokens":
        STATE["thinking"] = req.get("max_thinking_tokens")
        ok(rid, None)
    elif sub == "get_usage":
        ok(rid, {"session": {}, "subscription_type": "max", "rate_limits_available": True,
                 "behaviors": None, "rate_limits": {
                     "five_hour": {"utilization": 42, "resets_at": "2099-01-01T00:00:00.000000+00:00"},
                     "seven_day": {"utilization": 7, "resets_at": "2099-01-05T00:00:00+00:00"},
                     "amber_cistern": {"utilization": 99}, "spend": {"used": 1}}})
    elif sub == "set_permission_mode":
        if req.get("mode") == "auto":
            err(rid, "Auto mode is not available for this model.", "auto_mode_model")
        else:
            STATE["mode"] = req.get("mode")
            ok(rid, {})
            sys_msg("status", status=None, permissionMode=STATE["mode"])
    elif sub == "set_model":
        STATE["model"] = req.get("model")
        ok(rid, {})
    elif sub == "rename_session":
        ok(rid, {})
    elif sub == "apply_flag_settings":
        settings = req.get("settings") or {}
        if "effortLevel" in settings:
            # Like the CLI: a level that moves, sent without the ultracode
            # key, turns ultracode off; the key alone leaves the level.
            if settings["effortLevel"] != STATE["effort"] and "ultracode" not in settings:
                STATE["ultracode"] = False
            STATE["effort"] = settings["effortLevel"]
        if "ultracode" in settings:
            STATE["ultracode"] = bool(settings["ultracode"])
        ok(rid, None)
    elif sub == "interrupt" and req.get("send_now") is True:
        # Send now (interrupt_send_now_v1): the named waiting message reaches
        # the model at once; this fake stops the running turn for it.
        target = req.get("message_uuid")
        waiting = any(m.get("uuid") == target for m in HELD) if target else bool(HELD)
        log({"send_now": target})
        if not waiting:
            ok(rid, {"still_queued": [m.get("uuid") for m in HELD], "send_now": "nothing_waiting"})
        elif STATE["busy"]:
            ok(rid, {"still_queued": [m.get("uuid") for m in HELD], "send_now": "stopped"})
            STATE["interrupted"] = True
        else:
            ok(rid, {"still_queued": [m.get("uuid") for m in HELD], "send_now": "delivering"})
    elif sub == "interrupt":
        ok(rid, {"still_queued": [m.get("uuid") for m in HELD]})
        if STATE["busy"]:
            STATE["interrupted"] = True
    elif sub == "stop_task":
        tid = req.get("task_id")
        if tid in TASKS:
            del TASKS[tid]
            ok(rid, {})
            sys_msg("task_notification", task_id=tid, status="stopped", output_file="", summary="stopped")
        else:
            err(rid, f"No task {tid}")
    elif sub == "get_context_usage":
        ok(rid, {"totalTokens": 1234, "maxTokens": 200000})
    elif sub == "get_task_output":
        tid = req.get("task_id")
        if tid:
            ok(rid, {"output": f"[{tid}] ready on :3000\n", "total_bytes": 9000, "truncated": True})
        else:
            err(rid, "task_id required")
    elif sub == "mcp_status":
        ok(rid, {"mcpServers": mcp_servers()})
    elif sub == "mcp_reconnect":
        name = req.get("serverName")
        if name not in MCP:
            err(rid, f"Server not found: {name}")
        else:
            MCP[name] = "connected"
            ok(rid, {})
    elif sub == "mcp_toggle":
        name = req.get("serverName")
        if name not in MCP:
            err(rid, f"Server not found: {name}")
        else:
            MCP[name] = "connected" if req.get("enabled") else "disabled"
            ok(rid, {})
    elif sub == "reload_plugins":
        log({"reload": req})
        if req.get("refuse_if_busy") and STATE["busy"]:
            err(rid, "The session is busy, so plugins were not reloaded. Ask again once it is idle.",
                "reload_plugins_busy")
        else:
            added = [a.get("path") for a in req.get("add_plugins") or [] if isinstance(a, dict)]
            # A folder named "adds-server" brings an MCP server, and so do its
            # settings since the message "new server": the next message would
            # re-read the conversation, so a careful reload holds it.
            impact = STATE["newServer"] or any(os.path.basename(p or "") == "adds-server" for p in added)
            if impact and req.get("hold_on_cache_impact"):
                ok(rid, {"commands": [], "agents": [], "plugins": PLUGINS, "mcpServers": mcp_servers(),
                         "error_count": 0, "held": True,
                         "cache_impact": {"mcp_servers_added": ["extra"], "mcp_servers_removed": [],
                                          "lsp_tool_change": False}})
            else:
                STATE["newServer"] = False
                for path in added:
                    load_inline(path)
                    if impact:
                        MCP["extra"] = "connected"
                read_skills()
                ok(rid, {"commands": [{"name": "review"}] + SKILLS, "agents": [], "plugins": PLUGINS,
                         "mcpServers": mcp_servers(), "error_count": 0})
    elif sub == "reload_skills":
        # At any time, a turn running or not (as 2.1.358).
        log({"reloadSkills": True})
        read_skills()
        ok(rid, {"skills": SKILLS})
        sys_msg("commands_changed", commands=[{"name": "review"}] + SKILLS)
    elif sub == "cancel_async_message":
        target = req.get("message_uuid")
        found = any(m.get("uuid") == target for m in HELD)
        HELD[:] = [m for m in HELD if m.get("uuid") != target]
        ok(rid, {"cancelled": found})
    else:
        err(rid, f"Unsupported control request: {sub}")


def process(obj, want=None):
    """Handle one inbound line. Returns True when it is the awaited reply."""
    if obj is None:
        sys.exit(0)
    t = obj.get("type")
    if t == "control_request":
        handle_host_request(obj)
    elif t == "control_response":
        rid = obj.get("response", {}).get("request_id")
        REPLIES[rid] = obj
        return want is not None and rid in want
    elif t == "user":
        HELD.append(obj)
        lifecycle(obj, "queued")
    return False


def lifecycle(msg, state):
    """`command_lifecycle` for one of the host's messages (msg_lifecycle_v1)."""
    if msg.get("uuid"):
        out({"type": "command_lifecycle", "command_uuid": msg["uuid"], "state": state,
             "uuid": str(uuidlib.uuid4()), "session_id": SESSION})


def pump(deadline, want=None):
    """Process input until `deadline`, an interrupt, or all `want` replies."""
    while True:
        if want is not None and all(w in REPLIES for w in want):
            return True
        if STATE["interrupted"]:
            return False
        left = deadline - time.time()
        if left <= 0:
            return False
        try:
            obj = inbox.get(timeout=left)
        except queue.Empty:
            return False
        process(obj, want)


def ask(request, timeout=30.0):
    rid = str(uuidlib.uuid4())
    out({"type": "control_request", "request_id": rid, "request": request})
    pump(time.time() + timeout, want={rid})
    reply = REPLIES.get(rid, {}).get("response", {})
    return rid, reply.get("response") if reply.get("subtype") == "success" else {"error": reply.get("error")}


def text_of(msg):
    content = msg.get("message", {}).get("content")
    if isinstance(content, str):
        return content
    return "".join(b.get("text", "") for b in content or [] if b.get("type") == "text")


def stream_text(text, answered):
    mid = "msg_" + uuidlib.uuid4().hex[:12]
    first = {"type": "stream_event", "event": {"type": "message_start", "message": {"id": mid}},
             "session_id": SESSION, "uuid": str(uuidlib.uuid4()), "parent_tool_use_id": None}
    if answered:
        first["user_message_uuid"] = answered[-1]
        first["user_message_uuids"] = answered
    out(first)

    def ev(e):
        out({"type": "stream_event", "event": e, "session_id": SESSION,
             "uuid": str(uuidlib.uuid4()), "parent_tool_use_id": None})

    ev({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})
    for part in (text[: len(text) // 2], text[len(text) // 2:]):
        ev({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": part}})
    ev({"type": "content_block_stop", "index": 0})
    ev({"type": "message_stop"})
    out({"type": "assistant", "message": {"id": mid, "model": STATE["model"], "role": "assistant",
                                          "content": [{"type": "text", "text": text}]},
         "session_id": SESSION, "uuid": str(uuidlib.uuid4()), "parent_tool_use_id": None})


def result(text, answered, subtype="success", is_error=False):
    r = {"type": "result", "subtype": subtype, "is_error": is_error, "result": text,
         "duration_ms": 1200, "session_id": SESSION, "uuid": str(uuidlib.uuid4())}
    if answered:
        r["user_message_uuid"] = answered[-1]
        r["user_message_uuids"] = answered
    out(r)


BASH_SUGGESTIONS = [
    {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "touch x1 *"}],
     "behavior": "allow", "destination": "localSettings"},
    {"type": "setMode", "mode": "acceptEdits", "destination": "session"},
]


def can_use_tool(tool, tool_input, suggestions=None):
    return {"subtype": "can_use_tool", "tool_name": tool, "display_name": tool, "input": tool_input,
            "description": tool_input.get("description", ""),
            "permission_suggestions": suggestions or [], "tool_use_id": "toolu_" + uuidlib.uuid4().hex[:10]}


def run_turn(msg):
    answered = [msg["uuid"]] if msg.get("uuid") else []
    text = text_of(msg).strip()
    log({"turn": text})
    images = [b for b in msg.get("message", {}).get("content") or [] if isinstance(b, dict) and b.get("type") == "image"]
    if not STATE["started"] and "exit-before-init" in text:
        # Ends after reading the message, before it starts on it.
        print("crashed before the first turn", file=sys.stderr, flush=True)
        sys.exit(1)
    if not STATE["started"] and MODEL == "fake-slow-start":
        # Starts slowly: no turn begins (no system/init) until the test lets
        # it, with a file beside the log, or twenty seconds have passed.
        log({"slowStart": "waiting"})
        gate = os.path.join(os.getcwd(), "fake-slow-start.go")
        deadline = time.time() + 20
        while not os.path.exists(gate) and time.time() < deadline:
            pump(time.time() + 0.05)
    if not STATE["started"]:
        STATE["started"] = True
        sys_msg("init", cwd=os.getcwd(), model=MODEL,
                permissionMode="bypassPermissions" if MODEL == "fake-bypass" else STATE["mode"],
                claude_code_version="9.9.9-fake", capabilities=["interrupt_receipt_v1", "interrupt_send_now_v1"], tools=[],
                plugins=[] if NO_PLUGINS else PLUGINS,
                plugin_errors=[{"plugin": "broken@m", "message": "manifest is not valid JSON"}],
                mcp_servers=[{"name": k, "status": v} for k, v in MCP.items()])
    STATE["interrupted"] = False

    if text in ("hello", "new server") or (not text and images):
        STATE["newServer"] = text == "new server"
        stream_text(f"Hello there ({len(images)} images)", answered)
        result("hello", answered)
    elif text in ("slow", "long"):
        # (`long`: until it is interrupted.)
        STATE["busy"] = True
        stream_text("Working slowly", answered)
        pump(time.time() + (30 if text == "long" else 1.5))
        STATE["busy"] = None
        if STATE["interrupted"]:
            result("[Request interrupted by user]", answered, "error_during_execution", True)
        else:
            result(f"{text} done", answered)
    elif text == "slow-fold":
        # A message sent meanwhile is taken into this turn at its next step,
        # as the CLI does at a tool boundary: started now, answered by this
        # turn's result.
        STATE["busy"] = True
        stream_text("Working through steps", answered)
        pump(time.time() + 0.8)
        for m in list(HELD):
            HELD.remove(m)
            lifecycle(m, "started")
            if m.get("uuid"):
                answered.append(m["uuid"])
        pump(time.time() + 1.2)
        STATE["busy"] = None
        result("folded", answered)
    elif text == "bash":
        _, resp = ask(can_use_tool("Bash", {"command": "touch x1", "description": "Create file x1"},
                                   BASH_SUGGESTIONS))
        log({"decision": resp})
        if resp.get("behavior") == "allow":
            open(os.path.join(os.getcwd(), "x1"), "w").close()
            result("allowed", answered)
        else:
            result("denied: " + str(resp.get("message")), answered)
    elif text == "danger":
        _, resp = ask(can_use_tool("Write", {"file_path": ".claude/settings.local.json", "content": "{}"}))
        log({"decision": resp})
        result("danger " + str(resp.get("behavior")), answered)
    elif text == "ask":
        _, resp = ask(can_use_tool("AskUserQuestion", {"questions": [
            {"question": "Favourite colour?", "header": "Colour", "multiSelect": False,
             "options": [{"label": "Blue", "description": "calm"}, {"label": "Red"}]}]}))
        log({"decision": resp})
        result("answers: " + json.dumps((resp.get("updatedInput") or {}).get("answers")), answered)
    elif text == "plan":
        _, resp = ask(can_use_tool("ExitPlanMode", {"plan": "1. Create the file\n2. Done", "planFilePath": "/tmp/p.md"}))
        log({"decision": resp})
        for p in resp.get("updatedPermissions") or []:
            if p.get("type") == "setMode":
                STATE["mode"] = p.get("mode")
                sys_msg("status", status=None, permissionMode=STATE["mode"])
        result("plan " + str(resp.get("behavior")), answered)
    elif text == "cancel":
        rid = str(uuidlib.uuid4())
        out({"type": "control_request", "request_id": rid,
             "request": can_use_tool("Bash", {"command": "sleep 1", "description": "Nap"})})
        pump(time.time() + 0.5)
        out({"type": "control_cancel_request", "request_id": rid})
        pump(time.time() + 0.3)
        log({"cancel_reply": REPLIES.get(rid)})
        result("cancelled", answered)
    elif text == "cancel-fast":
        # The request and its cancel in ONE write: both lines sit in the
        # host's read buffer together (a hook won the race at once).
        rid = str(uuidlib.uuid4())
        req = {"type": "control_request", "request_id": rid,
               "request": can_use_tool("Bash", {"command": "sleep 1", "description": "Nap"})}
        sys.stdout.write(json.dumps(req) + "\n" +
                         json.dumps({"type": "control_cancel_request", "request_id": rid}) + "\n")
        sys.stdout.flush()
        pump(time.time() + 0.5)
        log({"cancel_fast_reply": REPLIES.get(rid)})
        result("cancelled fast", answered)
    elif text == "elicit":
        _, resp = ask({"subtype": "elicitation", "mcp_server_name": "gh", "message": "Which repo?",
                       "requested_schema": {"type": "object", "properties": {"repo": {"type": "string"}}}})
        log({"decision": resp})
        result("elicited " + json.dumps(resp), answered)
    elif text == "dialog":
        rid1 = str(uuidlib.uuid4())
        rid2 = str(uuidlib.uuid4())
        out({"type": "control_request", "request_id": rid1,
             "request": {"subtype": "request_user_dialog", "dialog_kind": "mystery", "payload": {}}})
        out({"type": "control_request", "request_id": rid2, "request": {"subtype": "frobnicate"}})
        pump(time.time() + 10, want={rid1, rid2})
        log({"dialog": REPLIES.get(rid1), "unknown": REPLIES.get(rid2)})
        result("dialog", answered)
    elif text == "task":
        TASKS["t1"] = True
        sys_msg("task_started", task_id="t1", tool_use_id="toolu_task", description="Explore the repo",
                task_type="local_agent", is_backgrounded=True)
        sys_msg("task_progress", task_id="t1", description="Explore the repo", subagent_type="Explore",
                last_tool_name="Grep", usage={"total_tokens": 900, "tool_uses": 2, "duration_ms": 50})
        result("task started", answered)
    elif text.startswith("write "):
        # A Write the host's PreToolUse callback is asked about first (as CLI
        # 2.1.319 does in every permission mode, `acceptEdits` included).
        path = text[len("write "):].strip()
        callbacks = [cid for m in (STATE.get("hooks") or {}).get("PreToolUse", [])
                     if "Write" in (m.get("matcher") or "Write") for cid in m.get("hookCallbackIds", [])]
        decision = None
        for cid in callbacks:
            tid = "toolu_" + uuidlib.uuid4().hex[:10]
            _, resp = ask({"subtype": "hook_callback", "callback_id": cid, "tool_use_id": tid,
                           "input": {"session_id": SESSION, "cwd": os.getcwd(), "hook_event_name": "PreToolUse",
                                     "permission_mode": STATE["mode"], "tool_name": "Write",
                                     "tool_input": {"file_path": path, "content": "x"}, "tool_use_id": tid}})
            log({"hook": resp, "path": path})
            out_ = (resp or {}).get("hookSpecificOutput") or {}
            if out_.get("permissionDecision") == "deny":
                decision = out_.get("permissionDecisionReason")
                break
        if decision:
            result("denied: " + decision, answered)
        else:
            result("wrote " + path, answered)
    elif text.startswith("call mcp__"):
        # A call of a tool of another app's MCP server: `call <its name>
        # [<its input as JSON>]`. As CLI 2.1.358 does: the host's PreToolUse
        # callback first, in every permission mode — its "ask" has a person
        # asked in each of them —, then its launch's own list, and else as the
        # mode has it.
        tool, _, given = text[len("call "):].strip().partition(" ")
        tool_input = json.loads(given) if given else {"film": 7}
        argv, mode, said = sys.argv, STATE["mode"], None
        for m in (STATE.get("hooks") or {}).get("PreToolUse", []):
            matcher = m.get("matcher") or tool
            plain = re.fullmatch(r"[\w|]+", matcher)
            if tool in matcher.split("|") if plain else re.search(matcher, tool):
                for cid in m.get("hookCallbackIds", []):
                    _, resp = ask({"subtype": "hook_callback", "callback_id": cid,
                                   "input": {"session_id": SESSION, "cwd": os.getcwd(),
                                             "hook_event_name": "PreToolUse", "permission_mode": mode,
                                             "tool_name": tool, "tool_input": tool_input}})
                    said = ((resp or {}).get("hookSpecificOutput") or {}).get("permissionDecision")
        named = argv[argv.index("--allowedTools") + 1].split(",") if "--allowedTools" in argv else []
        if said in ("allow", "deny"):
            behavior = said + ", by the callback"
        elif said is None and tool in named:
            behavior = "allowed at launch"
        elif said is None and mode in ("dontAsk", "auto", "bypassPermissions"):
            behavior = {"dontAsk": "refused, asking nobody", "auto": "a model decides"}.get(mode, "runs unasked")
        else:
            _, resp = ask(can_use_tool(tool, tool_input))
            behavior = (resp or {}).get("behavior")
        log({"tool": tool, "behavior": behavior})
        result("tool " + str(behavior), answered)
    elif text.startswith("bash "):
        # A Bash call as `bash [in <folder>] [ruled] [ask] <command>`: the
        # host's PreToolUse callback first, then `can_use_tool` unless it let
        # the call run (`ask`: all the same). `ruled`: an ask rule in the
        # user's settings has them asked, whatever Claude Code's own check says.
        rest = text[len("bash "):].strip()
        cwd = os.getcwd()
        if rest.startswith("in "):
            cwd, rest = rest[len("in "):].split(" ", 1)
        ruled = rest.startswith("ruled ")
        if ruled:
            rest = rest[len("ruled "):]
        ask_too = rest.startswith("ask ")
        if ask_too:
            rest = rest[len("ask "):]
        tool_input = {"command": rest, "description": "Run it"}
        if rest.startswith("background "):
            tool_input = {"command": rest[len("background "):], "run_in_background": True}
        callbacks = [cid for m in (STATE.get("hooks") or {}).get("PreToolUse", [])
                     if "Bash" in (m.get("matcher") or "Bash") for cid in m.get("hookCallbackIds", [])]
        tid = "toolu_" + uuidlib.uuid4().hex[:10]
        said = None
        for cid in callbacks:
            _, resp = ask({"subtype": "hook_callback", "callback_id": cid, "tool_use_id": tid,
                           "input": {"session_id": SESSION, "cwd": cwd, "hook_event_name": "PreToolUse",
                                     "permission_mode": STATE["mode"], "tool_name": "Bash",
                                     "tool_input": tool_input, "tool_use_id": tid}})
            said = ((resp or {}).get("hookSpecificOutput") or {}).get("permissionDecision")
        behavior = said
        if said is None or ask_too:
            request = can_use_tool("Bash", tool_input)
            request["tool_use_id"] = tid
            behind = re.search(r'\brm\s+-\w+\s+("\$(\w+)"/\S*)', rest)
            if ruled:
                request.update({"decision_reason_type": "rule", "decision_reason_rule_source": "userSettings",
                                "server_policy_ask_only": False})
            elif behind:
                # What Claude Code asks about whatever the permission mode (2.1.358, word for word).
                path, name = behind.groups()
                request.update({"decision_reason_type": "safetyCheck", "decision_reason_code": "wide_removal",
                                "classifier_approvable": False, "suppress_always_allow_rule": True,
                                "decision_reason": (f"Dangerous rm operation on possibly-empty variable path: {path} "
                                                    f"(empty variable can remove everything) in `{rest}` "
                                                    f'(rewrite it as "${{{name}:?}}"/* or use a literal path)')})
            _, resp = ask(request)
            behavior = (resp or {}).get("behavior")
        log({"bash": tool_input["command"], "hook": said, "behavior": behavior,
             "message": (resp or {}).get("message") if said is None or ask_too else None})
        result("bash " + str(behavior), answered)
    elif text.startswith("edit-ask "):
        path = text[len("edit-ask "):].strip()
        _, resp = ask(can_use_tool("Edit", {"file_path": path, "old_string": "a", "new_string": "b"}))
        log({"decision": resp, "path": path})
        result("edit " + str(resp.get("behavior")), answered)
    elif text == "step":
        # One tool step that runs a while (a Bash call), then Claude writes
        # until the turn ends or is interrupted. The real CLI kills a
        # command an interrupt cuts off; this fake notes whether one came
        # while the step ran (`step_cut`).
        STATE["busy"] = True
        mid = "msg_" + uuidlib.uuid4().hex[:12]
        tid = "toolu_" + uuidlib.uuid4().hex[:10]
        out({"type": "assistant", "message": {"id": mid, "model": STATE["model"], "role": "assistant",
                                              "content": [{"type": "tool_use", "id": tid, "name": "Bash",
                                                           "input": {"command": "npm test",
                                                                     "description": "Run the tests"}}]},
             "session_id": SESSION, "uuid": str(uuidlib.uuid4()), "parent_tool_use_id": None})
        deadline = time.time() + 1.0
        while time.time() < deadline:
            if STATE["interrupted"]:
                time.sleep(0.02)
            else:
                pump(deadline)
        log({"step_cut": STATE["interrupted"]})
        out({"type": "user", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": tid, "content": "42 passed"}]},
             "session_id": SESSION, "uuid": str(uuidlib.uuid4()), "parent_tool_use_id": None})
        if not STATE["interrupted"]:
            pump(time.time() + 3.0)
        STATE["busy"] = None
        if STATE["interrupted"]:
            result("[Request interrupted by user]", answered, "error_during_execution", True)
        else:
            stream_text("All 42 tests pass", answered)
            result("step done", answered)
    elif text == "fail":
        result("API Error: overloaded", answered, "error_during_execution_api", True)
    elif text == "limits":
        # What the CLI emits when a window's rounded percentage moves.
        out({"type": "rate_limit_event", "session_id": SESSION, "uuid": str(uuidlib.uuid4()),
             "rate_limit_info": {"status": "allowed_warning", "rateLimitType": "five_hour",
                                 "resetsAt": 4070908800, "isUsingOverage": False,
                                 "unifiedWindows": {
                                     "five_hour": {"utilization": 0.424, "resetsAt": 4070908800},
                                     "seven_day": {"utilization": 0.07, "resetsAt": 4071254400}}}})
        stream_text("limits", answered)
        result("limits", answered)
    elif text.startswith(("[Question from the ", "[Message from the ", "[Started by the ")):
        # Another session (or a ChatGPT conversation) through Mother Claude's
        # `session_*` tools: the answer repeats what it was asked (after the
        # attribution line).
        asked = text.split("\n\n", 1)[-1].strip()
        if asked in ("slow", "long"):
            STATE["busy"] = True
            pump(time.time() + (30 if asked == "long" else 1.5))
            STATE["busy"] = None
            if STATE["interrupted"]:
                result("[Request interrupted by user]", answered, "error_during_execution", True)
                return
        reply = "You asked: " + asked
        if "new in version" in asked:
            reply = "Version 6.29 adds colour labels for tasks."
        stream_text(reply, answered)
        result(reply, answered)
    else:
        stream_text("ok", answered)
        result("ok", answered)


while True:
    if HELD:
        msg = HELD.pop(0)
        lifecycle(msg, "started")
        run_turn(msg)
        continue
    obj = inbox.get()
    if obj is None:
        sys.exit(0)
    if obj.get("type") == "user":
        run_turn(obj)
    else:
        process(obj)
