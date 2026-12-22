//! Bringing a role's worktree to the code its next task starts from: the
//! commands are run as the role runs them, one by one, and what they leave
//! is what the task starts on — nothing of the role's lost.

use super::*;
use crate::machines::code::{bring_up, came_in, Bring, BringUp, Steps};

/// The team's repository (`src`, on main) and a role's worktree of it as
/// Claude Code makes one.
struct Team {
    w: World,
    dev: PathBuf,
}

const KEEP: &str = "mother-claude/kept/dev-8";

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
        let standing: Vec<String> = standing.iter().map(|c| c.to_string()).collect();
        let req = BringUp {
            target,
            how,
            standing: &standing,
            keep_as: KEEP,
            unmade: false,
        };
        bring_up(&runner(), &self.dev, &req)
            .expect("read")
            .expect("something to say")
    }

    /// Each command as its own call, the way the role runs it.
    fn run(&self, steps: &Steps) {
        for c in &steps.commands {
            let args: Vec<&str> = c.split(' ').collect();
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
        how: Bring::Clean,
        standing: &[],
        keep_as: KEEP,
        unmade: true,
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
    let base = came_in(&runner(), &t.dev, &steps.from, &new, &work).unwrap();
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
    // Nothing of it stands: the worktree starts at the team's code.
    let steps = t.ask(Bring::Clean, &old, &[]);
    assert_eq!(
        steps.commands,
        [
            "git stash push".to_string(),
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
            "git stash push".to_string(),
            format!("git branch {KEEP}"),
            format!("git reset --hard {done}"),
            format!("git merge --no-edit {new}"),
        ]
    );
    t.run(&steps);
    assert!(t.has("form.ts") && t.has("plan.md") && !t.has("idea.ts"));
    assert_eq!(t.git(&t.dev, &["status", "--porcelain"]), "");
    assert_eq!(t.git(&t.dev, &["rev-parse", KEEP]), dropped, "kept");
    assert!(t.git(&t.dev, &["stash", "list"]).contains("stash@{0}"));
    // Another time, another name; a branch that holds it already is enough.
    let again = t.commit(&t.dev, "more.ts", "again\n");
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    assert_eq!(steps.commands[0], format!("git branch {KEEP}-2"));
    t.git(&t.w.src, &["branch", "elsewhere", &again]);
    let steps = t.ask(Bring::Clean, &new, &[&done]);
    assert_eq!(steps.commands[0], format!("git reset --hard {done}"));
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
    let steps = t.ask(Bring::Clean, &new, &[]);
    assert_eq!(steps.commands, [format!("git reset --hard {new}")]);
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
    // The worktree left it: it comes back in, beside what stands.
    t.git(&t.dev, &["branch", "kept", &first]);
    t.git(&t.dev, &["reset", "-q", "--hard", "origin/main"]);
    let steps = t.ask(Bring::Held, &first, &[]);
    assert_eq!(steps.commands, [format!("git merge --ff-only {first}")]);
    let own = t.commit(&t.dev, "eight.ts", "task 8, finished\n");
    let steps = t.ask(Bring::Held, &first, &[&own, &later]);
    assert_eq!(steps.commands, [format!("git merge --no-edit {first}")]);
}

#[test]
fn where_the_code_came_in_leaves_no_change_out() {
    let t = Team::new();
    let git = runner();
    let from = t.commit(&t.dev, "form.ts", "task 7\n");
    let new = t.newer("plan.md");
    let at = |head: &str| came_in(&git, &t.dev, &from, &new, head).unwrap();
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
            how: Bring::Clean,
            standing: &[],
            keep_as: KEEP,
            unmade: false,
        };
        bring_up(&runner(), &t.dev, &req)
    };
    assert_eq!(ask(&gone).unwrap(), None);
    assert!(ask("--hard").is_err());
}
