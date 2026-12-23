#!/usr/bin/env python3
"""A fake `codex` for Mother Claude's ChatGPT tests. It speaks the
`codex app-server` protocol the way Codex 0.180 does (its messages follow the
schema `codex app-server generate-json-schema` writes) and never touches the
network, a browser or the real `~/.codex`.

A test starts it through a wrapper script of its own that sets
FAKE_CODEX_DIR (tests/chatgpt.rs `Fake`), so tests can run side by side:

* `options.json`: what it plays, read at each start —
  `version`; `account` (null: signed out); `limits` (the answer of
  `account/rateLimits/read`); `login`: `ok`, `fail`, `wait` or `badLink`;
  `refuse`: {method: message}; `silent`: [methods it never answers];
  `crash`: the method it ends at; `startError`: ends at once with this.
* `log.jsonl`: `{"start": {argv, env, cwd}}`, then each line it read
  (`{"in": …}`) and wrote (`{"out": …}`).
* `home/`: its CODEX_HOME.
"""
import json
import os
import sys
import threading
import time
import uuid

DIR = os.environ.get("FAKE_CODEX_DIR") or sys.exit("FAKE_CODEX_DIR is not set")
HOME = os.path.join(DIR, "home")
os.makedirs(HOME, exist_ok=True)
try:
    with open(os.path.join(DIR, "options.json"), encoding="utf-8") as f:
        OPTIONS = json.load(f)
except FileNotFoundError:
    OPTIONS = {}
VERSION = OPTIONS.get("version", "0.180.0-alpha.5")
WRITE = threading.Lock()

ACCOUNT = {
    "type": "chatgpt",
    "email": "someone@example.com",
    "planType": "plus",
    "workspaceName": None,
}


def window(pct, mins, resets_in):
    return {
        "usedPercent": pct,
        "windowDurationMins": mins,
        "resetsAt": int(time.time()) + resets_in,
    }


def limit(five_hours=12, weekly=4, reached=None):
    return {
        "limitId": "codex",
        "limitName": None,
        "normalModelSlug": None,
        "primary": window(five_hours, 300, 3600),
        "secondary": window(weekly, 10080, 86400),
        "credits": {"hasCredits": False, "unlimited": False, "balance": "0"},
        "individualLimit": None,
        "spendControlReached": False,
        "planType": "plus",
        "rateLimitReachedType": reached,
    }


def limits_answer():
    if "limits" in OPTIONS:
        return OPTIONS["limits"]
    own = limit()
    return {
        "ordinaryUsageAllowed": True,
        "rateLimits": own,
        "rateLimitsByLimitId": {"codex": own},
        "rateLimitResetCredits": None,
        "accountId": "acc-1",
        "rateLimitUpsell": None,
    }


def log(obj):
    with open(os.path.join(DIR, "log.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps(obj) + "\n")


def out(obj):
    with WRITE:
        log({"out": obj})
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()


def tell(method, params):
    out({"method": method, "params": params, "emittedAtMs": int(time.time() * 1000)})


class Refused(Exception):
    def __init__(self, message, code=-32600):
        super().__init__(message)
        self.code = code


def die(why):
    sys.stderr.write("\x1b[31mError\x1b[0m: " + why + "\n")
    sys.stderr.flush()
    os._exit(1)


class Server:
    def __init__(self):
        self.account = OPTIONS.get("account", ACCOUNT)
        self.ready = False
        self.logins = {}

    # ── the account ──

    def account_read(self, _p):
        return {
            "account": self.account,
            "userId": "user-1" if self.account else None,
            "requiresOpenaiAuth": True,
            "workspaceRouting": None,
        }

    def rate_limits(self, _p):
        if not self.account:
            raise Refused("chatgpt authentication required to read rate limits")
        return limits_answer()

    def capabilities(self, _p):
        return {"imageGeneration": True, "webSearch": True}

    def login_start(self, p):
        if p.get("type") != "chatgpt":
            raise Refused("only chatgpt is played here")
        how = OPTIONS.get("login", "wait")
        login = str(uuid.uuid4())
        self.logins[login] = how
        host = "example.com" if how == "badLink" else "auth.openai.com"
        if how in ("ok", "fail"):
            threading.Timer(0.2, self.finish_login, (login, how == "ok")).start()
        return {
            "type": "chatgpt",
            "loginId": login,
            "authUrl": f"https://{host}/oauth/authorize?response_type=code&state={login}",
        }

    def finish_login(self, login, good):
        if self.logins.pop(login, None) is None:
            return
        if good:
            self.account = ACCOUNT
        tell(
            "account/login/completed",
            {
                "loginId": login,
                "success": good,
                "error": None if good else "The sign-in was refused.",
                "onboardingEntrypoint": None,
            },
        )
        if good:
            tell(
                "account/updated",
                {"authMode": "chatgpt", "planType": "plus", "reason": None},
            )

    def login_cancel(self, p):
        known = self.logins.pop(p.get("loginId"), None) is not None
        return {"status": "canceled" if known else "notFound"}

    # ── the loop ──

    METHODS = {
        "account/read": account_read,
        "account/rateLimits/read": rate_limits,
        "account/login/start": login_start,
        "account/login/cancel": login_cancel,
        "modelProvider/capabilities/read": capabilities,
    }

    def answer(self, method, params):
        if method == "initialize":
            self.ready = True
            name = params["clientInfo"]["name"]
            return {
                "userAgent": f"{name}/{VERSION} (fake)",
                "codexHome": HOME,
                "platformFamily": "unix",
                "platformOs": "macos",
            }
        if not self.ready:
            raise Refused("Not initialized")
        if method in OPTIONS.get("refuse", {}):
            raise Refused(OPTIONS["refuse"][method])
        handler = self.METHODS.get(method)
        if handler is None:
            raise Refused(f"Invalid request: unknown variant `{method}`")
        return handler(self, params)

    def take(self, message):
        method, call = message.get("method"), message.get("id")
        if method is None:
            return
        if call is None:
            if method == "initialized":
                self.noise()
            return
        if OPTIONS.get("crash") == method:
            die(f"the fake ends at {method}")
        if method in OPTIONS.get("silent", []):
            return
        try:
            out({"id": call, "result": self.answer(method, message.get("params") or {})})
        except Refused as e:
            out({"id": call, "error": {"code": e.code, "message": str(e)}})

    @staticmethod
    def noise():
        """What Mother Claude has to pass over."""
        with WRITE:
            sys.stdout.write("this line is not JSON\n\n")
            sys.stdout.flush()
        tell("something/new", {"from": "a newer Codex"})
        out({"id": "q-1", "method": "something/asked", "params": {}})


def main():
    args = sys.argv[1:]
    if args == ["--version"]:
        print(f"codex-cli {VERSION}")
        return
    log(
        {
            "start": {
                "argv": args,
                "cwd": os.getcwd(),
                "env": {
                    k: v
                    for k, v in os.environ.items()
                    if k.startswith(("OPENAI", "CODEX", "ANTHROPIC", "CLAUDE", "MOTHER"))
                },
            }
        }
    )
    if OPTIONS.get("startError"):
        die(OPTIONS["startError"])
    if args[:1] != ["app-server"]:
        die(f"unexpected arguments: {args}")
    server = Server()
    for line in sys.stdin:
        if not line.strip():
            continue
        message = json.loads(line)
        log({"in": message})
        server.take(message)
    # Its input closed: it is asked to end.
    os._exit(0)


main()
