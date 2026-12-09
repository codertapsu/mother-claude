//! The team playbooks (docs/TEAMS.md "Playbooks"): a checklist for each
//! step of a team's work — planning a goal, doing a task, reviewing work,
//! finishing a goal — that any member of a team reads with `team_playbook`.
//! They ship with Mother Claude (`assets/playbooks/`), so a role reads the
//! same text on every computer and under every account, whatever skills its
//! user installed besides.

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
}

impl Step {
    pub const ALL: [Step; 4] = [Step::Planning, Step::Task, Step::Review, Step::Finish];

    /// Its name, as `team_playbook` takes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Task => "task",
            Self::Review => "review",
            Self::Finish => "finish",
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
        }
    }
}

const PLANNING: &str = include_str!("../../assets/playbooks/planning.md");
const TASK: &str = include_str!("../../assets/playbooks/task.md");
const REVIEW: &str = include_str!("../../assets/playbooks/review.md");
const FINISH: &str = include_str!("../../assets/playbooks/finish.md");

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
    }
}
