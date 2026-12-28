//! The model router (docs/PLAN-BROWSER-AND-TEAMS.md §7, docs/ROUTING.md):
//! which model and effort a task runs on.
//!
//! **Contract** (the teams side calls [`choose`] when it starts a role session
//! or hands a task to one). The types are as fixed before the work began;
//! the policy, in order of precedence (§7.1):
//!
//! 1. **Your override** on the task or the role: always wins.
//! 2. **Escalation**: a task's own escalations ([`TaskFacts::escalation`];
//!    [`escalation_for`] counts them from recorded failed gates) and its
//!    class's in this project (one step up once two tasks of the class
//!    escalate, one back after two clean completions) — whichever is higher
//!    — climb the policy's ladder (effort before model; Fable only when the
//!    policy allows it).
//! 3. **The budget gate**: Opus and Fable work runs on Sonnet at high effort
//!    while the account's Opus weekly window is at 85 % or more, or the
//!    project's daily budget is nearly spent; Fable runs only when you
//!    choose it.
//! 4. **The task class** → the policy's model and effort.
//! 5. **The role's default**, else Sonnet at medium.
//!
//! Every decision carries its reason; the last ones are kept for the
//! Capacity page.

use serde::{Deserialize, Serialize};

use super::limits::Limits;
use super::policy::{self, Policy};
use super::scheduler::{lock, now_ms, ROUTES_KEEP};
use crate::state::AppState;

/// What kind of work a task is (§7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskClass {
    Plan,
    Architecture,
    Review,
    Implement,
    Test,
    Fix,
    Search,
    Summarize,
    Classify,
    Ops,
    Other,
}

/// A model (a Claude Code alias — `opus`, `sonnet`, `haiku`, `fable` — or a
/// full id) and an effort level (`low` … `max`; `None`: the model's default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl ModelChoice {
    pub fn new(model: &str, effort: Option<&str>) -> Self {
        Self {
            model: model.to_string(),
            effort: effort.map(str::to_string),
        }
    }
}

/// What the user chose for a role in its team: its model, its effort, or
/// both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// What the router knows about a task when it chooses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFacts {
    /// The project folder.
    pub project: String,
    /// The role it is for (a template's role id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TaskClass>,
    /// The role's model and effort, from its template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_default: Option<ModelChoice>,
    /// Set by the user on the task: always wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_override: Option<ModelChoice>,
    /// Chosen by the user for the role in this team: wins over all but
    /// [`TaskFacts::user_override`]. What they left open is chosen as ever.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_choice: Option<RoleChoice>,
    /// How many times this task was escalated (a failed gate, a reviewer's
    /// "needs deeper reasoning").
    #[serde(default)]
    pub escalation: u8,
    /// 0 (highest) … 3.
    #[serde(default)]
    pub priority: u8,
    /// The account its session runs under; absent: the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The most effort it may run at, whatever the policy and its
    /// escalations say (a team that wants a first version soon). Your
    /// override wins over it, as over everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_cap: Option<String>,
}

/// The router's answer, with the reason the UI shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub choice: ModelChoice,
    pub reason: String,
}

/// What the budget gate and the escalation state read, gathered by
/// [`choose`] (synthetic in tests).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteSignals {
    /// The Opus weekly window (or the weekly one when the plan has no Opus
    /// window): percent used and its name.
    pub opus_weekly: Option<(f64, &'static str)>,
    /// The project's daily budget: spent and limit (estimated USD).
    pub budget: Option<(f64, f64)>,
    /// The task class's escalation in this project.
    pub class_level: u8,
}

/// A routing decision as the Capacity page lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteNote {
    pub at: i64,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<TaskClass>,
    pub choice: ModelChoice,
    pub reason: String,
}

fn steps_label(n: u8) -> String {
    if n == 1 {
        "1 step".into()
    } else {
        format!("{n} steps")
    }
}

fn pct_label(p: f64) -> String {
    if p.fract() == 0.0 {
        format!("{p:.0}")
    } else {
        format!("{p:.1}")
    }
}

/// The decision itself: pure, every signal given.
pub fn decide_route(
    policy: &Policy,
    limits: &Limits,
    s: &RouteSignals,
    facts: &TaskFacts,
) -> Decision {
    let mut d = route(policy, limits, s, facts);
    let Some(cap) = facts.effort_cap.as_deref() else {
        return d;
    };
    let above = policy::effort_rank(d.choice.effort.as_deref()) > policy::effort_rank(Some(cap));
    let theirs = facts.user_override.is_some()
        || (facts.role_choice.as_ref()).is_some_and(|c| c.effort.is_some());
    if above && !theirs {
        d.choice.effort = Some(cap.to_string());
        d.reason = format!("{}; {cap} at most, for a first version soon", d.reason);
    }
    d
}

/// [`decide_route`] before [`TaskFacts::effort_cap`].
fn route(policy: &Policy, limits: &Limits, s: &RouteSignals, facts: &TaskFacts) -> Decision {
    // 1. Your override.
    if let Some(choice) = &facts.user_override {
        return Decision {
            choice: choice.clone(),
            reason: "set by you".into(),
        };
    }
    // …and what you chose for the role.
    match &facts.role_choice {
        Some(RoleChoice {
            model: None,
            effort: None,
        })
        | None => {}
        Some(yours) => return for_role(policy, limits, s, facts, yours),
    }

    // 4–5. The base: the class's policy, the role's default, the default.
    let (base, base_reason) = base_of(policy, facts);

    // 2. Escalation: the task's own or its class's, whichever is higher.
    let steps = facts.escalation.max(s.class_level);
    if steps > 0 {
        let (choice, mut reason) = match policy.escalate(&base, steps) {
            Some(up) => {
                let why = if facts.escalation >= s.class_level {
                    format!(
                        "escalated {} from {}",
                        steps_label(steps),
                        policy::describe(&base)
                    )
                } else {
                    format!(
                        "{} tasks in this project escalated recently ({} from {}; {} clean \
                         completions step back down)",
                        facts.class.map(policy::class_label).unwrap_or("these"),
                        steps_label(steps),
                        policy::describe(&base),
                        policy.clean_to_step_down
                    )
                };
                (up, why)
            }
            None => (
                base.clone(),
                format!("{base_reason}; already at the top of the escalation ladder"),
            ),
        };
        // Fable only when you choose it (or the policy lets escalation climb there).
        if policy::tier(&choice.model) >= 3 && !policy.fable_on_escalation {
            let opus = ModelChoice::new("opus", Some("xhigh"));
            reason.push_str("; Fable only when you choose it, so Opus at xhigh");
            return Decision {
                choice: opus,
                reason,
            };
        }
        return Decision { choice, reason };
    }

    // 3. Fable only on your explicit choice.
    let (mut choice, mut reason) = (base, base_reason);
    if policy::tier(&choice.model) >= 3 {
        let effort = choice.effort.clone().unwrap_or_else(|| "high".into());
        reason =
            format!("{reason}, but Fable runs only when you choose it: Opus at {effort} instead");
        choice = ModelChoice::new("opus", Some(&effort));
    }

    // 3. The budget gate, for Opus-tier work.
    if policy::tier(&choice.model) >= 2 {
        let gate = &policy.gate_choice;
        let gate_text = policy::describe(gate);
        if let Some((pct, label)) = s.opus_weekly.filter(|(p, _)| *p >= limits.opus_gate_pct) {
            return Decision {
                choice: gate.clone(),
                reason: format!(
                    "the {label} window is at {} % (the gate is {} %): {gate_text} instead of {}",
                    pct_label(pct),
                    pct_label(limits.opus_gate_pct),
                    policy::describe(&choice)
                ),
            };
        }
        if let Some((spent, limit)) = s.budget.filter(|(_, l)| *l > 0.0) {
            let share = spent / limit * 100.0;
            if share >= limits.budgets.near_pct {
                return Decision {
                    choice: gate.clone(),
                    reason: format!(
                        "the project's daily budget is {:.0} % spent (${spent:.2} of \
                         ${limit:.2}, estimated): {gate_text} instead of {}",
                        share.floor(),
                        policy::describe(&choice)
                    ),
                };
            }
        }
    }
    Decision { choice, reason }
}

/// What a task runs with by the rules alone — its class's in the policy, else
/// its role's default, else the default — and which of them says so.
fn base_of(policy: &Policy, facts: &TaskFacts) -> (ModelChoice, String) {
    let class_choice = facts
        .class
        .and_then(|c| policy.for_class(c).map(|ch| (c, ch)));
    match (class_choice, &facts.role_default) {
        (Some((c, ch)), _) => (
            ch.clone(),
            format!("the policy for {} tasks", policy::class_label(c)),
        ),
        (None, Some(rd)) => (rd.clone(), "the role's default".to_string()),
        (None, None) => (
            ModelChoice::new("sonnet", Some("medium")),
            "the default for a task without a role".to_string(),
        ),
    }
}

/// Whether `d` says something else than those rules, for what the user left
/// open: an escalation, the budget gate, Fable's own rule or the effort cap
/// decided it (its reason says which).
pub fn adjusted(policy: &Policy, facts: &TaskFacts, d: &Decision) -> bool {
    let (base, _) = base_of(policy, facts);
    let yours = facts.role_choice.clone().unwrap_or_default();
    let plain = ModelChoice {
        model: yours.model.unwrap_or(base.model),
        effort: yours.effort.or(base.effort),
    };
    facts.user_override.is_none() && d.choice != plain
}

/// [`route`] with what the user chose for the role (`yours`): that holds,
/// whatever a task's kind, its failed gates or a budget say, and what they left
/// open is chosen as without it.
fn for_role(
    policy: &Policy,
    limits: &Limits,
    s: &RouteSignals,
    facts: &TaskFacts,
    yours: &RoleChoice,
) -> Decision {
    let rest = TaskFacts {
        role_choice: None,
        ..facts.clone()
    };
    match (&yours.model, &yours.effort) {
        (Some(model), Some(effort)) => Decision {
            choice: ModelChoice::new(model, Some(effort)),
            reason: "chosen by you for this role".into(),
        },
        (Some(model), None) => {
            // (No gate on a model that stays: only how hard it works is open.)
            let open = RouteSignals {
                class_level: s.class_level,
                ..Default::default()
            };
            let d = route(policy, limits, &open, &rest);
            Decision {
                choice: ModelChoice::new(model, d.choice.effort.as_deref()),
                reason: format!(
                    "the model chosen by you for this role; the effort: {}",
                    d.reason
                ),
            }
        }
        (None, effort) => {
            let d = route(policy, limits, s, &rest);
            Decision {
                choice: ModelChoice::new(&d.choice.model, effort.as_deref()),
                reason: format!(
                    "the effort chosen by you for this role; the model: {}",
                    d.reason
                ),
            }
        }
    }
}

/// The Opus weekly window of an account: `seven_day_opus` when the plan has
/// one, else the weekly window (which then limits Opus too).
pub fn opus_weekly_of(state: &AppState, account: &str) -> Option<(f64, &'static str)> {
    let usage = crate::claude::usage::current_for(state, account);
    if !usage.available {
        return None;
    }
    let find = |k: &str| usage.windows.iter().find(|w| w.key == k).map(|w| w.pct);
    find("seven_day_opus")
        .map(|p| (p, "Opus weekly"))
        .or_else(|| find("seven_day").map(|p| (p, "weekly")))
}

/// Gather what a decision about `facts` reads now.
pub fn route_signals(state: &AppState, facts: &TaskFacts) -> RouteSignals {
    let limits = state.scheduler.limits();
    let account = facts
        .account
        .clone()
        .unwrap_or_else(|| state.accounts.account_for_cwd(&facts.project));
    RouteSignals {
        opus_weekly: opus_weekly_of(state, &account),
        budget: limits
            .project_budget(&facts.project)
            .map(|limit| (state.scheduler.spend().project_today(&facts.project), limit)),
        class_level: facts
            .class
            .map(|c| lock(&state.scheduler.learned).class_level(&facts.project, c))
            .unwrap_or(0),
    }
}

/// What [`choose`] would say of `facts` now, for a team nobody started yet:
/// not a decision, so none is noted.
pub fn would_choose(state: &AppState, facts: &TaskFacts) -> Decision {
    let policy = state.scheduler.policy();
    let limits = state.scheduler.limits();
    let signals = route_signals(state, facts);
    decide_route(&policy, &limits, &signals, facts)
}

/// Choose a model and effort for a task.
pub fn choose(state: &AppState, facts: &TaskFacts) -> Decision {
    let decision = would_choose(state, facts);
    let mut routes = lock(&state.scheduler.routes);
    routes.push_front(RouteNote {
        at: now_ms(),
        project: facts.project.clone(),
        role: facts.role.clone(),
        class: facts.class,
        choice: decision.choice.clone(),
        reason: decision.reason.clone(),
    });
    routes.truncate(ROUTES_KEEP);
    decision
}

/// The escalation steps a task earned from its recorded failed gates
/// (every [`Policy::gates_per_step`] failed gates, one step), for
/// [`TaskFacts::escalation`]: the teams' launcher takes the higher of these
/// and the task's own escalations.
pub fn escalation_for(state: &AppState, task_id: &str) -> u8 {
    let policy = state.scheduler.policy();
    lock(&state.scheduler.learned).task_steps(task_id, &policy)
}

/// The `--fallback-model` for a choice (`opus` → `sonnet`), if the policy
/// gives its model family one.
pub fn fallback_for(state: &AppState, choice: &ModelChoice) -> Option<String> {
    state.scheduler.policy().fallback_for(choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mc(m: &str, e: &str) -> ModelChoice {
        ModelChoice::new(m, Some(e))
    }

    fn facts(class: Option<TaskClass>) -> TaskFacts {
        TaskFacts {
            project: "/Users/me/app".into(),
            role: Some("backend".into()),
            class,
            ..Default::default()
        }
    }

    fn route(s: &RouteSignals, f: &TaskFacts) -> Decision {
        decide_route(&Policy::default(), &Limits::default(), s, f)
    }

    #[test]
    fn the_signals_are_those_of_the_account_the_session_runs_under() {
        let st = crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-router-no-home")),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        );
        let tmp = tempfile::tempdir().unwrap();
        let work = st
            .accounts
            .add_directory("Work", &tmp.path().join("work"), None)
            .unwrap();
        crate::claude::usage::merge_stream_for(
            &st,
            &work.id,
            crate::claude::usage::StreamUpdate {
                windows: vec![("seven_day".into(), 97.0, None)],
                rejected: false,
            },
        );
        let mut f = facts(Some(TaskClass::Implement));
        // Not named: the project folder's account (the Default here).
        assert_eq!(route_signals(&st, &f).opus_weekly, None);
        f.account = Some(work.id.clone());
        assert_eq!(route_signals(&st, &f).opus_weekly, Some((97.0, "weekly")));
    }

    #[test]
    fn it_says_when_something_else_than_the_rules_decided() {
        let p = Policy::default();
        let calm = RouteSignals::default();
        let of = |s: &RouteSignals, f: &TaskFacts| adjusted(&p, f, &route(s, f));
        let mut f = facts(Some(TaskClass::Review));
        assert!(!of(&calm, &f), "the policy's own");
        let full = RouteSignals {
            opus_weekly: Some((97.0, "weekly")),
            ..Default::default()
        };
        assert!(of(&full, &f), "the budget gate");
        let up = RouteSignals {
            class_level: 1,
            ..Default::default()
        };
        assert!(of(&up, &facts(Some(TaskClass::Implement))), "escalated");
        // What you chose is yours, and what is left open may still be another.
        f.role_choice = Some(RoleChoice {
            model: Some("claude-opus-5-6".into()),
            effort: None,
        });
        assert!(!of(&full, &f));
        f.role_choice = Some(RoleChoice {
            model: None,
            effort: Some("max".into()),
        });
        assert!(!of(&calm, &f) && of(&full, &f));
        // Without a class: the role's default, but for Fable's own rule.
        let mut f = facts(None);
        f.role_default = Some(mc("opus", "xhigh"));
        assert!(!of(&calm, &f));
        f.effort_cap = Some("high".into());
        assert!(of(&calm, &f), "a first version soon");
        f.role_default = Some(mc("fable", "high"));
        assert!(of(&calm, &f));
    }

    #[test]
    fn your_override_always_wins() {
        let mut f = facts(Some(TaskClass::Review));
        f.user_override = Some(mc("fable", "max"));
        f.escalation = 3;
        let s = RouteSignals {
            opus_weekly: Some((99.0, "Opus weekly")),
            ..Default::default()
        };
        let d = route(&s, &f);
        assert_eq!(d.choice, mc("fable", "max"));
        assert_eq!(d.reason, "set by you");
    }

    /// What you chose for a role holds whatever a task's kind, its failed
    /// gates, a budget or a first version soon say; what you left open is
    /// chosen as ever.
    #[test]
    fn what_you_chose_for_a_role_holds_and_the_rest_is_chosen_as_ever() {
        let yours = |model: Option<&str>, effort: Option<&str>| {
            Some(RoleChoice {
                model: model.map(str::to_string),
                effort: effort.map(str::to_string),
            })
        };
        let tight = RouteSignals {
            opus_weekly: Some((99.0, "Opus weekly")),
            ..Default::default()
        };
        let mut f = facts(Some(TaskClass::Implement));
        f.role_default = Some(mc("sonnet", "low"));
        f.role_choice = yours(Some("claude-opus-5-6"), Some("max"));
        f.escalation = 2;
        f.effort_cap = Some("high".into());
        let d = route(&tight, &f);
        assert_eq!(d.choice, mc("claude-opus-5-6", "max"));
        assert_eq!(d.reason, "chosen by you for this role");
        // One on the task itself stands above it.
        f.user_override = Some(mc("haiku", "low"));
        assert_eq!(route(&tight, &f).choice, mc("haiku", "low"));
        f.user_override = None;

        // The model alone: no gate takes it, and how hard it works follows the
        // policy, a failed gate and a first version soon.
        f.role_choice = yours(Some("claude-opus-5-6"), None);
        f.escalation = 0;
        let d = route(&tight, &f);
        assert_eq!(d.choice, mc("claude-opus-5-6", "medium"));
        assert_eq!(
            d.reason,
            "the model chosen by you for this role; the effort: the policy for implementation tasks"
        );
        f.escalation = 3;
        assert_eq!(route(&tight, &f).choice, mc("claude-opus-5-6", "high"));
        f.effort_cap = None;
        assert_eq!(route(&tight, &f).choice, mc("claude-opus-5-6", "xhigh"));

        // The effort alone: the model is the policy's, or what its gate leaves.
        let mut f = facts(Some(TaskClass::Plan));
        f.role_choice = yours(None, Some("max"));
        f.effort_cap = Some("high".into());
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("opus", "max"));
        assert_eq!(
            d.reason,
            "the effort chosen by you for this role; the model: the policy for planning tasks"
        );
        assert_eq!(route(&tight, &f).choice, mc("sonnet", "max"));

        // Nothing chosen changes nothing.
        f.role_choice = Some(RoleChoice::default());
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(
            (d.choice, d.reason.as_str()),
            (mc("opus", "high"), "the policy for planning tasks")
        );
    }

    #[test]
    fn the_class_policy_comes_before_the_role_default() {
        let mut f = facts(Some(TaskClass::Review));
        f.role_default = Some(mc("sonnet", "low"));
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("opus", "high"));
        assert_eq!(d.reason, "the policy for review tasks");
        // `other` has no policy entry: the role's default.
        let mut f = facts(Some(TaskClass::Other));
        f.role_default = Some(mc("sonnet", "low"));
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("sonnet", "low"));
        assert_eq!(d.reason, "the role's default");
        let d = route(&RouteSignals::default(), &facts(None));
        assert_eq!(d.choice, mc("sonnet", "medium"));
        assert_eq!(d.reason, "the default for a task without a role");
    }

    #[test]
    fn escalation_climbs_and_says_from_where() {
        let mut f = facts(Some(TaskClass::Implement));
        f.escalation = 1;
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("sonnet", "high"));
        assert_eq!(d.reason, "escalated 1 step from Sonnet · medium");
        f.escalation = 2;
        assert_eq!(
            route(&RouteSignals::default(), &f).choice,
            mc("opus", "high")
        );
        // Escalation comes before the budget gate.
        let gated = RouteSignals {
            opus_weekly: Some((95.0, "Opus weekly")),
            ..Default::default()
        };
        assert_eq!(route(&gated, &f).choice, mc("opus", "high"));
        // At the top, it stays.
        f.escalation = 9;
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("opus", "xhigh"));
        let mut top = facts(Some(TaskClass::Review));
        top.role_default = None;
        top.escalation = 1;
        let d = decide_route(
            &Policy {
                classes: [("review".to_string(), mc("opus", "xhigh"))].into(),
                ..Policy::default()
            },
            &Limits::default(),
            &RouteSignals::default(),
            &top,
        );
        assert_eq!(d.choice, mc("opus", "xhigh"));
        assert!(d.reason.contains("already at the top"), "{}", d.reason);
    }

    #[test]
    fn a_class_escalation_applies_to_new_tasks_of_the_class() {
        let s = RouteSignals {
            class_level: 1,
            ..Default::default()
        };
        let d = route(&s, &facts(Some(TaskClass::Fix)));
        assert_eq!(d.choice, mc("sonnet", "high"));
        assert!(
            d.reason
                .starts_with("fix tasks in this project escalated recently"),
            "{}",
            d.reason
        );
        // A task's own, higher escalation wins without double counting.
        let mut f = facts(Some(TaskClass::Fix));
        f.escalation = 2;
        assert_eq!(route(&s, &f).choice, mc("opus", "high"));
    }

    #[test]
    fn the_budget_gate_steps_opus_down_to_sonnet_high() {
        let f = facts(Some(TaskClass::Plan));
        let s = RouteSignals {
            opus_weekly: Some((91.0, "Opus weekly")),
            ..Default::default()
        };
        let d = route(&s, &f);
        assert_eq!(d.choice, mc("sonnet", "high"));
        assert_eq!(
            d.reason,
            "the Opus weekly window is at 91 % (the gate is 85 %): Sonnet · high instead of Opus · high"
        );
        // Below the gate: Opus.
        let s = RouteSignals {
            opus_weekly: Some((84.9, "Opus weekly")),
            ..Default::default()
        };
        assert_eq!(route(&s, &f).choice, mc("opus", "high"));
        // A nearly spent budget gates too.
        let s = RouteSignals {
            budget: Some((17.2, 20.0)),
            ..Default::default()
        };
        let d = route(&s, &f);
        assert_eq!(d.choice, mc("sonnet", "high"));
        assert!(
            d.reason
                .starts_with("the project's daily budget is 86 % spent"),
            "{}",
            d.reason
        );
        // Sonnet work is never gated.
        let s = RouteSignals {
            opus_weekly: Some((99.0, "weekly")),
            budget: Some((30.0, 20.0)),
            ..Default::default()
        };
        assert_eq!(
            route(&s, &facts(Some(TaskClass::Implement))).choice,
            mc("sonnet", "medium")
        );
    }

    #[test]
    fn fable_runs_only_when_you_choose_it() {
        let mut f = facts(None);
        f.role_default = Some(mc("fable", "high"));
        let d = route(&RouteSignals::default(), &f);
        assert_eq!(d.choice, mc("opus", "high"));
        assert!(
            d.reason.contains("Fable runs only when you choose it"),
            "{}",
            d.reason
        );
        f.user_override = Some(mc("fable", "high"));
        assert_eq!(
            route(&RouteSignals::default(), &f).choice,
            mc("fable", "high")
        );
    }

    #[test]
    fn a_first_version_soon_takes_high_effort_at_most() {
        let mut p = Policy::default();
        p.classes.insert("implement".into(), mc("opus", "max"));
        let capped = |class, escalation, user_override| TaskFacts {
            effort_cap: Some("high".into()),
            escalation,
            user_override,
            ..facts(Some(class))
        };
        let decide =
            |f: &TaskFacts| decide_route(&p, &Limits::default(), &RouteSignals::default(), f);
        let d = decide(&capped(TaskClass::Implement, 0, None));
        assert_eq!(d.choice, mc("opus", "high"));
        assert_eq!(
            d.reason,
            "the policy for implementation tasks; high at most, for a first version soon"
        );
        // Below it nothing changes; a hard task still gets a better model.
        assert_eq!(
            decide(&capped(TaskClass::Test, 0, None)).choice,
            mc("sonnet", "medium")
        );
        let hard = decide(&capped(TaskClass::Test, 3, None));
        assert_eq!(hard.choice, mc("opus", "high"), "{}", hard.reason);
        // What you set on the task itself wins, as ever.
        let yours = capped(TaskClass::Implement, 0, Some(mc("opus", "max")));
        assert_eq!(decide(&yours).choice, mc("opus", "max"));
    }
}
