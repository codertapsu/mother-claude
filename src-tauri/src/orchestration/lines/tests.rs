//! A lead, two roles in worktrees of their own that build and review each
//! other's work, and what else is merged meanwhile: random sequences on a
//! real board with real git, in which sessions end between two commands,
//! starts fail, roles ignore what they were given or merge what they like,
//! and conflicts stop them. What a merge takes in is compared with what was
//! accepted and with what the lead heard ([`brings`]).
//!
//! Every run takes a few seeds; `MC_LINES=<first>..<last>` with
//! `many_sequences` (`--ignored`) takes those. A failure says its seed and all
//! that happened.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::*;
use crate::orchestration::board::{
    Actor, FindingDraft, Outcome, ReviewRule, RoleRef, TaskDraft, TaskPatch, TaskReport,
    VerdictDraft, REVIEWS_AHEAD,
};
use crate::orchestration::templates::Stage;

const ROLES: [&str; 2] = ["ann", "ben"];

/// A small generator of its own (splitmix64): a seed is a sequence.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

struct Sim {
    _dir: tempfile::TempDir,
    op: code::GitOp,
    git: GitRunner,
    home: PathBuf,
    b: Board,
    rule: ReviewRule,
    rng: Rng,
    now: i64,
    files: u64,
    /// The task each role holds.
    hold: [Option<u64>; 2],
    /// Every commit a role made.
    made: Vec<String>,
    /// The tasks whose role left out commands it was given, or merged work
    /// nobody accepted into them of its own accord.
    unruly: BTreeSet<u64>,
    /// The ones the team's code was merged into by the role itself: their
    /// diff holds more than their own.
    caught_up: BTreeSet<u64>,
    log: Vec<String>,
}

impl Sim {
    fn new(seed: u64, staged: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("shop");
        std::fs::create_dir(&home).unwrap();
        let git = GitRunner::new().isolated();
        let op = git.begin().unwrap();
        let mut sim = Self {
            _dir: dir,
            op,
            git,
            home: home.clone(),
            b: Board::new("/shop"),
            rule: ReviewRule {
                reviews: true,
                stages: match staged {
                    true => vec![Stage {
                        id: "check".into(),
                        by: "builder".into(),
                        ..Default::default()
                    }],
                    false => Vec::new(),
                },
                roles: Self::roles(),
                lead: Some("lead".into()),
                ..Default::default()
            },
            rng: Rng(seed),
            now: 10,
            files: 0,
            hold: [None; 2],
            made: Vec::new(),
            unruly: BTreeSet::new(),
            caught_up: BTreeSet::new(),
            log: Vec::new(),
        };
        sim.g(&home, &["init", "-q", "-b", "main"]);
        sim.write(&home, "shared.txt", "the first line\n");
        sim.g(&home, &["add", "shared.txt"]);
        sim.g(&home, &["commit", "-q", "-m", "the project"]);
        for (who, role) in ROLES.iter().enumerate() {
            let (tree, branch) = (sim.tree(who), format!("worktree-{role}"));
            let tree = tree.to_str().unwrap();
            sim.g(&home, &["worktree", "add", "-q", "-b", &branch, tree]);
        }
        sim.b.keep_merges(true, 1);
        sim
    }

    fn roles() -> Vec<RoleRef> {
        let mut all = vec![RoleRef::new("lead", None)];
        all.extend(ROLES.iter().map(|r| RoleRef::new(r, Some("builder"))));
        all
    }

    fn lead() -> Actor {
        Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        }
    }

    fn tree(&self, who: usize) -> PathBuf {
        self.home.join(".claude/worktrees").join(ROLES[who])
    }

    fn say(&mut self, what: String) {
        self.log.push(what);
    }

    #[track_caller]
    fn check(&self, ok: bool, what: &str) {
        assert!(ok, "{what}\n{}", self.log.join("\n"));
    }

    fn g(&self, at: &Path, args: &[&str]) -> String {
        let out = self.op.git(at, args);
        out.unwrap_or_else(|e| panic!("git {args:?}: {e}\n{}", self.log.join("\n")))
    }

    fn lines_of(&self, at: &Path, args: &[&str]) -> Vec<String> {
        self.g(at, args).lines().map(str::to_string).collect()
    }

    fn write(&self, at: &Path, file: &str, text: &str) {
        std::fs::write(at.join(file), text).unwrap();
    }

    fn main(&self) -> String {
        self.g(&self.home, &["rev-parse", "main"])
    }

    fn head(&self, who: usize) -> String {
        self.g(&self.tree(who), &["rev-parse", "HEAD"])
    }

    /// One commit at `at`: a file of its own, now and then a line in the one
    /// they share.
    fn commit(&mut self, at: &Path, says: &str) -> String {
        self.files += 1;
        let n = self.files;
        let mut file = format!("f{n}.txt");
        self.write(at, &file, says);
        if self.rng.chance(15) {
            file = "shared.txt".into();
            let mut text = std::fs::read_to_string(at.join(&file)).unwrap();
            text.push_str(&format!("{says} {n}\n"));
            self.write(at, &file, &text);
            std::fs::remove_file(at.join(format!("f{n}.txt"))).unwrap();
        }
        self.g(at, &["add", &file]);
        self.g(at, &["commit", "-q", "-m", &format!("{says}: {n}")]);
        self.g(at, &["rev-parse", "HEAD"])
    }

    /// What git is in the middle of at `at` is ended: both sides of each
    /// conflict are kept.
    fn settle(&mut self, at: &Path) {
        for _ in 0..60 {
            let Some(what) = code::head_state(&self.git, at).unwrap().under_way else {
                return;
            };
            let open = ["diff", "--name-only", "--diff-filter=U"];
            for file in self.lines_of(at, &open) {
                let text = std::fs::read_to_string(at.join(&file)).unwrap_or_default();
                let marks = ["<<<<<<<", "=======", ">>>>>>>", "|||||||"];
                let kept = text
                    .lines()
                    .filter(|l| !marks.iter().any(|m| l.starts_with(m)));
                let kept: String = kept.map(|l| format!("{l}\n")).collect();
                self.write(at, &file, &kept);
                self.g(at, &["add", &file]);
            }
            let next: &[&str] = match what.as_str() {
                "a merge" => &["commit", "-q", "--no-edit"],
                _ => &["cherry-pick", "--continue"],
            };
            let ran = self
                .op
                .cmd(at)
                .args(next)
                .env("GIT_EDITOR", "true")
                .output();
            if !ran.unwrap().success && what != "a merge" {
                // (Nothing of it is left once the conflict is resolved.)
                let still = self.lines_of(at, &open);
                if still.is_empty() {
                    let skip = self.op.cmd(at).args(["cherry-pick", "--skip"]);
                    skip.env("GIT_EDITOR", "true").output().unwrap();
                }
            }
        }
        self.check(false, "what is under way never ends");
    }

    /// A role runs `command` as its shell would.
    fn run(&mut self, who: usize, command: &str) {
        let at = self.tree(who);
        let mut words: Vec<String> = Vec::new();
        for (n, part) in command.split('"').enumerate() {
            match n % 2 {
                0 => words.extend(part.split(' ').filter(|w| !w.is_empty()).map(String::from)),
                _ => words.push(part.to_string()),
            }
        }
        let out = self.op.cmd(&at).args(&words[1..]).output().unwrap();
        self.say(format!("  {}: {command} → {}", ROLES[who], out.code));
        if out.success {
            return;
        }
        // It committed what stopped it by hand, as it was told to commit, and
        // would call that done.
        let picks = command.contains("cherry-pick");
        let state = code::head_state(&self.git, &at).unwrap();
        self.check(
            state.under_way.is_some(),
            &format!("{command}: {}", out.stderr),
        );
        if picks && self.rng.chance(40) {
            for file in self.lines_of(&at, &["diff", "--name-only", "--diff-filter=U"]) {
                self.g(&at, &["add", &file]);
            }
            let commit = self
                .op
                .cmd(&at)
                .args(["commit", "-q", "--allow-empty", "-m", "by hand"]);
            commit.output().unwrap();
            self.say("  (committed by hand in the middle)".into());
            return;
        }
        self.settle(&at);
    }

    fn place<'a>(&'a self, path: &'a Path, newest: &'a str) -> Place<'a> {
        Place {
            git: &self.git,
            path,
            unmade: false,
            newest: Some(newest),
        }
    }

    /// Task `id` goes to `who`, as the launcher's loop hands it out: the
    /// commands it is given.
    fn give(&mut self, who: usize, id: u64) -> Vec<String> {
        let (role, path, newest) = (ROLES[who], self.tree(who), self.main());
        let session = format!("s-{role}");
        let task = self.b.get(id).unwrap().clone();
        let ask = Ask::of(&self.b, &task, role);
        let begun = begin(&self.place(&path, &newest), &ask).unwrap();
        self.check(begun.is_some(), "there is always something to bring");
        self.now += 1;
        let r = RoleRef::new(role, Some("builder"));
        self.b.assign(id, &session, &r, self.now).unwrap();
        let t = self
            .b
            .begin(id, &session, begun.unwrap(), self.now)
            .unwrap();
        let start = t.start.unwrap();
        self.say(format!(
            "{role} gets task {id}{} from {}: apart {:?}",
            if t.review_of.is_some() {
                " (a review)"
            } else {
                ""
            },
            short_commit(&start.tip),
            start.apart.iter().map(|a| a.task).collect::<Vec<_>>()
        ));
        self.hold[who] = Some(id);
        if start.busy {
            self.settle(&path);
        }
        start.commands
    }

    /// `who` runs `commands`, each by itself, and what stops one is settled.
    fn obey(&mut self, who: usize, commands: &[String]) {
        for c in commands {
            self.run(who, c);
        }
        self.settle(&self.tree(who));
    }

    /// [`Self::give`], and what the role makes of it.
    fn hand(&mut self, who: usize, id: u64) {
        let all = self.give(who, id);
        let (path, newest) = (self.tree(who), self.main());
        let task = self.b.get(id).unwrap().clone();
        let review = task.is_review();
        let n = all.len() as u64;
        match self.rng.below(100) {
            // Its session ends in the middle and starts again.
            0..=19 if n > 0 => {
                let ran = self.rng.below(n + 1) as usize;
                self.obey(who, &all[..ran]);
                self.say(format!("  its session starts again after {ran} of {n}"));
                let left = left(&self.place(&path, &newest), &task).unwrap();
                if let Some(left) = left {
                    self.b.still_to_run(id, left);
                }
                let left = self.b.get(id).unwrap().start.clone().unwrap().commands;
                self.obey(who, &left);
            }
            // Its start failed, or it was stopped: the task goes back.
            20..=29 => {
                let ran = self.rng.below(n + 1) as usize;
                self.obey(who, &all[..ran]);
                self.give_back(who);
                return;
            }
            // It ignores them, or runs the last alone (never a reset: what it
            // leaves then is on no branch, as after any of its own).
            30..=37 if n > 0 && !review => {
                self.unruly.insert(id);
                let last = &all[n as usize - 1];
                if self.rng.chance(40) && n > 1 && !last.contains(" reset ") {
                    self.obey(who, std::slice::from_ref(last));
                }
            }
            _ => self.obey(who, &all),
        }
        if review {
            let tip = task.start.unwrap().tip;
            self.check(self.head(who) == tip, "a review reads that commit");
        }
    }

    fn give_back(&mut self, who: usize) {
        self.now += 1;
        let session = format!("s-{}", ROLES[who]);
        self.b.release(&session, "its session ended", self.now);
        self.say(format!("  {} gives it back", ROLES[who]));
        self.hold[who] = None;
    }

    /// A role works on the task it holds.
    fn work(&mut self, who: usize, id: u64) {
        let at = self.tree(who);
        for _ in 0..self.rng.below(3) + u64::from(!self.rng.chance(10)) {
            let c = self.commit(&at, &format!("task {id}"));
            self.say(format!("  {} commits {}", ROLES[who], short_commit(&c)));
            self.made.push(c);
        }
        if self.rng.chance(12) {
            self.say(format!("  {} merges main itself", ROLES[who]));
            self.run(who, "git merge -q --no-edit main");
            self.settle(&at);
            self.caught_up.insert(id);
        }
        if self.rng.chance(7) {
            let others = self.b.others(ROLES[who], id);
            let open = |o: &&Other| o.state != OtherState::Accepted;
            if let Some(o) = others.iter().find(open).cloned() {
                self.say(format!("  {} merges task {}'s work", ROLES[who], o.task));
                self.run(who, &format!("git merge -q --no-edit {}", o.commit));
                self.settle(&at);
                self.unruly.insert(id);
            }
        }
    }

    /// A role says its task is done, and does what it is told until it is.
    fn finish(&mut self, who: usize, id: u64) {
        let (role, path) = (ROLES[who], self.tree(who));
        let obeyed = !self.unruly.contains(&id);
        for round in 0.. {
            self.check(round < 6, "it is refused for ever");
            let state = code::head_state(&self.git, &path).unwrap();
            if let Some(what) = &state.under_way {
                self.say(format!("  refused: {}", &end_first(what)[..40]));
                self.settle(&path);
                continue;
            }
            if state.is_dirty() {
                self.g(&path, &["commit", "-q", "-am", &format!("task {id}: rest")]);
                continue;
            }
            let (head, newest) = (state.head.unwrap(), self.main());
            let task = self.b.get(id).unwrap().clone();
            let others = self.b.others(role, id);
            let e = end(&self.place(&path, &newest), role, &task, &others, &head).unwrap();
            if !e.carries.is_empty() {
                let why = move_off_first(&e);
                self.say(format!("  refused: {}", &why[..70]));
                self.check(!obeyed, "it did all it was told");
                self.b.moves_off(id, &head, e.commands.clone());
                for c in &e.commands {
                    self.run(who, c);
                }
                continue;
            }
            if e.came_in == Some(CameIn::Missing) {
                self.say("  refused: the code is missing".into());
                self.check(!obeyed, "it did all it was told");
                self.b.still_to_run(id, e.commands.clone());
                for c in &e.commands {
                    self.run(who, c);
                }
                self.settle(&path);
                continue;
            }
            self.now += 1;
            let actor = Actor::Session {
                session: format!("s-{role}"),
                role: role.into(),
                lead: false,
            };
            let report = TaskReport {
                summary: "Built it".into(),
                ..Default::default()
            };
            let done = Outcome::Done;
            let rule = self.rule.clone();
            (self
                .b
                .finish_with(id, report, done, &rule, &actor, self.now))
            .unwrap();
            self.b.end_work(id, Some(head.clone()), false, false);
            if let Some(CameIn::At(base)) = &e.came_in {
                self.b.began_at(id, base, false);
            }
            self.b.keep_along(id, e.along.clone());
            self.say(format!(
                "{role} finished task {id} at {}, with {:?}",
                short_commit(&head),
                e.along.iter().map(|a| a.task).collect::<Vec<_>>()
            ));
            self.holds_no_more(id, &task, &head, &newest);
            break;
        }
        self.hold[who] = None;
        // Its diff is its own work alone.
        let work = self.b.get(id).unwrap().work.clone().unwrap();
        let range = format!("{}..{}", work.base.unwrap(), work.head.unwrap());
        if obeyed && !self.caught_up.contains(&id) {
            let says = self.lines_of(&path, &["log", "--no-merges", "--format=%s", &range]);
            let own = |s: &String| s.starts_with(&format!("task {id}:")) || s == "by hand";
            self.check(says.iter().all(own), &format!("its diff: {says:?}"));
        }
    }

    /// The finished work of `task` holds none of what was apart from it, asked
    /// commit by commit; and the one of a role that did as it was told
    /// nothing that no task has, or that was turned down before it began.
    fn holds_no_more(&mut self, id: u64, task: &Task, head: &str, newest: &str) {
        let start = task.start.as_ref().unwrap();
        let holds = |a: &str, b: &str| {
            let args = ["merge-base", "--is-ancestor", b, a];
            self.op.cmd(&self.home).args(args).ok().unwrap()
        };
        let state = |id: u64| self.b.get(id).unwrap().status;
        for a in &start.apart {
            let may = [
                Some(start.tip.as_str()),
                start.stays.as_deref(),
                Some(newest),
            ];
            let may = may.into_iter().flatten().any(|c| holds(c, &a.commit));
            let bad = !may && state(a.task) != TaskStatus::Done && holds(head, &a.commit);
            self.check(!bad, &format!("task {id} holds task {}'s work", a.task));
        }
        let along = &self.b.get(id).unwrap().work.as_ref().unwrap().along;
        let stray = along.iter().any(|a| a.task == 0);
        let obeyed = !self.unruly.contains(&id);
        self.check(!(stray && obeyed), "work of no task in it");
    }

    /// What a merge of task `id` would take in that nobody accepted is what
    /// the lead hears.
    fn accepted(&mut self, id: u64) {
        self.now += 1;
        self.b.settle(self.now);
        let task = self.b.get(id).unwrap().clone();
        let work = task.work.clone().unwrap();
        let (head, told) = (work.head.clone().unwrap(), brings(&self.b, &task));
        self.say(format!("task {id} is accepted. {told}"));
        let heads = |done: bool| {
            let of = |t: &&Task| (t.status == TaskStatus::Done) == done && !t.is_review();
            let all = self.b.tasks.iter().filter(of);
            all.filter_map(|t| Some((t.id, t.work.as_ref()?.head.clone()?)))
                .collect::<BTreeMap<_, _>>()
        };
        let mut but: Vec<String> = heads(true).into_values().filter(|h| *h != head).collect();
        for a in &work.along {
            let named = match a.task {
                0 => told.contains("no task has"),
                t => told.contains(&format!("task {t} (")),
            };
            if named {
                but.push(a.commit.clone());
            }
        }
        but.push(self.main());
        let but: Vec<&str> = but.iter().map(String::as_str).collect();
        let list = [
            "rev-list",
            "--no-merges",
            "--format=%s",
            "--no-commit-header",
        ];
        let mut args: Vec<&str> = list.to_vec();
        args.push(&head);
        let but: Vec<String> = but.iter().map(|c| format!("^{c}")).collect();
        args.extend(but.iter().map(String::as_str));
        let silent = self.lines_of(&self.home, &args);
        let own = |s: &String| s.starts_with(&format!("task {id}:")) || s == "by hand";
        let silent: Vec<&String> = silent.iter().filter(|s| !own(s)).collect();
        self.check(silent.is_empty(), &format!("untold: {silent:?}"));
    }

    /// The lead accepts task `id`, sends it back or cancels it.
    fn rules(&mut self, id: u64, to: TaskStatus) {
        self.now += 1;
        let patch = TaskPatch {
            status: Some(to),
            ..Default::default()
        };
        let (roles, rule) = (Self::roles(), self.rule.clone());
        let lead = Self::lead();
        let done = self
            .b
            .update_with(id, patch, &lead, &roles, &rule, self.now);
        if done.is_err() {
            return;
        }
        self.say(format!("the lead: task {id} → {to:?}"));
        for h in self.hold.iter_mut().filter(|h| **h == Some(id)) {
            *h = None;
        }
        if to == TaskStatus::Done {
            self.accepted(id);
        }
    }

    /// The lead writes a task for `who`.
    fn writes(&mut self, who: usize) -> u64 {
        self.now += 1;
        let draft = TaskDraft {
            title: "Part".into(),
            goal: "Do it".into(),
            role: Some(ROLES[who].into()),
            ..Default::default()
        };
        let (roles, lead) = (Self::roles(), Self::lead());
        self.b
            .create(draft, &lead, &roles, self.now)
            .unwrap()
            .task
            .id
    }

    /// The lead looks at what waits, merges, changes its mind, and others
    /// commit to main.
    fn lead_acts(&mut self) {
        let all: Vec<(u64, TaskStatus, bool)> = (self.b.tasks.iter())
            .filter(|t| !t.is_review())
            .map(|t| (t.id, t.status, t.stage().is_some()))
            .collect();
        for (id, status, staged) in all {
            let to = match status {
                TaskStatus::Review if !staged && self.rng.chance(45) => match self.rng.below(100) {
                    0..=54 => TaskStatus::Done,
                    55..=89 => TaskStatus::Todo,
                    _ => TaskStatus::Cancelled,
                },
                TaskStatus::Done if self.rng.chance(4) => TaskStatus::Todo,
                TaskStatus::Todo | TaskStatus::Claimed if self.rng.chance(5) => {
                    TaskStatus::Cancelled
                }
                _ => continue,
            };
            self.rules(id, to);
        }
        self.b.settle(self.now);
        for (id, commit, _) in self.b.unmerged() {
            if self.rng.chance(55) {
                self.merge(id, &commit);
            }
        }
        // It takes in what it has yet to accept.
        if self.rng.chance(4) {
            let waits = |t: &&Task| t.status == TaskStatus::Review && !t.is_review();
            let next = self.b.tasks.iter().find(waits).and_then(|t| {
                let head = t.work.as_ref()?.head.clone()?;
                Some((t.id, head))
            });
            if let Some((id, head)) = next {
                self.merge(id, &head);
            }
        }
        if self.rng.chance(30) {
            let home = self.home.clone();
            self.commit(&home, "somebody else");
            self.say("main moves on".into());
        }
    }

    fn merge(&mut self, id: u64, commit: &str) {
        let home = self.home.clone();
        let says = format!("merge task {id}");
        let merge = ["merge", "-q", "--no-ff", "-m", &says, commit];
        self.op.cmd(&home).args(merge).output().unwrap();
        self.settle(&home);
        self.say(format!(
            "main takes in task {id} ({})",
            short_commit(commit)
        ));
        self.now += 1;
        self.b.merges_found(&[(id, commit.to_string())], self.now);
    }

    /// What role `who` does next.
    fn role_acts(&mut self, who: usize) {
        let role = ROLES[who];
        if let Some(id) = self.hold[who] {
            let task = self.b.get(id).unwrap().clone();
            if task.is_review() {
                return self.verdict(who, &task);
            }
            match self.rng.below(100) {
                0..=69 => {
                    self.work(who, id);
                    self.finish(who, id);
                    if self.rng.chance(12) {
                        self.write(&self.tree(who), "shared.txt", "left behind\n");
                    }
                }
                70..=84 => {
                    self.work(who, id);
                    self.give_back(who);
                }
                _ => self.work(who, id),
            }
            return;
        }
        let me = RoleRef::new(role, Some("builder"));
        let mine = |t: &&Task| t.role.as_deref() == Some(role) && t.stage().is_some();
        let in_review = self.b.tasks.iter().filter(mine).count();
        let ready = |t: &&Task| {
            let back = t.work.as_ref().is_some_and(|w| w.head.is_some());
            t.status == TaskStatus::Todo
                && t.is_for(&me)
                && crate::orchestration::board::may_take(&self.b.tasks, t, role)
                && (in_review < REVIEWS_AHEAD || back || t.is_review())
        };
        let ready: Vec<u64> = self.b.tasks.iter().filter(ready).map(|t| t.id).collect();
        if !ready.is_empty() && self.rng.chance(85) {
            let id = ready[self.rng.below(ready.len() as u64) as usize];
            return self.hand(who, id);
        }
        if self.b.tasks.iter().filter(|t| !t.is_review()).count() < 9 && self.rng.chance(60) {
            self.writes(who);
        }
    }

    /// A review ends with its verdict.
    fn verdict(&mut self, who: usize, review: &Task) {
        let of = review.review_of.unwrap();
        self.now += 1;
        let ok = self.rng.chance(60);
        let draft = VerdictDraft {
            verdict: if ok { "approve" } else { "changes" }.into(),
            summary: "Read".into(),
            findings: match ok {
                true => Vec::new(),
                false => vec![FindingDraft {
                    severity: "important".into(),
                    text: "It loses the last line".into(),
                    ..Default::default()
                }],
            },
            ..Default::default()
        };
        let actor = Actor::Session {
            session: format!("s-{}", ROLES[who]),
            role: ROLES[who].into(),
            lead: false,
        };
        let rule = self.rule.clone();
        self.b
            .review(review.id, draft, &actor, &rule, self.now)
            .unwrap();
        self.say(format!("{} on task {of}: {ok}", ROLES[who]));
        self.hold[who] = None;
        if self.b.get(of).unwrap().status == TaskStatus::Done {
            self.accepted(of);
        }
    }

    fn step(&mut self) {
        // The reviews a finished task waits for are opened.
        let due: Vec<u64> = (self.b.tasks.iter())
            .filter(|t| t.stage().is_some_and(|s| s.child.is_none()))
            .map(|t| t.id)
            .collect();
        for id in due {
            self.now += 1;
            let rule = self.rule.clone();
            self.b.open_review(id, &rule, self.now);
        }
        // (A review whose task moved on is over.)
        for who in 0..2 {
            let over = |id: u64| !self.b.get(id).is_some_and(|t| t.status.held());
            if self.hold[who].is_some_and(over) {
                self.hold[who] = None;
            }
        }
        let who = self.rng.below(2) as usize;
        self.role_acts(who);
        self.lead_acts();
        // No commit a role made is on no branch.
        let known: BTreeSet<String> = self
            .lines_of(&self.home, &["rev-list", "--all"])
            .into_iter()
            .collect();
        let lost: Vec<&String> = self.made.iter().filter(|c| !known.contains(*c)).collect();
        self.check(lost.is_empty(), &format!("on no branch: {lost:?}"));
    }
}

/// What a role does of `id` that does all it is told: one commit.
fn does(sim: &mut Sim, who: usize, id: u64) {
    let all = sim.give(who, id);
    sim.obey(who, &all);
    let c = sim.commit(&sim.tree(who), &format!("task {id}"));
    sim.made.push(c);
    sim.finish(who, id);
}

/// What the team merged is its own, whatever becomes of the task it was: a
/// task that holds it is never refused for it, nor when its role brought the
/// newest code in itself.
#[test]
fn work_the_team_has_already_refuses_no_other_task() {
    let mut sim = Sim::new(7, false);
    let one = sim.writes(0);
    does(&mut sim, 0, one);
    sim.rules(one, TaskStatus::Done);
    let (_, commit, _) = sim.b.unmerged()[0].clone();
    sim.merge(one, &commit);
    sim.rules(one, TaskStatus::Todo);
    let two = sim.writes(0);
    let all = sim.give(0, two);
    assert!(sim
        .b
        .get(two)
        .unwrap()
        .start
        .as_ref()
        .unwrap()
        .apart
        .is_empty());
    sim.obey(0, &all);
    let c = sim.commit(&sim.tree(0), &format!("task {two}"));
    sim.made.push(c);
    let home = sim.home.clone();
    sim.commit(&home, "somebody else");
    sim.obey(0, &["git merge -q --no-edit main".to_string()]);
    sim.caught_up.insert(two);
    sim.finish(0, two);
    assert_eq!(sim.b.get(two).unwrap().status, TaskStatus::Review);

    // Merged before it was accepted: as little a reason.
    let head = sim.head(0);
    sim.merge(two, &head);
    let three = sim.writes(0);
    does(&mut sim, 0, three);
}

/// What a finished work brought along is not forgotten with its next round,
/// nor with what its other task became: here the commits of a cancelled task
/// its role never left, and an older version of a task that was done again.
#[test]
fn what_comes_along_is_told_in_every_later_round() {
    let mut sim = Sim::new(8, false);
    let one = sim.writes(0);
    let all = sim.give(0, one);
    sim.obey(0, &all);
    let c = sim.commit(&sim.tree(0), &format!("task {one}"));
    sim.made.push(c);
    sim.give_back(0);
    sim.rules(one, TaskStatus::Cancelled);
    // It runs nothing it is told, and its work is sent back once.
    let two = sim.writes(0);
    let home = sim.home.clone();
    sim.commit(&home, "somebody else");
    sim.give(0, two);
    sim.unruly.insert(two);
    let c = sim.commit(&sim.tree(0), &format!("task {two}"));
    sim.made.push(c);
    sim.finish(0, two);
    sim.rules(two, TaskStatus::Todo);
    does(&mut sim, 0, two);
    let told = brings(&sim.b, sim.b.get(two).unwrap());
    assert!(
        told.contains("that its role's worktree held before"),
        "{told}"
    );

    // On the last one, which is done again on a line of its own since.
    let three = sim.writes(0);
    does(&mut sim, 0, three);
    sim.rules(two, TaskStatus::Todo);
    does(&mut sim, 0, two);
    sim.rules(two, TaskStatus::Todo);
    let told = brings(&sim.b, sim.b.get(three).unwrap());
    assert!(told.contains(&format!("task {two} (")), "{told}");
    sim.rules(three, TaskStatus::Done);
}

/// Accepted work that is not merged yet stays under the next task, also when
/// the worktree went on to other work since: that one's diff is its own.
#[test]
fn a_task_on_accepted_work_shows_its_own_change_alone() {
    let mut sim = Sim::new(9, false);
    let one = sim.writes(0);
    does(&mut sim, 0, one);
    sim.rules(one, TaskStatus::Done);
    let two = sim.writes(0);
    does(&mut sim, 0, two);
    sim.rules(two, TaskStatus::Todo);
    let home = sim.home.clone();
    sim.commit(&home, "somebody else");
    let three = sim.writes(0);
    does(&mut sim, 0, three);
    let start = sim.b.get(three).unwrap().start.clone().unwrap();
    let under: Vec<u64> = start.under.iter().map(|a| a.task).collect();
    assert_eq!((start.commands.len(), under), (3, vec![one]), "{start:?}");
    assert_eq!(start.apart[0].task, two);
}

/// Its session ends, or its start fails, before it ran what it was given: the
/// worktree still holds a cancelled task's work — and the team's code already,
/// which is no sign that nothing is left to run.
#[test]
fn a_restart_before_its_first_commands_forgets_none_of_them() {
    let mut sim = Sim::new(11, false);
    let one = sim.writes(0);
    let all = sim.give(0, one);
    sim.obey(0, &all);
    sim.commit(&sim.tree(0), &format!("task {one}"));
    sim.give_back(0);
    sim.rules(one, TaskStatus::Cancelled);
    let two = sim.writes(0);
    let all = sim.give(0, two);
    assert_eq!(all.len(), 2, "a branch and a reset: {all:?}");
    let still = |sim: &Sim| {
        let (path, newest) = (sim.tree(0), sim.main());
        let task = sim.b.get(two).unwrap().clone();
        left(&sim.place(&path, &newest), &task).unwrap()
    };
    assert_eq!(still(&sim).as_ref(), Some(&all));
    sim.give_back(0);
    assert_eq!(sim.give(0, two), all, "handed out again");
    sim.run(0, &all[0]);
    assert_eq!(still(&sim).as_deref(), Some(&all[1..]));
    sim.obey(0, &all[1..]);
    assert_eq!(still(&sim), Some(Vec::new()));
    assert_eq!(sim.head(0), sim.main());

    // So does one that comes back, in a worktree that holds its work and a
    // cancelled task's on top of it.
    sim.commit(&sim.tree(0), &format!("task {two}"));
    sim.finish(0, two);
    let done = sim.head(0);
    let three = sim.writes(0);
    let all = sim.give(0, three);
    sim.obey(0, &all);
    sim.commit(&sim.tree(0), &format!("task {three}"));
    sim.give_back(0);
    sim.rules(three, TaskStatus::Cancelled);
    sim.rules(two, TaskStatus::Todo);
    let all = sim.give(0, two);
    assert!(all[1].ends_with(&format!("reset --hard {done}")), "{all:?}");
    sim.give_back(0);
    assert_eq!(sim.give(0, two), all, "handed out again");
    sim.obey(0, &all);
    sim.commit(&sim.tree(0), &format!("task {two}"));
    sim.finish(0, two);
}

/// The commits that leave other work stop at a conflict, and its role commits
/// that by hand: the others are still to come, so its work is not done.
#[test]
fn a_pick_committed_by_hand_in_the_middle_is_no_finish() {
    let mut sim = Sim::new(10, false);
    let at = sim.tree(0);
    let writes = |sim: &Sim, file: &str, text: &str, says: &str| {
        sim.write(&at, file, text);
        sim.g(&at, &["add", file]);
        sim.g(&at, &["commit", "-q", "-m", says]);
    };
    let one = sim.writes(0);
    sim.give(0, one);
    let first = "the first line\n";
    writes(
        &sim,
        "shared.txt",
        &format!("{first}one\n"),
        "task 1: a line",
    );
    sim.finish(0, one);
    sim.rules(one, TaskStatus::Todo);
    // On top of that, which it was told to leave.
    let two = sim.writes(0);
    sim.give(0, two);
    writes(
        &sim,
        "shared.txt",
        &format!("{first}one\ntwo\n"),
        "task 2: its line",
    );
    writes(&sim, "c.txt", "c\n", "task 2: more");
    writes(&sim, "d.txt", "d\n", "task 2: and more");
    let (head, newest) = (sim.head(0), sim.main());
    let (task, others) = (sim.b.get(two).unwrap().clone(), sim.b.others("ann", two));
    let e = end(&sim.place(&at, &newest), "ann", &task, &others, &head).unwrap();
    assert_eq!(e.carries[0].task, one);
    let ran = |c: &String| {
        let words: Vec<&str> = c.split(' ').skip(1).collect();
        sim.op.cmd(&at).args(words).ok().unwrap()
    };
    let ran: Vec<bool> = e.commands.iter().map(ran).collect();
    assert_eq!(ran, [true, true, false], "{:?}", e.commands);
    sim.g(&at, &["add", "shared.txt"]);
    sim.g(&at, &["commit", "-q", "-m", "by hand"]);
    let state = code::head_state(&sim.git, &at).unwrap();
    assert_eq!(state.under_way.as_deref(), Some("a cherry-pick"));
    assert!(!state.is_dirty() && !at.join("c.txt").exists());
    sim.settle(&at);
    assert!(at.join("c.txt").is_file() && at.join("d.txt").is_file());
    assert_eq!(code::head_state(&sim.git, &at).unwrap().under_way, None);
}

/// The lead that merges a task hears of the other work it brings by what
/// became of that since, and of nothing that was accepted.
#[test]
fn what_else_a_merge_takes_in_is_told_by_what_became_of_it() {
    let mut b = Board::new("/shop");
    let states = [
        (TaskStatus::Done, None),
        (TaskStatus::Review, Some("which waits for your look")),
        (TaskStatus::Todo, Some("which was sent back")),
        (TaskStatus::Cancelled, Some("which was cancelled")),
        (TaskStatus::Failed, Some("which failed")),
        (TaskStatus::Done, None),
    ];
    for (status, _) in states {
        let draft = TaskDraft {
            title: "Part".into(),
            goal: "Do it".into(),
            role: Some("ann".into()),
            ..Default::default()
        };
        b.create(draft, &Sim::lead(), &Sim::roles(), 1).unwrap();
        b.tasks.last_mut().unwrap().status = status;
    }
    let at = |n: u64| format!("{n}").repeat(40);
    let of = |tasks: &[u64]| {
        let of = |n: &u64| Apart {
            task: *n,
            commit: at(*n),
        };
        let mut t = b.get(6).unwrap().clone();
        t.work = Some(Work {
            along: tasks.iter().map(of).collect(),
            ..Default::default()
        });
        brings(&b, &t)
    };
    assert_eq!(of(&[]), "");
    assert_eq!(of(&[1]), "", "accepted");
    for (n, (_, said)) in states.iter().enumerate() {
        if let Some(said) = said {
            let n = n as u64 + 1;
            let named = format!("task {n} ({}), {said}.", &at(n)[..12]);
            assert!(of(&[1, n]).contains(&named), "{}", of(&[1, n]));
        }
    }
    let all = of(&[3, 0, 9]);
    assert!(
        all.starts_with("Its commit brings along work nobody accepted: task 3 (333333333333), ")
            && all.contains("; commits up to 000000000000 that its role's worktree held before")
            && all.contains("task 9 (999999999999), which is gone from the board."),
        "{all}"
    );
}

/// The sequences of each kind every run plays. (Windows takes several times
/// as long to start a git.)
const FEW: u64 = if cfg!(windows) { 1 } else { 2 };

/// One sequence of `steps`.
fn play(seed: u64, staged: bool, steps: usize) {
    let mut sim = Sim::new(seed, staged);
    sim.say(format!("── seed {seed}, staged {staged}"));
    for _ in 0..steps {
        sim.step();
    }
}

/// What nobody accepted never comes along with a task of a team that reviews
/// each, unless the lead hears of it.
#[test]
fn with_review_stages_a_merge_takes_in_what_was_accepted() {
    (1..=FEW).for_each(|seed| play(seed, true, 22));
}

/// Without them a role's next task stands on its last one: the lead hears
/// what of that it has not accepted.
#[test]
fn without_review_stages_the_lead_hears_what_else_a_merge_takes_in() {
    (1..=FEW).for_each(|seed| play(seed, false, 22));
}

/// Many of both, six at a time: `MC_LINES=0..300 cargo test --lib
/// many_sequences -- --ignored`.
#[test]
#[ignore = "minutes of git: for a change of what this is about"]
fn many_sequences() {
    let named = std::env::var("MC_LINES").unwrap_or_else(|_| "0..60".into());
    let (first, last) = named.split_once("..").expect("<first>..<last>");
    let (first, last): (u64, u64) = (first.parse().unwrap(), last.parse().unwrap());
    let next = std::sync::atomic::AtomicU64::new(first);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if seed >= last {
                    return;
                }
                for staged in [true, false] {
                    let ran = std::panic::catch_unwind(|| play(seed, staged, 30));
                    if ran.is_err() {
                        failed.lock().unwrap().push((seed, staged));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{} failed: {failed:?}", failed.len());
}
