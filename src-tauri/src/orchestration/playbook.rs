//! The team playbooks (docs/TEAMS.md "Playbooks"): a checklist for each
//! step of a team's work — planning a goal, doing a task, reviewing work,
//! finishing a goal, leading other teams — that any member of a team reads
//! with `team_playbook`.
//! They ship with Mother Claude (`assets/playbooks/`), so a role reads the
//! same text on every computer and under every account, whatever skills its
//! user installed besides. Each is also a skill of Mother Claude's own copy
//! of its plugin (`mcp::plugin::write_skills`), the same text under a
//! frontmatter that says when it is for.

/// A step of a team's work that has a playbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The lead takes a goal from its brief to an approved plan.
    Planning,
    /// A role does a task it was handed.
    Task,
    /// A reviewer, or the lead at its stage, gives a verdict.
    Review,
    /// The lead integrates a goal's approved work and closes the goal.
    Finish,
    /// The lead of a team that others work for gives them their parts and
    /// takes their work in.
    Leading,
}

impl Step {
    pub const ALL: [Step; 5] = [
        Step::Planning,
        Step::Task,
        Step::Review,
        Step::Finish,
        Step::Leading,
    ];

    /// Its name, as `team_playbook` takes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Task => "task",
            Self::Review => "review",
            Self::Finish => "finish",
            Self::Leading => "leading",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        Self::ALL.into_iter().find(|step| step.as_str() == s)
    }

    /// Its checklist, in Markdown.
    pub fn text(self) -> &'static str {
        match self {
            Self::Planning => PLANNING,
            Self::Task => TASK,
            Self::Review => REVIEW,
            Self::Finish => FINISH,
            Self::Leading => LEADING,
        }
    }

    /// Its skill in Mother Claude's own copy of its plugin
    /// (`skills/<this>/SKILL.md`), which a session names
    /// `mother-claude:<this>`.
    pub fn skill(self) -> &'static str {
        match self {
            Self::Planning => "team-planning",
            Self::Task => "team-task",
            Self::Review => "team-review",
            Self::Finish => "team-finish",
            Self::Leading => "team-leading",
        }
    }

    /// When its skill is for: the description a session reads to decide
    /// whether to load it. It says when, never how: a model follows a
    /// description that sums up the steps instead of reading them.
    pub fn when(self) -> &'static str {
        match self {
            Self::Planning => {
                "Use when you lead a Mother Claude team and one of its goals is in planning, \
                 before you write its plan or its tasks."
            }
            Self::Task => {
                "Use when Mother Claude hands you a task from your team's board, before you start \
                 on it and again before you finish it."
            }
            Self::Review => {
                "Use when you give a verdict on a Mother Claude team's work, in a review task or \
                 at your own review stage, before you read the work."
            }
            Self::Finish => {
                "Use when you lead a Mother Claude team and a goal's work is done, before you \
                 merge it, open its pull request or close the goal."
            }
            Self::Leading => {
                "Use when you lead a Mother Claude team that other teams work for, before you cut \
                 the work into parts, give a team one or take its work in."
            }
        }
    }

    /// Its skill's file: the checklist under a frontmatter that names the
    /// skill and says when it is for.
    pub fn skill_file(self) -> String {
        format!(
            "---\nname: {}\ndescription: {}\n---\n\n{}",
            self.skill(),
            self.when(),
            self.text()
        )
    }
}

const PLANNING: &str = include_str!("../../assets/playbooks/planning.md");
const TASK: &str = include_str!("../../assets/playbooks/task.md");
const REVIEW: &str = include_str!("../../assets/playbooks/review.md");
const FINISH: &str = include_str!("../../assets/playbooks/finish.md");
const LEADING: &str = include_str!("../../assets/playbooks/leading.md");

/// The longest a playbook may grow: a role reads one whole at each step.
pub const PLAYBOOK_MAX: usize = 6_000;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::mcp;

    #[test]
    fn each_step_has_its_checklist_by_its_own_name() {
        for step in Step::ALL {
            assert_eq!(Step::parse(step.as_str()), Some(step));
            assert_eq!(Step::parse(&format!(" {} ", step.as_str())), Some(step));
            let text = step.text();
            assert!(text.starts_with("# "), "{}: a title first", step.as_str());
            assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
            assert!(
                text.chars().count() <= PLAYBOOK_MAX,
                "{}: {} characters",
                step.as_str(),
                text.chars().count()
            );
            assert!(!text.contains('\t') && !text.contains('\r'));
        }
        for other in ["", "Planning", "plan", "tasks", "final"] {
            assert_eq!(Step::parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn each_step_is_a_skill_whose_description_says_when_never_how() {
        let mut names = Vec::new();
        for step in Step::ALL {
            let name = step.skill();
            assert!(
                name.starts_with("team-")
                    && name.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{name}"
            );
            names.push(name);
            let when = step.when();
            // One sentence that says when …
            assert!(
                when.starts_with("Use when ") && when.ends_with('.'),
                "{when}"
            );
            assert!(!when.contains(". "), "one sentence: {when}");
            assert!(when.chars().count() <= 200, "{when}");
            // … never how: no tool, which a step of the checklist would name.
            assert!(!when.contains("task_") && !when.contains("team_"), "{when}");
            // A plain YAML scalar: nothing that would make it another one.
            for c in [':', '"', '#', '`', '\n'] {
                assert!(!when.contains(c), "{c:?} in {when}");
            }
            assert_eq!(
                step.skill_file(),
                format!(
                    "---\nname: {name}\ndescription: {when}\n---\n\n{}",
                    step.text()
                )
            );
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Step::ALL.len());
    }

    #[test]
    fn a_playbook_names_only_tools_a_role_has() {
        // Every `task_…` or `team_…` word in backticks is a team tool, and
        // each playbook names the tools its step is done with.
        for step in Step::ALL {
            let text = step.text();
            for word in text.split('`').skip(1).step_by(2) {
                let name = word
                    .split(|c: char| c.is_whitespace() || c == '{')
                    .next()
                    .unwrap_or_default();
                if name.starts_with("task_") || name.starts_with("team_") {
                    assert!(
                        mcp::is_team_tool(name),
                        "{}: {name} is no team tool",
                        step.as_str()
                    );
                }
            }
        }
        let names = |step: Step, tools: &[&str]| {
            for t in tools {
                assert!(
                    step.text().contains(&format!("`{t}")),
                    "{} names {t}",
                    step.as_str()
                );
            }
        };
        names(Step::Planning, &["team_goal", "task_create", "task_update"]);
        names(
            Step::Task,
            &[
                "task_get",
                "task_diff",
                "task_done",
                "task_create",
                "team_send",
            ],
        );
        names(Step::Review, &["task_get", "task_diff", "task_review"]);
        names(Step::Finish, &["team_goal"]);
        names(
            Step::Leading,
            &[
                "team_propose_team",
                "task_create",
                "team_goal",
                "task_diff",
                "task_review",
            ],
        );
    }
}
