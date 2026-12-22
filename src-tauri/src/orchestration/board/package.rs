//! The packages of a goal (docs/TEAMS.md "Packages"): the files the checks
//! on its whole change name ([`Check::artifacts`]) and made, once Mother
//! Claude has them here (`orchestration::gate`). The board keeps what they
//! are — each check's newest, with the commit it was made of — never the
//! bytes, and never opens one.
//!
//! [`Check::artifacts`]: super::super::templates::Check::artifacts

use super::*;

/// What one check made of a goal's whole change: the newest it brought.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Package {
    /// The check's id in its template, and its title.
    pub check: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The paired computer it was made on (its id); absent: this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub machine_name: String,
    /// The run on the whole change that made it, and the commit it was
    /// made of.
    pub run: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub at: i64,
    /// By path.
    pub files: Vec<PackageFile>,
    /// What of the files its check names did not come, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// One file of a [`Package`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackageFile {
    /// Below the folder its check ran in, with `/`.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PackageFile {
    /// Its own name.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The files of a step whose command passed on another computer, on their
/// way here ([`GateStep::coming`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Coming {
    pub files: usize,
    pub bytes: u64,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Coming {
    /// "2 files, 12.3 MB".
    pub fn words(&self) -> String {
        let size = size_words(self.bytes);
        match self.files {
            1 => format!("1 file, {size}"),
            n => format!("{n} files, {size}"),
        }
    }
}

impl Package {
    /// Its files, in words: "app.msi (12.3 MB) on DESKTOP-PC".
    pub fn words(&self) -> String {
        const NAMED: usize = 5;
        let of = |f: &PackageFile| format!("{} ({})", f.name(), size_words(f.size));
        let mut words: Vec<String> = self.files.iter().take(NAMED).map(of).collect();
        if let Some(more) = self.files.len().checked_sub(NAMED).filter(|n| *n > 0) {
            words.push(format!("{more} more"));
        }
        let on = match self.machine {
            Some(_) => format!(" on {}", self.machine_name),
            None => String::new(),
        };
        format!("{}{on}", words.join(", "))
    }
}

impl Goal {
    /// What run `run` on its whole change made, as its review's task and
    /// the lead are told: " It made app.msi (12.3 MB) on DESKTOP-PC: the
    /// goal's sheet has it." Nothing for one that made nothing.
    pub fn made_words(&self, run: u32) -> String {
        let of = self.packages.iter().filter(|p| p.run == run);
        let words: Vec<String> = of
            .filter(|p| !p.files.is_empty())
            .map(Package::words)
            .collect();
        match words.is_empty() {
            true => String::new(),
            false => format!(
                " It made {}: your user has it on the goal's sheet.",
                words.join(", and ")
            ),
        }
    }
}

impl Board {
    /// `p`, brought here from goal `g`'s run on its whole change: it takes
    /// the place of what that check brought before. `None`: that run is
    /// over, or another one's.
    pub fn keep_package(&mut self, g: u64, p: Package, now: i64) -> Option<GoalChange> {
        self.gate_run(GateOf::Goal(g))
            .filter(|run| run.run == p.run)?;
        let goal = self.goal_mut(g).ok()?;
        let what = match p.files.is_empty() {
            true => format!("check {} brought none of the files it names", p.check),
            false => format!("check {} made {}", p.check, p.words()),
        };
        goal.packages.retain(|x| x.check != p.check);
        goal.packages.push(p);
        goal.log(now, SYSTEM, "package", Some(what));
        Some(GoalChange {
            goal: goal.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// The goals that ended before `before` and still have packages.
    pub fn old_packages(&self, before: i64) -> Vec<u64> {
        let old = |g: &&Goal| !g.packages.is_empty() && g.ended_at.is_some_and(|t| t < before);
        self.goals.iter().filter(old).map(|g| g.id).collect()
    }

    /// The packages the goals have, and those a run under way may bring
    /// yet: each goal's id, a check's and its run.
    pub fn packages_in_use(&self) -> Vec<(u64, String, u32)> {
        let mut out = Vec::new();
        for g in &self.goals {
            out.extend(g.packages.iter().map(|p| (g.id, p.check.clone(), p.run)));
            if let Some(run) = self.gate_run(GateOf::Goal(g.id)) {
                let checks = run.parts().into_iter();
                out.extend(checks.map(|(check, _)| (g.id, check.to_string(), run.run)));
            }
        }
        out
    }

    /// The packages of goal `g` are no longer kept.
    pub fn drop_packages(&mut self, g: u64, now: i64) -> Option<GoalChange> {
        let goal = self.goal_mut(g).ok()?;
        if goal.packages.is_empty() {
            return None;
        }
        goal.packages.clear();
        let what = "its packages are no longer kept".to_string();
        goal.log(now, SYSTEM, "package", Some(what));
        Some(GoalChange {
            goal: goal.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// The command of check `check` of the split run `run` of `of` passed on
    /// its computer, and `coming` is on its way here: the step ends with it.
    pub fn step_brings(
        &mut self,
        of: GateOf,
        run: u32,
        check: &str,
        coming: Coming,
        now: i64,
    ) -> Option<GateNews> {
        self.split_run(of, run, now, |g| {
            let mut steps = g.steps.iter_mut();
            let s = steps.find(|s| s.check == check && s.state == GateState::Running)?;
            if s.coming.as_ref() == Some(&coming) {
                return None;
            }
            s.exit = Some(0);
            s.coming = Some(coming);
            Some(None)
        })
    }
}
