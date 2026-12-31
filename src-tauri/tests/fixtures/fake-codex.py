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
  `slow`: {method: seconds before it answers};
  `crash`: the method it ends at; `startError`: ends at once with this.
  `config`: more of the person's settings (`config/read`).
* `log.jsonl`: `{"start": {argv, env, cwd}}`, then each line it read
  (`{"in": …}`) and wrote (`{"out": …}`).
* `home/`: its CODEX_HOME: conversations (`threads/<id>.json`), who writes
  them (`writers/<id>`: a pid) and pictures (`generated_images/`).

A turn does what the message says in square brackets, in order, and then
answers: `[think]`, `[run <command>]` (asks first), `[free <command>]` (does
not), `[net <host>]`, `[patch <path>,…]`, `[askpatch <path>,…]`, `[access <dir>]`,
`[ask]`, `[app]`, `[plan]`, `[search <words>]`, `[picture <words>]`,
`[nopicture]`, `[mc <tool> <json>]` (calls Mother Claude's tool; `[mc list]`
names the ones it is offered), `[wait]` (until it is steered or interrupted),
`[busy]` (takes no steer), `[fail <why>]`, `[limit]` (OpenAI refuses it: the plan
is used up, though its window still says 99 %; `[limit <id>]`: only a limit of its
own that one model has), `[crash]`, `[say <text>]` (the
answer; else "You said: …"), `[runin <dir> <command>]` (asks to run it there),
`[askmove <from>,<to>]`, `[deaf]` (the turn ends without taking the message),
`[nap <seconds>]` (it reads nothing for a while).

An agent of the turn has a thread of its own, which Codex announces nowhere:
`[agent <command>]` asks as one the call that started it names, `[stray
<command>]` as one only `thread/read` can place, `[agentpatch <path>]` asks
about a change; `[later <command>]` asks while the turn itself ends, and
`[leave <command>]` too, but is over, unanswered, once the file `go-on` is
there.
"""
import base64
import json
import os
import queue
import re
import sys
import threading
import time
import urllib.request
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


class UsedUp(RuntimeError):
    """OpenAI refuses the turn: the plan is used up, or a limit of its own that a
    single model has (`of`)."""

    # Whether the last turn ended so: the windows stay as full as it found them.
    last = False
    # The model's limit that is reached.
    own = None

    def __init__(self, of):
        super().__init__("You've hit your usage limit. Try again later.")
        self.of = of or None


def models_limit(of):
    return dict(limit(99), limitId=of, limitName=of)


def limits_answer():
    if "limits" in OPTIONS:
        return OPTIONS["limits"]
    own = limit(99) if UsedUp.last else limit()
    models = {UsedUp.own: models_limit(UsedUp.own)} if UsedUp.own else {}
    return {
        "ordinaryUsageAllowed": not UsedUp.last,
        "rateLimits": own,
        "rateLimitsByLimitId": {"codex": own, **models},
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


def now_ms():
    return int(time.time() * 1000)


def new_id():
    """A UUIDv7, as Codex names conversations and turns."""
    ms = now_ms()
    r = uuid.uuid4().hex
    return f"{ms >> 16:08x}-{ms & 0xffff:04x}-7{r[:3]}-8{r[3:6]}-{r[6:18]}"


# A 1x1 PNG.
PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)

MODELS = [
    {
        "id": name,
        "model": name,
        "displayName": label,
        "description": about,
        "hidden": hidden,
        "supportedReasoningEfforts": [
            {"reasoningEffort": e, "description": e.capitalize()} for e in efforts
        ],
        "defaultReasoningEffort": "low",
        "inputModalities": ["text", "image"],
        "isDefault": default,
    }
    for name, label, about, efforts, default, hidden in (
        ("gpt-6.3-astra", "GPT-6.3-Astra", "Most capable.", ("low", "high", "ultra"), True, False),
        ("gpt-6-luna", "GPT-6-Luna", "Fast.", ("low", "high"), False, False),
        ("gpt-old", "GPT-Old", "Gone.", ("low",), False, True),
    )
]


class Refused(Exception):
    def __init__(self, message, code=-32600):
        super().__init__(message)
        self.code = code


def die(why):
    sys.stderr.write("\x1b[31mError\x1b[0m: " + why + "\n")
    sys.stderr.flush()
    os._exit(1)


class Thread:
    """A conversation, written to `threads/<id>.json` after each change."""

    def __init__(self, server, data):
        self.server = server
        self.data = data
        self.turn = None
        self.tools = None
        self.offered = []

    @property
    def id(self):
        return self.data["id"]

    def path(self):
        return os.path.join(HOME, "threads", self.id + ".json")

    def save(self):
        os.makedirs(os.path.join(HOME, "threads"), exist_ok=True)
        with open(self.path() + ".new", "w", encoding="utf-8") as f:
            json.dump(self.data, f)
        os.replace(self.path() + ".new", self.path())

    # One process writes a conversation.
    def writer(self):
        return os.path.join(HOME, "writers", self.id)

    def take_writer(self):
        os.makedirs(os.path.join(HOME, "writers"), exist_ok=True)
        try:
            with open(self.writer(), encoding="utf-8") as f:
                pid = int(f.read())
            if pid != os.getpid():
                os.kill(pid, 0)
                raise Refused(f"thread {self.id} already has an active writer")
        except (FileNotFoundError, ProcessLookupError, ValueError):
            pass
        with open(self.writer(), "w", encoding="utf-8") as f:
            f.write(str(os.getpid()))

    def settings(self, p):
        """Mother Claude's tools, as this opening of it says (never written
        down). As Codex does, it asks which there are as it opens, before it
        has answered, and never again: what is not offered then is no tool of
        this conversation."""
        self.tools = ((p.get("config") or {}).get("mcp_servers") or {}).get("mother_claude")
        self.offered = []
        if self.tools:
            try:
                self.offered = [t["name"] for t in ours(self.tools, "tools/list", {})["tools"]]
            except (OSError, ValueError):
                pass

    def drop_writer(self):
        try:
            os.remove(self.writer())
        except FileNotFoundError:
            pass

    def view(self):
        d = self.data
        active = self.turn is not None
        return {
            "id": self.id,
            "sessionId": self.id,
            "environments": None,
            "extra": None,
            "forkedFromId": d.get("forkedFrom"),
            "attachedToThreadId": None,
            "parentThreadId": d.get("parent"),
            "preview": d.get("preview", ""),
            "ephemeral": False,
            "section": None,
            "sectionEnteredAt": None,
            "projectId": None,
            "historyMode": "paginated",
            "modelProvider": "openai",
            "model": d["model"],
            "reasoningEffort": d["effort"],
            "createdAt": d["createdAt"],
            "updatedAt": d["updatedAt"],
            "recencyAt": d["updatedAt"],
            "status": {"type": "active", "activeFlags": []} if active else {"type": "idle"},
            "path": self.path(),
            "cwd": d["cwd"],
            "cliVersion": VERSION,
            "originator": "mother_claude",
            "source": "vscode",
            "canAcceptDirectInput": True,
            "threadSource": "user",
            "agentNickname": None,
            "agentRole": None,
            "gitInfo": None,
            "name": d.get("name"),
            "daybreakEnabled": None,
            "daybreakProgramPropagationEnrolled": None,
            "turns": [],
        }

    def opened(self):
        """What `thread/start`, `resume` and `fork` answer."""
        d = self.data
        return {
            "thread": self.view(),
            "model": d["model"],
            "modelProvider": "openai",
            "serviceTier": None,
            "disabledPluginIds": [],
            "cwd": d["cwd"],
            "runtimeWorkspaceRoots": [d["cwd"]],
            "instructionSources": [],
            "approvalPolicy": d["approvalPolicy"],
            "approvalsReviewer": d["approvalsReviewer"],
            "sandbox": d["sandboxPolicy"],
            "activePermissionProfile": None,
            "reasoningEffort": d["effort"],
            "multiAgentMode": "explicitRequestOnly",
        }


def ours(server, method, params):
    """What Mother Claude's server, set as `server` says, answers."""
    request = urllib.request.Request(
        server.get("url", "http://127.0.0.1:1/none"),
        json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode(),
        {"content-type": "application/json", **server.get("http_headers", {})},
    )
    with urllib.request.urlopen(request, timeout=30) as r:
        answer = json.load(r)
    if "error" in answer:
        raise ValueError(answer["error"]["message"])
    return answer["result"]


class Interrupted(Exception):
    pass


class Turn:
    """One turn, played on a thread of its own."""

    def __init__(self, thread, given):
        self.t = thread
        self.id = new_id()
        self.stop = threading.Event()
        self.steers = queue.Queue()
        # From its first moment, not only once the step begins.
        self.steerable = "[busy]" not in json.dumps(given.get("input"))
        self.over = False
        self.given = given
        self.started = now_ms()

    def view(self, status, error=None, items=None):
        done = status != "inProgress"
        return {
            "id": self.id,
            "clientTurnId": None,
            "rootTurnId": self.id,
            "items": items or [],
            "itemsView": "summary" if done else "notLoaded",
            "status": status,
            "error": error,
            "startedAt": self.started // 1000,
            "completedAt": now_ms() // 1000 if done else None,
            "durationMs": now_ms() - self.started if done else None,
        }

    def tell(self, method, **params):
        tell(method, {"threadId": self.t.id, "turnId": self.id, **params})

    def pause(self, seconds=0.02):
        if self.stop.wait(seconds):
            raise Interrupted()

    def begin(self, item):
        item.setdefault("startedAtMs", now_ms())
        self.tell("item/started", item=item, startedAtMs=item["startedAtMs"])
        return item

    def end(self, item):
        item["completedAtMs"] = now_ms()
        self.t.data["items"].append(
            {
                "turnId": self.id,
                "item": item,
                "startedAtMs": item["startedAtMs"],
                "completedAtMs": item["completedAtMs"],
            }
        )
        self.t.save()
        self.tell(
            "item/completed", item=item, completedAtMs=item["completedAtMs"], contentTokenCount=None
        )
        return item

    def user_message(self, given):
        item = {
            "type": "userMessage",
            "id": new_id(),
            "clientId": given.get("clientUserMessageId"),
            "content": given["input"],
        }
        self.begin(item)
        self.end(item)

    def message(self, text, phase="final_answer"):
        item = {
            "type": "agentMessage",
            "moderation": None,
            "id": "msg_" + uuid.uuid4().hex,
            "text": "",
            "phase": phase,
            "memoryCitation": None,
            "delivery": None,
            "questions": None,
            "fileEnvironment": None,
        }
        self.begin(dict(item))
        for word in re.findall(r"\S+\s*", text):
            self.pause(0.005)
            self.tell("item/agentMessage/delta", itemId=item["id"], delta=word)
        item["text"] = text
        item["startedAtMs"] = now_ms()
        return self.end(item)

    def ask(self, method, **params):
        """Ask Mother Claude, and wait for the answer or the interrupt."""
        call, box = self.t.server.asks(
            method, {"threadId": self.t.id, "turnId": self.id, **params}
        )
        while True:
            try:
                answer = box.get(timeout=0.02)
                self.tell_resolved(call)
                return answer
            except queue.Empty:
                if self.stop.is_set():
                    self.tell_resolved(call)
                    raise Interrupted() from None

    def tell_resolved(self, call):
        tell("serverRequest/resolved", {"threadId": self.t.id, "requestId": call})

    def command(self, command, ask=False, host=None, cwd=None):
        item = {
            "type": "commandExecution",
            "id": "exec-" + str(uuid.uuid4()),
            "pluginId": None,
            "scriptPath": None,
            "command": f"/bin/zsh -lc '{command}'",
            "cwd": cwd or self.t.data["cwd"],
            "processId": None,
            "source": "unifiedExecStartup",
            "status": "inProgress",
            "commandActions": [{"type": "unknown", "command": command}],
            "aggregatedOutput": None,
            "exitCode": None,
            "durationMs": None,
        }
        self.begin(dict(item))
        allowed = True
        if ask and self.t.data["approvalPolicy"] != "never":
            more = {}
            if host:
                more["networkApprovalContext"] = {"host": host, "protocol": "https"}
            answer = self.ask(
                "item/commandExecution/requestApproval",
                **{
                    "kind": "command",
                    "itemId": item["id"],
                    "startedAtMs": now_ms(),
                    "environmentId": "local",
                    "reason": None if host else "It needs the network.",
                    "command": item["command"],
                    "cwd": item["cwd"],
                    "commandActions": item["commandActions"],
                    "proposedExecpolicyAmendment": command.split(),
                    "availableDecisions": ["accept", "cancel"],
                    **more,
                },
            )
            decision = answer.get("result", {}).get("decision")
            if decision == "cancel":
                raise Interrupted()
            allowed = decision == "accept"
        item["startedAtMs"] = now_ms()
        item.update(
            {"status": "completed", "aggregatedOutput": f"ran {command}\n", "exitCode": 0, "durationMs": 5}
            if allowed
            else {"status": "declined"}
        )
        self.end(item)

    def patch(self, path, ask=False, to=None):
        changes = [{"path": p, "kind": {"type": "add"}, "diff": "hello\n"} for p in path.split(",")]
        if to:
            kind = {"type": "update", "move_path": to}
            changes = [{"path": path, "kind": kind, "diff": f"\n\nMoved to: {to}"}]
        item = {
            "type": "fileChange",
            "id": "exec-" + str(uuid.uuid4()),
            "changes": changes,
            "status": "inProgress",
        }
        self.begin(dict(item))
        status = "completed"
        if ask:
            answer = self.ask(
                "item/fileChange/requestApproval",
                itemId=item["id"],
                startedAtMs=now_ms(),
                reason=None,
                grantRoot=None,
            )
            if answer.get("result", {}).get("decision") != "accept":
                status = "declined"
        if status == "completed" and not to:
            self.write(changes)
        item["startedAtMs"] = now_ms()
        self.end({**item, "status": status})

    def write(self, changes):
        """The files it changes, in its own folder only."""
        own = os.path.realpath(self.t.data["cwd"])
        for change in changes:
            path = os.path.realpath(os.path.join(own, change["path"]))
            if os.path.isdir(own) and path.startswith(own + os.sep):
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "w", encoding="utf-8") as f:
                    f.write("hello\n")

    def picture(self, words):
        item = {
            "type": "imageGeneration",
            "id": "exec-" + str(uuid.uuid4()),
            "status": "in_progress",
            "revisedPrompt": None,
            "failure": None,
            "generationId": None,
            "result": "",
        }
        self.begin(dict(item))
        self.pause()
        item["startedAtMs"] = now_ms()
        if words is None:
            failure = {"type": "usageLimitExceeded", "limitId": "images", "resetsAt": None}
            self.end({**item, "status": "failed", "failure": failure})
            return
        folder = os.path.join(HOME, "generated_images", self.t.id)
        os.makedirs(folder, exist_ok=True)
        path = os.path.join(folder, item["id"] + ".png")
        with open(path, "wb") as f:
            f.write(PNG)
        self.end(
            {
                **item,
                "status": "completed",
                "revisedPrompt": words,
                "transparentBackground": False,
                "savedPath": path,
                "result": base64.b64encode(PNG).decode(),
            }
        )

    def mother_claude(self, call):
        """Calls one of Mother Claude's tools, as the conversation's settings
        say how; `list` names the ones it is offered."""
        tool, _, given = call.partition(" ")
        args = json.loads(given) if given else {}
        item = {
            "type": "mcpToolCall",
            "id": "exec-" + str(uuid.uuid4()),
            "server": "mother_claude",
            "environmentId": None,
            "tool": tool,
            "status": "inProgress",
            "arguments": args,
            "appContext": None,
            "mcpAppUi": None,
            "pluginId": None,
            "readOnlyHint": None,
            "result": None,
            "error": None,
            "durationMs": None,
        }
        self.begin(dict(item))
        try:
            if tool == "list":
                names = " ".join(self.t.offered)
                result = {"content": [{"type": "text", "text": names}]}
            elif tool not in self.t.offered:
                raise ValueError(f"Unknown tool: {tool} (not one it was offered)")
            else:
                given = {"name": tool, "arguments": args}
                result = ours(self.t.tools or {}, "tools/call", given)
            item["result"] = {
                "content": result["content"],
                "structuredContent": result.get("structuredContent"),
                "_meta": None,
            }
            item["status"] = "failed" if result.get("isError") else "completed"
        except (OSError, ValueError) as e:
            item["error"] = {"message": str(e)}
            item["status"] = "failed"
        item["startedAtMs"] = now_ms()
        self.end(item)

    def agent(self, named=True):
        """An agent this turn starts: a turn in a thread of its own."""
        t = self.t
        data = {**json.loads(json.dumps(t.data)), "id": new_id(), "items": [], "parent": t.id}
        thread = Thread(t.server, data)
        thread.save()
        if named:
            item = {
                "type": "collabAgentToolCall",
                "id": "exec-" + str(uuid.uuid4()),
                "tool": "spawnAgent",
                "status": "inProgress",
                "senderThreadId": t.id,
                "receiverThreadIds": [],
                "prompt": "Do your part.",
                "model": None,
                "reasoningEffort": None,
                "agentsStates": {},
            }
            self.begin(dict(item))
            started = {"status": "completed", "receiverThreadIds": [thread.id]}
            self.end({**item, **started, "startedAtMs": now_ms()})
        turn = thread.turn = Turn(thread, {"input": []})
        with t.server.lock:
            t.server.threads[thread.id] = thread
        tell("turn/started", {"threadId": thread.id, "turn": turn.view("inProgress")})
        return turn

    def works(self, how, rest):
        """What an agent does in its turn."""
        status = "completed"
        try:
            if how == "agentpatch":
                self.patch(rest, ask=True)
            elif how == "leave":
                self.t.server.asks(
                    "item/commandExecution/requestApproval",
                    {
                        "threadId": self.t.id,
                        "turnId": self.id,
                        "itemId": "exec-left",
                        "startedAtMs": now_ms(),
                        "command": rest,
                        "cwd": self.t.data["cwd"],
                    },
                )
                while not os.path.exists(os.path.join(DIR, "go-on")):
                    self.pause()
            else:
                self.command(rest, ask=True)
        except Interrupted:
            status = "interrupted"
        self.t.turn = None
        tell("turn/completed", {"threadId": self.t.id, "turn": self.view(status)})

    def step(self, what, rest):
        t = self.t
        if what == "think":
            item = {"type": "reasoning", "id": "rs_" + uuid.uuid4().hex, "summary": [], "content": []}
            self.begin(dict(item))
            self.tell(
                "item/reasoning/summaryTextDelta",
                itemId=item["id"],
                delta="Thinking about it.",
                summaryIndex=0,
            )
            self.end({**item, "summary": ["Thinking about it."], "startedAtMs": now_ms()})
        elif what == "run":
            self.command(rest, ask=True)
        elif what == "free":
            self.command(rest)
        elif what == "net":
            self.command("curl " + rest, ask=True, host=rest)
        elif what == "runin":
            there, _, command = rest.partition(" ")
            self.command(command, ask=True, cwd=there)
        elif what in ("patch", "askpatch"):
            self.patch(rest, ask=what == "askpatch")
        elif what == "askmove":
            path, _, to = rest.partition(",")
            self.patch(path, ask=True, to=to)
        elif what == "access":
            asked = {"network": None, "fileSystem": {"read": None, "write": [rest]}}
            answer = self.ask(
                "item/permissions/requestApproval",
                itemId="exec-access",
                environmentId=None,
                startedAtMs=now_ms(),
                cwd=t.data["cwd"],
                reason=None,
                permissions=asked,
            )
            granted = answer.get("result", {}).get("permissions")
            self.message(f"Access: {json.dumps(granted, sort_keys=True)}", phase="commentary")
        elif what == "ask":
            answer = self.ask(
                "item/tool/requestUserInput",
                itemId="exec-ask",
                isBlocking=True,
                autoResolutionMs=None,
                questions=[
                    {
                        "id": "tone",
                        "header": "Tone",
                        "question": "Which tone?",
                        "isOther": True,
                        "isSecret": False,
                        "options": [
                            {"label": "Warm", "description": "Friendly"},
                            {"label": "Formal", "description": "To the point"},
                        ],
                    }
                ],
            )
            said = answer.get("result", {}).get("answers", {}).get("tone", {}).get("answers")
            self.message(f"The tone is {said}.", phase="commentary")
        elif what == "app":
            answer = self.ask(
                "mcpServer/elicitation/request",
                serverName="codex_apps",
                environmentId=None,
                mode="form",
                message="Create the issue?",
                requestedSchema={"type": "object", "properties": {}},
                _meta={
                    "codex_approval_kind": "mcp_tool_call",
                    "tool_name": "issue_create",
                    "connector_name": "GitHub",
                    "tool_params": {"title": "x"},
                },
            )
            self.message(f"The app: {answer.get('result', {}).get('action')}.", phase="commentary")
        elif what == "mc":
            self.mother_claude(rest)
        elif what == "plan":
            self.tell(
                "turn/plan/updated",
                explanation=None,
                plan=[
                    {"step": "Read the facts", "status": "completed"},
                    {"step": "Write", "status": "inProgress"},
                ],
            )
        elif what == "search":
            item = {"type": "webSearch", "id": "ws_1", "query": rest, "action": None, "results": None}
            self.begin(dict(item))
            found = [{"title": "A page", "url": "https://example.com/a"}]
            self.end({**item, "results": found, "startedAtMs": now_ms()})
        elif what in ("picture", "nopicture"):
            self.picture(rest if what == "picture" else None)
        elif what in ("wait", "busy"):
            self.steerable = what == "wait"
            until = time.time() + 20
            while time.time() < until:
                self.pause()
                if not self.steers.empty():
                    break
                if not self.steerable and os.path.exists(os.path.join(DIR, "go-on")):
                    break
            self.steerable = True
        elif what in ("agent", "stray", "agentpatch"):
            self.agent(named=what != "stray").works(what, rest)
        elif what in ("later", "leave"):
            agent = self.agent()
            threading.Thread(target=agent.works, args=(what, rest), daemon=True).start()
        elif what == "fail":
            raise RuntimeError(rest)
        elif what == "limit":
            raise UsedUp(rest)
        elif what == "crash":
            die("the fake ends in a turn")

    def take_steers(self):
        """What it was told meanwhile: it goes on with the last."""
        while not self.steers.empty():
            self.given = self.steers.get()
            self.user_message(self.given)

    def play(self):
        t = self.t
        status, error, last, refused, own = "completed", None, None, False, None
        tell("thread/status/changed", {"threadId": t.id, "status": {"type": "active", "activeFlags": []}})
        tell("turn/started", {"threadId": t.id, "turn": self.view("inProgress")})
        if "[deaf]" in json.dumps(self.given.get("input")):
            with t.server.lock:
                t.turn = None
            tell("turn/completed", {"threadId": t.id, "turn": self.view("completed")})
            return
        try:
            self.user_message(self.given)
            while True:
                text = "\n".join(p["text"] for p in self.given["input"] if p["type"] == "text")
                said = None
                for what, rest in re.findall(r"\[(\w+)\s*([^\]]*)\]", text):
                    self.pause(0.005)
                    if what == "say":
                        said = rest
                    else:
                        self.step(what, rest)
                last = self.message(said or f"You said: {text}")
                with t.server.lock:
                    # From here on it takes nothing more.
                    self.over = self.steers.empty()
                if self.over:
                    break
                self.take_steers()
        except Interrupted:
            status = "interrupted"
        except RuntimeError as e:
            status, refused = "failed", isinstance(e, UsedUp)
            own = e.of if refused else None
            error = {
                "message": str(e),
                "codexErrorInfo": "usageLimitExceeded" if refused else "other",
                "additionalDetails": None,
                "misalignment": None,
            }
        d = t.data
        d["updatedAt"] = now_ms() // 1000
        used = {
            "totalTokens": 14000,
            "inputTokens": 13000,
            "cachedInputTokens": 9000,
            "cacheWriteInputTokens": 0,
            "outputTokens": 1000,
            "reasoningOutputTokens": 100,
        }
        t.save()
        self.tell(
            "thread/tokenUsage/updated",
            tokenUsage={"total": used, "last": used, "modelContextWindow": 272000},
        )
        UsedUp.last = refused and not own
        tell("account/rateLimits/updated", {"rateLimits": limit(99 if UsedUp.last else 13)})
        if own:
            UsedUp.own = own
            tell("account/rateLimits/updated", {"rateLimits": models_limit(own)})
        with t.server.lock:
            t.turn = None
        tell("thread/status/changed", {"threadId": t.id, "status": {"type": "idle"}})
        tell(
            "turn/completed",
            {"threadId": t.id, "turn": self.view(status, error, [last] if last else [])},
        )


class Server:
    def __init__(self):
        self.account = OPTIONS.get("account", ACCOUNT)
        self.ready = False
        self.logins = {}
        self.lock = threading.RLock()
        self.threads = {}
        self.waiting = {}
        self.questions = 0

    def asks(self, method, params):
        with self.lock:
            call, self.questions = self.questions, self.questions + 1
            box = self.waiting[call] = queue.Queue()
        out({"id": call, "method": method, "params": params})
        return call, box

    # ── conversations ──

    def config_read(self, _p):
        config = {
            "model": "gpt-6.3-astra",
            "model_reasoning_effort": "high",
            "mcp_servers": {"node_repl": {"command": "x"}, "github": {"command": "y"}},
            "plugins": {},
            "projects": {},
            **OPTIONS.get("config", {}),
        }
        return {"config": config, "origins": {}, "layers": None}

    def model_list(self, _p):
        return {"data": MODELS, "nextCursor": None}

    @staticmethod
    def apply(data, p):
        kinds = {
            "read-only": {"type": "readOnly", "networkAccess": False},
            "workspace-write": {
                "type": "workspaceWrite",
                "writableRoots": [],
                "networkAccess": False,
                "excludeTmpdirEnvVar": False,
                "excludeSlashTmp": False,
            },
            "danger-full-access": {"type": "dangerFullAccess"},
        }
        if p.get("sandbox"):
            data["sandboxPolicy"] = kinds[p["sandbox"]]
        for key in ("cwd", "model", "approvalPolicy", "approvalsReviewer", "sandboxPolicy", "effort"):
            if p.get(key):
                data[key] = p[key]
        effort = (p.get("config") or {}).get("model_reasoning_effort")
        if effort:
            data["effort"] = effort

    def thread_start(self, p):
        now = now_ms() // 1000
        data = {
            "id": new_id(),
            "items": [],
            "model": "gpt-6.3-astra",
            "effort": "high",
            "approvalPolicy": "on-request",
            "approvalsReviewer": "auto_review",
            "sandboxPolicy": None,
            "createdAt": now,
            "updatedAt": now,
        }
        self.apply(data, p)
        thread = Thread(self, data)
        thread.settings(p)
        thread.take_writer()
        self.threads[thread.id] = thread
        self.after = lambda: tell("thread/started", {"thread": thread.view()})
        return thread.opened()

    def stored(self, thread_id):
        """A conversation as it is written down (nothing is, before a turn)."""
        if not re.fullmatch(r"[0-9a-f-]{36}", str(thread_id)):
            raise Refused("invalid thread id")
        try:
            with open(os.path.join(HOME, "threads", thread_id + ".json"), encoding="utf-8") as f:
                return Thread(self, json.load(f))
        except FileNotFoundError:
            raise Refused(f"no rollout found for thread id {thread_id}") from None

    def known(self, p):
        return self.threads.get(p["threadId"]) or self.stored(p["threadId"])

    def loaded(self, p):
        thread = self.threads.get(p["threadId"])
        if thread is None:
            raise Refused(f"thread not found: {p['threadId']}")
        return thread

    def thread_resume(self, p):
        thread = self.threads.get(p["threadId"])
        if thread is None:
            thread = self.stored(p["threadId"])
            thread.take_writer()
            self.threads[thread.id] = thread
        self.apply(thread.data, p)
        thread.settings(p)
        return thread.opened()

    def thread_fork(self, p):
        old = self.known(p)
        data = json.loads(json.dumps(old.data))
        data.update({"id": new_id(), "forkedFrom": old.id, "name": None})
        self.apply(data, p)
        thread = Thread(self, data)
        thread.settings(p)
        thread.take_writer()
        thread.save()
        self.threads[thread.id] = thread
        return thread.opened()

    def thread_read(self, p):
        return {"thread": self.known(p).view()}

    def thread_list(self, p):
        found = []
        folder = os.path.join(HOME, "threads")
        for name in os.listdir(folder) if os.path.isdir(folder) else []:
            if name.endswith(".json"):
                view = self.stored(name[:-5]).view()
                if view["parentThreadId"]:
                    continue
                text = f"{view['name'] or ''} {view['preview']}".lower()
                if (p.get("searchTerm") or "").lower() in text:
                    found.append(view)
        found.sort(key=lambda v: -v["updatedAt"])
        return {"data": found, "nextCursor": None, "backwardsCursor": None}

    def thread_unsubscribe(self, p):
        thread = self.threads.pop(p["threadId"], None)
        if thread is None:
            return {"status": "notLoaded"}
        thread.drop_writer()
        self.after = lambda: tell("thread/closed", {"threadId": thread.id})
        return {"status": "unsubscribed"}

    def thread_name(self, p):
        thread = self.known(p)
        thread.data["name"] = p["name"]
        if thread.data["items"]:
            thread.save()
        self.after = lambda: tell(
            "thread/name/updated", {"threadId": thread.id, "threadName": p["name"]}
        )
        return {}

    def items_list(self, p):
        thread = self.known(p)
        items = list(thread.data["items"])
        if not items and thread.id not in self.threads:
            raise Refused(f"no rollout found for thread id {thread.id}")
        if p.get("sortDirection") == "desc":
            items.reverse()
        start = int(p.get("cursor") or 0)
        limit = p.get("limit") or 50
        page = json.loads(json.dumps(items[start : start + limit]))
        if p.get("deferImages"):
            for entry in page:
                if entry["item"]["type"] == "imageGeneration":
                    entry["item"]["result"] = ""
        more = start + limit < len(items)
        return {"data": page, "nextCursor": str(start + limit) if more else None, "backwardsCursor": None}

    def items_read(self, p):
        found = [
            e
            for e in self.known(p).data["items"]
            if e["turnId"] == p["turnId"] and e["item"]["id"] in p["itemIds"]
        ]
        return {"data": found}

    def turn_start(self, p):
        thread = self.loaded(p)
        self.apply(thread.data, p)
        if thread.turn is not None:
            return self.turn_steer({**p, "expectedTurnId": thread.turn.id})
        text = " ".join(i.get("text", "") for i in p["input"])
        thread.data.setdefault("preview", text)
        turn = thread.turn = Turn(thread, p)
        nap = re.search(r"\[nap ([\d.]+)\]", text)

        def after():
            threading.Thread(target=turn.play, daemon=True).start()
            if nap:
                time.sleep(float(nap[1]))

        self.after = after
        return {"turn": turn.view("inProgress")}

    def turn_steer(self, p):
        turn = self.loaded(p).turn
        if turn is None or turn.over:
            raise Refused("no active turn to steer")
        if turn.id != p["expectedTurnId"]:
            raise Refused(f"expected active turn id {p['expectedTurnId']} but found {turn.id}")
        if not turn.steerable:
            raise Refused("cannot steer a compact turn")
        turn.steers.put(p)
        return {"turnId": turn.id}

    def turn_interrupt(self, p):
        turn = self.loaded(p).turn
        if p["turnId"] == "":
            # Whichever runs, if one does.
            if turn is not None:
                turn.stop.set()
            return {}
        if turn is None or turn.id != p["turnId"]:
            raise Refused("no active turn to interrupt")
        turn.stop.set()
        return {}

    def settings_update(self, p):
        self.apply(self.loaded(p).data, p)
        return {}

    def nothing(self, _p):
        return {}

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
        "config/read": config_read,
        "model/list": model_list,
        "thread/start": thread_start,
        "thread/resume": thread_resume,
        "thread/fork": thread_fork,
        "thread/read": thread_read,
        "thread/list": thread_list,
        "thread/unsubscribe": thread_unsubscribe,
        "thread/name/set": thread_name,
        "thread/items/list": items_list,
        "thread/items/read": items_read,
        "thread/backgroundTerminals/clean": nothing,
        "thread/settings/update": settings_update,
        "turn/start": turn_start,
        "turn/steer": turn_steer,
        "turn/interrupt": turn_interrupt,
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
            # An answer to one of our questions.
            box = self.waiting.pop(call, None)
            if box is not None:
                box.put(message)
            return
        if call is None:
            if method == "initialized":
                self.noise()
            return
        if OPTIONS.get("crash") == method:
            die(f"the fake ends at {method}")
        if method in OPTIONS.get("silent", []):
            return
        slow = OPTIONS.get("slow", {}).get(method)
        if slow:
            threading.Timer(slow, self.reply, (method, call, message)).start()
        else:
            self.reply(method, call, message)

    def reply(self, method, call, message):
        try:
            with self.lock:
                self.after = None
                result = self.answer(method, message.get("params") or {})
                after = self.after
            out({"id": call, "result": result})
            if after:
                after()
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
    for thread in server.threads.values():
        thread.drop_writer()
    os._exit(0)


main()
