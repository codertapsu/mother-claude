//! Bringing a role's worktree to the code its next task starts from: the
//! commands are run as the role runs them, one by one, and what they leave
//! is what the task starts on — nothing of the role's lost.

use super::*;
use crate::machines::code::{
    bring_up, came_in, left_to_run, may_run, merge_command, move_off, new_in, verb_of, Bring,
    BringUp, MoveOff, Steps,
};

/// The team's repository (`src`, on main) and a role's worktree of it as
/// Claude Code makes one.
struct Team {
    w: World,
    dev: PathBuf,
}

const KEEP: &str = "mother-claude/kept/dev-8";

/// What commits what nobody had committed there.
const LOOSE: &str = "git commit --no-gpg-sign -m \"Kept by Mother Claude: not committed when the \
                     next task began\"";

fn list(of: &[&str]) -> Vec<String> {
    of.iter().map(|c| c.to_string()).collect()
}

/// A command's words, as a shell reads them.
fn words(command: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (n, part) in command.split('"').enumerate() {
        match n % 2 {
            0 => out.extend(part.split(' ').filter(|w| !w.is_empty()).map(String::from)),
            _ => out.push(part.to_string()),
        }
    }
    out
}

impl Team {
    fn new() -> Self {
        let w = World::new();
        w.seed_with(&[BASE_FILES]);
        w.clones();
        let dev = w.src.join(".claude/worktrees/dev");
        w.fx.git(
            &w.src,
            &["worktree", "add", "-q", "-b", "worktree-dev", s(&dev)],
        );
        Self { w, dev }
    }

    fn git(&self, at: &Path, args: &[&str]) -> String {
        self.w.fx.git(at, args)
    }

    fn commit(&self, at: &Path, file: &str, text: &str) -> String {
        put(at, file, text);
        self.git(at, &["add", file]);
        self.git(at, &["commit", "-q", "-m", file]);
        self.git(at, &["rev-parse", "HEAD"])
    }

    /// The team's newest code: one more commit on main.
    fn newer(&self, file: &str) -> String {
        self.commit(&self.w.src, file, "the team's\n")
    }

    fn ask(&self, how: Bring, target: &str, standing: &[&str]) -> Steps {
        self.ask_with(how, target, standing, &[], true)
    }

    /// [`Self::ask`] of a role with other work that is not accepted, or that
    /// was handed other tasks since (`mine`: it was not).
    fn ask_with(
        &self,
        how: Bring,
        target: &str,
        standing: &[&str],
        apart: &[&str],
        mine: bool,
    ) -> Steps {
        let (standing, apart) = (list(standing), list(apart));
        let req = BringUp {
            target,
            how,
            standing: &standing,
            apart: &apart,
            mine,
            keep_as: KEEP,
            ..Default::default()
        };
        bring_up(&runner(), &self.dev, &req)
            .expect("read")
            .expect("something to say")
    }

    /// Each command as its own call, the way the role runs it.
    fn run(&self, steps: &Steps) {
        for c in &steps.commands {
            let args = words(c);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            assert_eq!(args[0], "git", "{c}");
            self.git(&self.dev, &args[1..]);
        }
    }

    fn head(&self) -> String {
        self.git(&self.dev, &["rev-parse", "HEAD"])
    }

    fn has(&self, file: &str) -> bool {
        self.dev.join(file).is_file()
    }
}

#[test]
fn a_worktree_with_nothing_of_its_own_moves_forward() {
    let t = Team::new();
    let old = t.head();
    // At the team's code already: nothing to run.
    let steps = t.ask(Bring::Clean, &old, &[]);
    assert!(steps.commands.is_empty(), "{steps:?}");
    assert_eq!(steps.base.as_deref(), Some(&*old));
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(steps.commands, [format!("git merge --ff-only {new}")]);
    assert_eq!(
        (steps.from.as_str(), steps.base.as_deref()),
        (&*old, Some(&*new))
    );
    t.run(&steps);
    assert_eq!(t.head(), new);
    // One Claude Code has not made yet comes from the folder's HEAD: on
    // another branch there, it moves to the team's.
    t.git(&t.w.src, &["checkout", "-q", "-b", "mine", &old]);
    t.commit(&t.w.src, "mine.txt", "the user's own\n");
    let req = BringUp {
        target: &new,
        keep_as: KEEP,
        unmade: true,
        ..Default::default()
    };
    let steps = bring_up(&runner(), &t.w.src, &req).unwrap().unwrap();
    assert_eq!(steps.commands, [format!("git reset --hard {new}")]);
}

#[test]
fn finished_work_that_is_not_merged_stays_under_what_comes_in() {
    let t = Team::new();
    let old = t.head();
    let done = t.commit(&t.dev, "form.ts", "task 7\n");
    // The team's code did not move: the next task goes on from it.
    let steps = t.ask(Bring::Clean, &old, &[&done]);
    assert!(steps.commands.is_empty(), "{steps:?}");
    assert_eq!(steps.base.as_deref(), Some(&*done), "after task 7's work");
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[&old, &done]);
    assert_eq!(steps.commands, [format!("git merge --no-edit {new}")]);
    assert_eq!(steps.base, None, "the merge will say");
    t.run(&steps);
    let merge = t.head();
    assert!(t.has("form.ts") && t.has("plan.md"));
    let work = t.commit(&t.dev, "logout.ts", "task 8\n");
    let base = came_in(&runner(), &t.dev, &[&steps.from], &new, &work).unwrap();
    assert_eq!(base.as_deref(), Some(&*merge));
    assert_eq!(
        t.git(&t.dev, &["diff", "--name-only", &merge, &work]),
        "logout.ts",
        "its own work alone"
    );
}

#[test]
fn work_that_was_not_taken_is_kept_on_a_branch_and_left() {
    let t = Team::new();
    let old = t.head();
    let done = t.commit(&t.dev, "form.ts", "task 7, done\n");
    let dropped = t.commit(&t.dev, "idea.ts", "cancelled\n");
    put(&t.dev, "a.txt", "half a change\n");
    // The user's own stash, which every worktree of the repository shares.
    put(&t.w.src, "b.txt", "the user's\n");
    t.git(&t.w.src, &["stash", "push", "-q"]);
    let stashed = t.git(&t.w.src, &["stash", "list"]);
    // Nothing of it stands: the worktree starts at the team's code.
    let steps = t.ask(Bring::Clean, &old, &[]);
    assert_eq!(
        steps.commands,
        [
            "git add --update".to_string(),
            LOOSE.to_string(),
            format!("git branch {KEEP}"),
            format!("git reset --hard {old}"),
        ]
    );
    assert_eq!(steps.base.as_deref(), Some(&*old));
    // Task 7's is finished and not merged: it stays, what came after goes.
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    assert_eq!(
        steps.commands,
        [
            "git add --update".to_string(),
            LOOSE.to_string(),
            format!("git branch {KEEP}"),
            format!("git reset --hard {done}"),
            format!("git merge --no-edit {new}"),
        ]
    );
    t.run(&steps);
    assert!(t.has("form.ts") && t.has("plan.md") && !t.has("idea.ts"));
    assert_eq!(t.git(&t.dev, &["status", "--porcelain"]), "");
    let kept = |rev: &str| t.git(&t.dev, &["rev-parse", &format!("{KEEP}{rev}")]);
    assert_eq!(kept("^"), dropped, "kept, what nobody had committed on top");
    let half = t.git(&t.dev, &["show", &format!("{KEEP}:a.txt")]);
    assert_eq!(half, "half a change");
    assert_eq!(t.git(&t.dev, &["stash", "list"]), stashed, "nothing on it");
    // Another time, another name; a branch that holds it already is enough.
    let again = t.commit(&t.dev, "more.ts", "again\n");
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    assert_eq!(steps.commands[0], format!("git branch {KEEP}-2"));
    t.git(&t.w.src, &["branch", "elsewhere", &again]);
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    assert_eq!(steps.commands[0], format!("git reset --hard {done}"));
}

#[test]
fn a_file_git_does_not_know_is_never_written_over() {
    let t = Team::new();
    let old = t.head();
    // The role's own, never added, where the team's newest code has one too:
    // as a file, below a folder that is a file here, and as a folder here.
    put(&t.dev, "form.ts", "the role's\n");
    put(&t.dev, "tools", "a file here\n");
    put(&t.dev, "docs/plan/notes.md", "a folder here\n");
    put(&t.dev, "scratch.txt", "in nobody's way\n");
    t.newer("form.ts");
    t.newer("docs/plan");
    let new = t.newer("tools/run.sh");
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(
        steps.commands,
        [
            "git add --all".to_string(),
            LOOSE.to_string(),
            format!("git branch {KEEP}"),
            format!("git reset --hard {new}"),
        ]
    );
    t.run(&steps);
    assert_eq!(t.head(), new);
    let read = |file: &str| std::fs::read_to_string(t.dev.join(file)).unwrap();
    for file in ["form.ts", "docs/plan", "tools/run.sh"] {
        assert_eq!(read(file).trim(), "the team's", "{file}");
    }
    for (file, text) in [
        ("form.ts", "the role's"),
        ("tools", "a file here"),
        ("docs/plan/notes.md", "a folder here"),
        ("scratch.txt", "in nobody's way"),
    ] {
        let kept = t.git(&t.dev, &["show", &format!("{KEEP}:{file}")]);
        assert_eq!(kept, text, "{file}");
    }
    // Where none is in the way, what git does not know stays as it is.
    t.git(&t.dev, &["reset", "-q", "--hard", &old]);
    put(&t.dev, "scratch.txt", "in nobody's way\n");
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(steps.commands, [format!("git merge --ff-only {new}")]);
    // One git ignores is no work, and cannot be committed: a reset over it
    // is asked about.
    put(&t.dev, ".git-local-ignore", "");
    let exclude = PathBuf::from(t.git(&t.dev, &["rev-parse", "--git-path", "info/exclude"]));
    let exclude = t.dev.join(exclude);
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    std::fs::write(exclude, "form.ts\nscratch.txt\n.git-local-ignore\n").unwrap();
    t.commit(&t.dev, "idea.ts", "cancelled\n");
    put(&t.dev, "form.ts", "made here\n");
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(
        steps.commands,
        [
            format!("git branch {KEEP}-2"),
            format!("git reset --hard {new}")
        ]
    );
    let from = steps.from.clone();
    let may = |command: &str| {
        may_run(&runner(), &t.dev, &t.dev, &from, &steps.commands, command).unwrap()
    };
    assert!(may(&steps.commands[0]));
    t.git(&t.dev, &["branch", &format!("{KEEP}-2")]);
    assert!(!may(&steps.commands[1]), "it would write over form.ts");
    std::fs::remove_file(t.dev.join("form.ts")).unwrap();
    assert!(may(&steps.commands[1]));
}

#[test]
fn a_program_the_configuration_names_is_asked_about() {
    let t = Team::new();
    let old = t.head();
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[]);
    let may = || {
        let c = &steps.commands;
        may_run(&runner(), &t.dev, &t.dev, &old, c, &c[0]).unwrap()
    };
    assert!(may());
    let config = |args: &[&str]| t.git(&t.dev, &[&["config"], args].concat());
    // Git LFS's own filter, and git's own monitor, are git's.
    config(&["filter.lfs.smudge", "git-lfs smudge -- %f"]);
    config(&["filter.lfs.process", "git-lfs filter-process"]);
    config(&["core.fsmonitor", "false"]);
    assert!(may());
    for (key, program) in [
        ("merge.ours.driver", "./tools/merge.sh %O %A %B"),
        ("filter.strip.clean", "./tools/strip.sh"),
        ("filter.lfs.clean", "./tools/lfs.sh %f"),
        ("core.fsmonitor", "./tools/watch.sh"),
    ] {
        config(&[key, program]);
        assert!(!may(), "{key}");
        config(&["--unset-all", key]);
        assert!(may(), "{key}");
    }
}

#[test]
fn a_review_reads_exactly_the_commit_it_is_of() {
    let t = Team::new();
    let old = t.head();
    // The commit under review is on its role's own branch.
    let other = t.w.src.join(".claude/worktrees/other");
    t.git(
        &t.w.src,
        &["worktree", "add", "-q", "-b", "worktree-other", s(&other)],
    );
    let under = t.commit(&other, "form.ts", "under review\n");
    let steps = t.ask(Bring::Exact, &under, &[]);
    assert_eq!(steps.commands, [format!("git reset --hard {under}")]);
    t.run(&steps);
    assert_eq!(t.head(), under);
    assert!(t.ask(Bring::Exact, &under, &[]).commands.is_empty());
    // Its own next task: that commit is not its own, and nothing of it is
    // kept as if it were.
    let new = t.newer("plan.md");
    let theirs = [under.clone()];
    let next = BringUp {
        target: &new,
        theirs: &theirs,
        keep_as: KEEP,
        ..Default::default()
    };
    let steps = bring_up(&runner(), &t.dev, &next).unwrap().unwrap();
    assert_eq!(steps.commands, [format!("git reset --hard {new}")]);
    // (Its own role's worktree moves on as this one does: no branch of one
    // keeps anything.)
    let commands = t.ask(Bring::Clean, &new, &[]).commands;
    assert_eq!(commands[0], format!("git branch {KEEP}"));
    t.run(&steps);
    assert!(!t.has("form.ts"));
    // Its own finished work is kept while it reviews: a review holds no
    // more than the commit it is of.
    let own = t.commit(&t.dev, "mine.ts", "mine\n");
    let steps = t.ask(Bring::Exact, &under, &[&own]);
    assert_eq!(
        steps.commands,
        [
            format!("git branch {KEEP}"),
            format!("git reset --hard {under}")
        ]
    );
    assert_ne!(old, new);
}

#[test]
fn a_task_sent_back_goes_on_from_its_own_work() {
    let t = Team::new();
    let first = t.commit(&t.dev, "form.ts", "round 1\n");
    // It is there, whatever else is: nothing to run, changes and all.
    put(&t.dev, "form.ts", "a fix begun\n");
    assert!(t.ask(Bring::Held, &first, &[]).commands.is_empty());
    t.git(&t.dev, &["checkout", "-q", "form.ts"]);
    let later = t.commit(&t.dev, "logout.ts", "task 8\n");
    assert!(t.ask(Bring::Held, &first, &[]).commands.is_empty());
    // The worktree left it: it comes back in, and what stands there, on a
    // line of its own, is kept aside.
    t.git(&t.dev, &["branch", "kept", &first]);
    t.git(&t.dev, &["reset", "-q", "--hard", "origin/main"]);
    let steps = t.ask(Bring::Held, &first, &[]);
    assert_eq!(steps.commands, [format!("git merge --ff-only {first}")]);
    let own = t.commit(&t.dev, "eight.ts", "task 8, finished\n");
    let steps = t.ask_with(Bring::Held, &first, &[&own, &later], &[], false);
    assert_eq!(
        steps.commands,
        [
            format!("git branch {KEEP}"),
            format!("git reset --hard {first}")
        ]
    );
}

#[test]
fn where_the_code_came_in_leaves_no_change_out() {
    let t = Team::new();
    let git = runner();
    let from = t.commit(&t.dev, "form.ts", "task 7\n");
    let new = t.newer("plan.md");
    let at = |head: &str| came_in(&git, &t.dev, &[&from], &new, head).unwrap();
    assert_eq!(at(&from), None, "it does not hold it");
    // Work begun before the merge: the diff starts before that work, and
    // so shows what came in with the merge too.
    t.commit(&t.dev, "early.ts", "before the merge\n");
    t.git(&t.dev, &["merge", "-q", "--no-edit", &new]);
    let head = t.commit(&t.dev, "late.ts", "after it\n");
    assert_eq!(at(&head).as_deref(), Some(&*from));
    // Set to the tip, or gone on from it: the tip itself.
    t.git(&t.dev, &["reset", "-q", "--hard", &new]);
    assert_eq!(at(&new).as_deref(), Some(&*new));
    let head = t.commit(&t.dev, "work.ts", "on it\n");
    assert_eq!(at(&head).as_deref(), Some(&*new));
    // Set back to the finished work that stays, and the code merged there:
    // that merge, or the change made before it.
    let left = t.commit(&t.dev, "idea.ts", "in review\n");
    let at = |head: &str| came_in(&git, &t.dev, &[&left, &from], &new, head).unwrap();
    t.git(&t.dev, &["reset", "-q", "--hard", &from]);
    t.git(&t.dev, &["merge", "-q", "--no-edit", &new]);
    let merge = t.head();
    let head = t.commit(&t.dev, "work.ts", "on both\n");
    assert_eq!(at(&head).as_deref(), Some(&*merge));
    t.git(&t.dev, &["reset", "-q", "--hard", &from]);
    t.commit(&t.dev, "early.ts", "before the merge\n");
    t.git(&t.dev, &["merge", "-q", "--no-edit", &new]);
    assert_eq!(at(&t.head()).as_deref(), Some(&*from));
}

#[test]
fn a_worktree_in_the_middle_of_a_merge_gets_no_command() {
    let t = Team::new();
    t.commit(&t.dev, "a.txt", "one way\n");
    let new = t.commit(&t.w.src, "a.txt", "another way\n");
    assert!(!t.w.fx.ok(&t.dev, &["merge", "-q", &new]), "a conflict");
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(steps.busy.as_deref(), Some("MERGE_HEAD"));
    assert!(steps.commands.is_empty() && steps.base.is_none());
    // A target that is not here, or no commit at all, gives nothing to do.
    let gone = "0".repeat(40);
    let ask = |target: &str| {
        let req = BringUp {
            target,
            keep_as: KEEP,
            ..Default::default()
        };
        bring_up(&runner(), &t.dev, &req)
    };
    assert_eq!(ask(&gone).unwrap(), None);
    assert!(ask("--hard").is_err());
}

#[test]
fn exactly_a_tasks_own_commands_may_run_in_their_turn_and_place() {
    let t = Team::new();
    t.commit(&t.dev, "idea.ts", "cancelled\n");
    put(&t.dev, "a.txt", "half a change\n");
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[]);
    let [add, commit, branch, reset] = steps.commands.as_slice() else {
        panic!("{steps:?}");
    };
    let may = |command: &str, cwd: &Path| {
        may_run(
            &runner(),
            &t.dev,
            cwd,
            &steps.from,
            &steps.commands,
            command,
        )
        .expect("read")
    };
    // Its reset waits for what it leaves to be kept, and the branch for
    // what nobody had committed.
    assert!(may(add, &t.dev) && may(commit, &t.dev));
    assert!(!may(branch, &t.dev), "it would keep only a part");
    assert!(!may(reset, &t.dev), "changes there, and no branch yet");
    // From a folder inside it as well; never in another checkout.
    std::fs::create_dir_all(t.dev.join("deep/er")).unwrap();
    assert!(may(add, &t.dev.join("deep/er")));
    assert!(!may(add, &t.w.src), "the user's own checkout");
    // To the letter: another commit, one chained on, one with an option.
    for no in [
        format!("git reset --hard {}", steps.from),
        format!("{branch} && rm -rf x"),
        format!("{branch}\n"),
        format!("{branch} "),
        "git add --all".to_string(),
        "git commit --no-gpg-sign -m \"another\"".to_string(),
        "rm -rf x".to_string(),
    ] {
        assert!(!may(&no, &t.dev), "{no}");
    }
    t.git(&t.dev, &["add", "--update"]);
    t.git(&t.dev, &["commit", "-q", "-m", "kept"]);
    assert!(!may(add, &t.dev) && !may(commit, &t.dev), "once");
    assert!(!may(reset, &t.dev), "its commit is on no branch yet");
    assert!(may(branch, &t.dev));
    t.git(&t.dev, &["branch", KEEP]);
    assert!(may(reset, &t.dev));
    put(&t.dev, "b.txt", "written since\n");
    assert!(!may(reset, &t.dev), "it would be lost");
    t.git(&t.dev, &["checkout", "-q", "b.txt"]);
    t.git(&t.dev, &["reset", "-q", "--hard", &new]);
    // Done: none of them once more, above all not over new work.
    let again = |c: &String| may(c, &t.dev);
    assert!(!steps.commands.iter().any(again));
    t.commit(&t.dev, "work.ts", "its work\n");
    assert!(!steps.commands.iter().any(again));
}

#[test]
fn a_merge_may_run_wherever_the_work_is_until_it_holds_the_code() {
    let t = Team::new();
    let done = t.commit(&t.dev, "form.ts", "task 7\n");
    let idea = t.commit(&t.dev, "idea.ts", "cancelled\n");
    let new = t.newer("plan.md");
    let may = |commands: &[String], command: &str| {
        let run = may_run(&runner(), &t.dev, &t.dev, &idea, commands, command);
        run.expect("read")
    };
    // After the reset it follows, not before: what was not taken would
    // come along.
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    let merge = steps.commands.last().unwrap();
    assert!(!may(&steps.commands, merge));
    for c in &steps.commands[..steps.commands.len() - 1] {
        assert!(may(&steps.commands, c), "{c}");
        t.run(&Steps {
            commands: vec![c.clone()],
            ..Default::default()
        });
    }
    assert!(may(&steps.commands, merge));
    // Alone (work that went on without the code): with new commits too.
    let alone = [merge_command(&runner(), &t.dev, &new).unwrap()];
    t.commit(&t.dev, "more.ts", "went on\n");
    assert!(may(&alone, &alone[0]) && !may(&steps.commands, merge));
    t.git(&t.dev, &["merge", "-q", "--no-edit", &new]);
    assert!(!may(&alone, &alone[0]), "it holds it");
}

#[test]
fn a_repositorys_hooks_never_run_with_them() {
    let t = Team::new();
    let old = t.head();
    let new = t.newer("plan.md");
    let plain = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(plain.commands, [format!("git merge --ff-only {new}")]);
    let may = |steps: &Steps| {
        may_run(
            &runner(),
            &t.dev,
            &t.dev,
            &old,
            &steps.commands,
            &steps.commands[0],
        )
        .unwrap()
    };
    assert!(may(&plain));
    // A hook a file of the worktree runs, as husky sets one up: the command
    // given before it was there is asked about, a new one turns it off.
    put(&t.dev, ".husky/post-merge", "#!/bin/sh\ntouch ran\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = t.dev.join(".husky/post-merge");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    t.git(&t.dev, &["config", "core.hooksPath", ".husky"]);
    assert!(!may(&plain));
    let off = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(
        off.commands,
        [format!(
            "git -c core.hooksPath=/dev/null merge --ff-only {new}"
        )]
    );
    assert_eq!(
        verb_of(&off.commands[0]),
        Some(&*format!("merge --ff-only {new}"))
    );
    assert!(may(&off));
    assert!(merge_command(&runner(), &t.dev, &new)
        .unwrap()
        .starts_with("git -c core.hooksPath=/dev/null merge --no-edit "));
    // As the role runs it: git of its own, not ours (which reads this
    // folder without the computer's settings, so the line endings Git for
    // Windows would write are none of its changes here).
    let ran = crate::proc::std_command("git")
        .current_dir(&t.dev)
        .args(["-c", "core.autocrlf=false"])
        .args(off.commands[0].split(' ').skip(1))
        .output()
        .expect("git runs");
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(t.head(), new);
    assert!(!t.has("ran"), "its hook did not run");
    // Samples are none, wherever they are.
    t.git(&t.dev, &["config", "core.hooksPath", ".none"]);
    put(&t.dev, ".none/post-merge.sample", "#!/bin/sh\n");
    let newest = t.newer("more.md");
    let steps = t.ask(Bring::Clean, &newest, &[]);
    assert_eq!(steps.commands, [format!("git merge --ff-only {newest}")]);
}

/// What a role finished and nobody accepted yet stays under no other task,
/// however that one was handed out: not for a new one, not for one that goes
/// on in a worktree which holds that work, and not for one handed out again.
#[test]
fn work_that_is_not_accepted_is_left_for_every_other_task() {
    let t = Team::new();
    let team = t.newer("team.txt");
    t.git(&t.dev, &["merge", "-q", "--ff-only", &team]);
    let form = t.commit(&t.dev, "form.txt", "in review\n");
    let left = |on: &str| {
        [
            format!("git branch {KEEP}"),
            format!("git reset --hard {on}"),
        ]
    };
    // A new task, and one that goes on.
    for how in [Bring::Clean, Bring::Held] {
        let steps = t.ask_with(how, &team, &[], &[&form], true);
        assert_eq!(steps.commands, left(&team), "{how:?}");
        assert_eq!(steps.base.as_deref(), Some(team.as_str()));
    }
    // One given back goes on where it was — not with that there.
    let begun = |apart: &[String]| {
        let req = BringUp {
            target: &team,
            how: Bring::Begun,
            apart,
            mine: true,
            keep_as: KEEP,
            ..Default::default()
        };
        bring_up(&runner(), &t.dev, &req).unwrap()
    };
    assert_eq!(begun(&list(&[&form])), None);
    let steps = begun(&[]).unwrap();
    assert!(steps.commands.is_empty(), "{steps:?}");
    assert_eq!(steps.stays.as_deref(), Some(form.as_str()), "all it holds");
    // (Accepted work, not merged yet, stays under a new one.)
    let steps = t.ask(Bring::Clean, &team, &[&form]);
    assert!(steps.commands.is_empty(), "{steps:?}");
    assert_eq!(steps.stays.as_deref(), Some(form.as_str()));

    // The form is opened again while what was built on it is in review: it
    // goes on from itself, without that.
    let errors = t.commit(&t.dev, "errors.txt", "on the form, in review\n");
    let steps = t.ask_with(Bring::Held, &form, &[], &[&errors], false);
    assert_eq!(steps.commands, left(&form));
    // Nor is what nobody recorded, of a task that was handed out since and
    // dropped, or what was accepted since: its line is its own. Its own
    // commits after its finish are.
    for standing in [&[][..], &[&*errors]] {
        let steps = t.ask_with(Bring::Held, &form, standing, &[], false);
        assert_eq!(steps.commands, left(&form));
    }
    assert!(t.ask(Bring::Held, &form, &[]).commands.is_empty());
    t.run(&t.ask_with(Bring::Held, &form, &[], &[&errors], false));
    assert_eq!(t.head(), form);
    // What another one left there uncommitted is kept too.
    put(&t.dev, "form.txt", "left there by the other one\n");
    let steps = t.ask_with(Bring::Held, &form, &[], &[], false);
    assert_eq!(steps.commands[1], LOOSE, "{steps:?}");
    t.git(&t.dev, &["checkout", "-q", "form.txt"]);
    // Where the target holds it, it is no other work.
    let steps = t.ask_with(Bring::Held, &form, &[], &[&form], false);
    assert!(steps.commands.is_empty(), "{steps:?}");
}

/// Its session may end between any two of the commands: what is left is told
/// from where the worktree is, and never that nothing is.
#[test]
fn what_is_left_to_run_is_told_wherever_the_role_stopped() {
    let t = Team::new();
    let done = t.commit(&t.dev, "form.ts", "task 7, done\n");
    let idea = t.commit(&t.dev, "idea.ts", "cancelled\n");
    put(&t.dev, "a.txt", "half a change\n");
    let new = t.newer("plan.md");
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    let all = steps.commands.clone();
    assert_eq!(all.len(), 5, "{steps:?}");
    let left = || left_to_run(&runner(), &t.dev, &idea, &all).unwrap();
    // Nothing yet, or only `git add`: all of it. Then what follows.
    let after = [0, 0, 2, 3, 4, 5];
    assert_eq!(left().as_deref(), Some(&all[..]));
    for (n, c) in all.iter().enumerate() {
        t.run(&Steps {
            commands: vec![c.clone()],
            ..Default::default()
        });
        assert_eq!(left().as_deref(), Some(&all[after[n + 1]..]), "after {c}");
    }
    // It went on some other way.
    t.commit(&t.dev, "work.ts", "its work\n");
    assert_eq!(left(), None);
    // A commit of its own on top is not the one that kept what was loose.
    t.git(&t.dev, &["reset", "-q", "--hard", &idea]);
    t.commit(&t.dev, "work.ts", "without the commands\n");
    assert_eq!(left(), None);
}

/// Other work a finished one brings along is told by its commits, and only
/// the task's own leave it: not what the team merged, and none of two works
/// that were merged into it.
#[test]
fn a_tasks_own_commits_leave_the_other_work_they_were_made_on() {
    let t = Team::new();
    let team = t.newer("team.txt");
    t.git(&t.dev, &["merge", "-q", "--ff-only", &team]);
    let form = t.commit(&t.dev, "form.txt", "in review\n");
    let more = t.commit(&t.dev, "more.txt", "in review too\n");
    t.commit(&t.dev, "bell.txt", "the task at hand\n");
    let bell = t.commit(&t.dev, "bell2.txt", "its second commit\n");
    let holds = |head: &str, but: &[&str]| new_in(&runner(), &t.dev, head, but).unwrap();
    let of = holds(&bell, &[&team]);
    assert!(of.contains(&form) && of.contains(&more) && of.len() == 4);
    assert!(!holds(&bell, &[&team, &form]).contains(&form));
    let gone = "0".repeat(40);
    assert_eq!(holds(&bell, &[&team, &gone, "x"]).len(), 4, "not here");

    let own = |head: &str, tip: &str, from: &str, apart: &[&str]| {
        let newest = t.git(&t.w.src, &["rev-parse", "HEAD"]);
        let apart = list(apart);
        let req = MoveOff {
            head,
            tip,
            from,
            newest: Some(&newest),
            apart: &apart,
            keep_as: KEEP,
            ..Default::default()
        };
        move_off(&runner(), &t.dev, &req).unwrap()
    };
    let run = |commands: Vec<String>| {
        t.run(&Steps {
            commands,
            ..Default::default()
        });
        t.git(&t.dev, &["branch", "-D", KEEP]);
        let left = holds(&t.head(), &[]);
        assert!(!left.contains(&form) && !left.contains(&more));
        assert!(t.has("bell.txt") && t.has("team.txt"));
        assert!(!t.has("form.txt") && !t.has("more.txt"));
    };
    let commands = own(&bell, &team, &more, &[&form, &more]);
    assert_eq!(commands.len(), 3, "{commands:?}");
    assert_eq!(
        commands[..2],
        [
            format!("git branch {KEEP}"),
            format!("git reset --hard {team}")
        ]
    );
    assert!(commands[2].starts_with("git cherry-pick --no-gpg-sign --keep-redundant-commits "));
    // Each in its turn, without a card.
    let may = |c: &String| may_run(&runner(), &t.dev, &t.dev, &bell, &commands, c).unwrap();
    assert_eq!(
        commands.iter().map(may).collect::<Vec<_>>(),
        [true, false, false]
    );
    t.git(&t.dev, &["branch", KEEP]);
    assert_eq!(
        commands.iter().map(may).collect::<Vec<_>>()[1..],
        [true, false]
    );
    t.git(&t.dev, &["reset", "-q", "--hard", &team]);
    assert_eq!(
        commands.iter().map(may).collect::<Vec<_>>(),
        [false, false, true]
    );
    t.git(
        &t.dev,
        &["config", "filter.strip.smudge", "./tools/strip.sh"],
    );
    assert!(!may(&commands[2]), "it would run a program");
    t.git(&t.dev, &["config", "--unset-all", "filter.strip.smudge"]);
    t.git(&t.dev, &["reset", "-q", "--hard", &bell]);
    t.git(&t.dev, &["branch", "-D", KEEP]);
    run(commands);
    assert!(t.has("bell2.txt"));

    // The team's newer code merged in the middle: it stays in, and none of
    // its commits — one changes what the next changes again — is made anew.
    put(&t.w.src, "team.txt", "changed\n");
    t.git(&t.w.src, &["commit", "-q", "-am", "changed"]);
    put(&t.w.src, "team.txt", "changed again\n");
    t.git(&t.w.src, &["commit", "-q", "-am", "changed again"]);
    let newest = t.git(&t.w.src, &["rev-parse", "HEAD"]);
    t.git(&t.dev, &["reset", "-q", "--hard", &more]);
    t.commit(&t.dev, "early.txt", "before the merge\n");
    t.git(&t.dev, &["merge", "-q", "--no-edit", &newest]);
    let late = t.commit(&t.dev, "bell.txt", "after it\n");
    let commands = own(&late, &team, &more, &[&form, &more]);
    assert_eq!(commands[1], format!("git reset --hard {newest}"));
    run(commands);
    assert!(t.has("early.txt"));
    let read = std::fs::read_to_string(t.dev.join("team.txt")).unwrap();
    assert_eq!(read.trim(), "changed again");

    // Two works on lines of their own, both merged into it.
    t.git(&t.dev, &["reset", "-q", "--hard", &team]);
    let one = t.commit(&t.dev, "form.txt", "one line\n");
    t.git(&t.dev, &["reset", "-q", "--hard", &team]);
    let other = t.commit(&t.dev, "more.txt", "another line\n");
    t.git(&t.dev, &["reset", "-q", "--hard", &team]);
    t.commit(&t.dev, "bell.txt", "the task at hand\n");
    t.git(&t.dev, &["merge", "-q", "--no-edit", &one]);
    t.git(&t.dev, &["merge", "-q", "--no-edit", &other]);
    let both = t.commit(&t.dev, "bell2.txt", "after both\n");
    let commands = own(&both, &team, &team, &[&one, &other]);
    t.run(&Steps {
        commands,
        ..Default::default()
    });
    let left = holds(&t.head(), &[&team]);
    assert_eq!(left.len(), 2, "its own two alone");
    assert!(t.has("bell.txt") && t.has("bell2.txt"));
    assert!(!t.has("form.txt") && !t.has("more.txt"));
}
