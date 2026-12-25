# Skills

A skill is a folder with a `SKILL.md`: what it is for, and what Claude should
do. Claude reads it when it fits, or when somebody calls it by its name.
Mother Claude adds skills to one session, to a project or to every session,
and moves them between the three:

- **Skills** (sidebar, *Manage*): every skill on this computer by where it
  applies, *Add a skill*, and the latest changes with *Undo*.
- A session's **Info** tab: the skills only it has, and folded the ones its
  project and its account give it, with *Add a skill…*.

The code is `src-tauri/src/claude/skills.rs` and `claude/skills/`, the routes
`server/routes/skills.rs`, the pages `src/app/pages/skills`,
`src/app/shared/skills` and `session-detail/session-skills.component.ts`.

## Where a skill applies

| Level | Where it is | Who gets it | Its command |
|---|---|---|---|
| **Only one session** | Mother Claude's data folder, `skills/sessions/<session id>/session/skills/<name>/` | that session, in every process Mother Claude starts for it | `/session:<name>` |
| **A project** | `<project>/.claude/skills/<name>/` | every session in the project's folder; with the repository, everybody who works on it | `/<name>` |
| **Everywhere** | `<config directory>/skills/<name>/` | every session of that account on this computer, a terminal's and an editor's too | `/<name>` |

The project is the repository's top. In a git worktree it is the worktree when
that has a `.claude/skills` of its own, else the main checkout, as Claude Code
reads them. The person's home folder is no project (its `.claude` is the
Default's configuration), and a project whose `.claude` is a link to another
place is refused.

A directory account has its own *Everywhere*; a token account shares the
Default's. What claude.ai synced (`skills/synced/`) is counted and never
changed here, and a plugin's skills belong to the plugin (docs/PLUGINS.md).

### Only this session

Claude Code has no place for one session's skills, so they are a small plugin
of ours, one folder for each session, with the name `session`:

```text
<app data>/skills/sessions/<session id>/session/.claude-plugin/plugin.json
<app data>/skills/sessions/<session id>/session/skills/<name>/SKILL.md
```

`ControlRegistry::spawn` gives it to every process of that session with a
second `--plugin-dir`, so the skills are there after a continue, a restart, a
switch of account or a take-over. A fork gets a copy, and what is changed in
one leaves the other alone. Deleting the conversation takes them along, into
its undo copy.

While the session runs (verified on Claude Code 2.1.358 with control requests
alone):

- The **first** skill is loaded with `reload_plugins` and `add_plugins`, which
  Claude Code does only while nothing of the session works: neither a turn nor
  an agent or a workflow behind it. Until then it waits (`afterTurn`), and
  Mother Claude asks again after each turn — a few times at once, then every 20
  seconds — until the session has it (`live::keep_trying`). When another plugin
  changed too, so that the next message would read the whole conversation again,
  Claude Code holds it (`held`), and the Info tab asks (*Load now*).
- After that, **`reload_skills`** is enough, at any time, also during a turn.

A session that runs in a terminal or an editor cannot be given anything alone:
its page says so and offers its project. One that ended gets its skills when
it is continued in Mother Claude. A conversation of the HTTP API belongs to
its client, and a ChatGPT conversation has no Claude Code skills.

### Running sessions hear of a change

A terminal's Claude Code watches the skill folders. The sessions Mother Claude
runs do not (verified: no change is noticed), so after a change to a project's
or an account's skills each one it concerns gets `reload_skills`
(`live::reload_where`).

## Adding one

`POST /api/skills/read` reads a source and holds what it found in memory for
half an hour; nothing is added yet. `POST /api/skills` then writes one of the
skills it found: exactly the bytes the person was shown.

| Source | What |
|---|---|
| Folder or file | files chosen on the device the person is at: a folder, a `.zip` or `.skill` file, or one `.md` file |
| GitHub | a public repository, or a folder in one: the address, `owner/repo`, `owner/repo@skill`, a skills.sh address or a whole `npx skills add …` line |
| Write it | name, what it is for, what Claude should do |

A repository is read as GitHub's own archive of it (`codeload.github.com`,
HTTPS, redirects within GitHub only): no git runs, nothing is unpacked to
disk, no link is followed. A branch with a `/` in its name is tried part by
part. A private repository is added from its folder.

Every folder with a `SKILL.md` is a skill; one inside another belongs to that
one. What tools leave behind (`.git`, `node_modules`, `.DS_Store`, …) and links
are left out, and named.

### What you are shown first

The whole `SKILL.md`, every file, and what is worth knowing:

- commands that run by themselves as it is used (`` !`…` ``, ` ```! `),
- hooks, tools Claude may use without asking (`allowed-tools`),
- programs it brings, files whose names usually hold a secret,
- characters nobody sees, a model or effort of its own, an agent of its own,
- that it does not say what it is for, and settings Mother Claude cannot read.

What runs by itself is found with the patterns Claude Code uses itself, and the
settings are read as its YAML reader (Bun's) takes them — generously, with every
way to hide one counted in (`skills::text`, looked up in 2.1.358). A line that
cannot be read for sure is named, never passed over (`unread`).

### What a skill may hold

At most 200 files and 10 MB, eight folders deep, names every system keeps
(`files::check`). A folder with a `.claude-plugin/plugin.json` is a plugin and
is refused: it could bring hooks and MCP servers. A new skill's name has
lower-case letters, digits and single hyphens; when its `SKILL.md` has a `name`,
that is set too, because that name is the command. A file that begins with `#!`
may be run, also when it came through a browser or a Windows computer.

## Moving one

*Use it elsewhere…* moves a skill to another level, or copies it (*Keep it
where it is too*): from one session to its project or everywhere, and back. A
skill whose folder is a link is only copied, or its link removed; what it
points to is never touched. One whose folder also holds what no skill takes
along (a `.git`, `node_modules`, a `.venv`) is only copied too (`409
skill_holds_more`), so that nothing of it goes missing. *Copy to another
computer…* reads the skill's files here and adds them there through that
computer's own routes, for every session of its Default account; its *Undo* is
in the notice, and on that computer's Skills page.

A name that is taken answers `409 skill_exists`, and is replaced only when
asked (`replace`).

## Undo

Each change has its own folder beside the data jobs' (`<app data>/undo/<id>/`,
`skill.json`), kept for seven days: what it took away, and the steps it took,
written before they are taken. A change that fails halfway is taken back at
once, and one that Mother Claude's end cut off can be undone like any other. An
undo is refused when the skill changed since, when another one has its name,
when what it took away is no longer kept, or when its session, project or folder
is gone (`409 undo_gone`; what a copy was made of may be gone). It never deletes:
what the change had put there goes into the same folder.

## Moving a session

A session's own skills travel with it to another computer as one file of the
move's package (`own-skills.json`, `machines::moves::skills`): hashed and sent in
parts like the rest, 40 MB at most, and checked there like new ones. They need
that computer's *Dangerous* permission for this one and the dangerous right of
whoever moves it; else they stay, and the move's checks say so beforehand, as
for a Mother Claude from before this (without the capability `skills`). What is
too big stays too, and is named once the session is there.

What the other computer has for the session stays beside them; one with the same
name makes room, and comes back with *Undo move* — unless the session's skills
were changed there since: then they stay as they are, and the move says so.
Nothing is taken away either when a session comes back: a skill that was removed
from it on the other computer is still here, because it may just as well never
have left.

A session continued from a copy (*Continue here from the copy*, its computer
being off) goes on without them, and backups do not hold them.

## Rights and safety

- Reading is for any signed-in caller. Every change needs the **dangerous
  right** (the desktop, a device allowed to take dangerous actions, a paired
  computer with `control` and `dangerous`), never the local-script token: a
  skill tells Claude what to do and may bring programs.
- **Written into a config directory only here**, on that action: the skill's
  own folder under `skills/`, `SKILL.md` last, never a shared file
  (`.claude.json`, `history.jsonl`). So it runs beside live sessions.
- A session may read its own skills and run their scripts without its card
  being marked dangerous (`pending::danger::uses_own_skill`: one plain command
  without patterns, a program called by its bare name, the script straight behind
  its interpreter); changing them, or reading another session's, is dangerous.
- Each change is audited (`skill.added`, `skill.edited`, `skill.moved`,
  `skill.removed`, `skill.undone`) with the skill's name, the level (a move's
  other one too) and the session: never a path or its text.

## The routes

| Route | What |
|---|---|
| `GET /api/skills` | `{everywhere, projects, folders, sessions, changes}` — `folders`: every project one can be added to |
| `GET /api/sessions/{id}/skills` | `{own: {can, why, loading, skills}, project, everywhere}` |
| `GET /api/skills/skill?level=&session=\|project=\|account=&name=` | one skill: its text, files, notes and `rev` |
| `GET /api/skills/file?…&path=` · `/files?…` | one file as text · all of them (base64) |
| `POST /api/skills/read {from: files\|zip\|github\|written, …}` | `{read, skills, more}` |
| `GET /api/skills/read/{read}/{index}` · `/file?path=` | one that was read |
| `POST /api/skills {read, index?, name, place, replace?}` | add it |
| `PUT /api/skills/skill {place, name, rev, text}` | change its `SKILL.md` (`409 skill_changed`: it is another one since `rev`) |
| `POST /api/skills/move {from, name, to, keep?, replace?}` | move or copy it |
| `POST /api/skills/remove {place, name}` · `/undo {change}` | take it away · take a change back |
| `POST /api/sessions/{id}/skills/load {force?}` | load a running session's own ones now |

A `place` is `{level: "session", session}`, `{level: "project", project}` or
`{level: "everywhere", account?}`. An answer names it as it really is: a folder
within a repository is that repository, a token account the Default. Every change
goes out as `{t:"skills"}`, also to the computers paired with this one.

## Tests

`bun scripts/skill-fronts.mjs` makes many odd front matters with what Claude
Code's own reader takes from them, and an ignored test compares ours (the
script's head says how): run it after a change to `skills/text.rs`, and when a
new Claude Code reads skills otherwise.

`cargo test --lib skills` (reading, checking, undoing, sources), `--test
skills` (the API, with a server of ours in GitHub's place), `--test moves`
(travelling with a session), and on the Mac `--test owned` (one session
through adding, a turn, a restart and a fork, with the fake CLI). The pages:
`pages/skills`, `session-detail/session-skills`, `core/skills*`, and
`session-detail/remote-session` for a session on another computer. No test
touches a real `~/.claude/skills`.
