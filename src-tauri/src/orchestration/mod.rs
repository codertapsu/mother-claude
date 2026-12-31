//! Teams of sessions (docs/PLAN-BROWSER-AND-TEAMS.md §6–§9): workflow
//! templates and roles, the task board, role sessions Mother Claude launches
//! and stops, the model router and the scheduler.
//!
//! Contract between the areas, fixed before they were built:
//!
//! * [`router`] chooses a model and effort for a task ([`router::choose`]).
//! * [`capacity`] decides whether a role session may start now
//!   ([`capacity::admit`]) and says why not.
//! * [`metrics`] records what each task cost and how it ended
//!   ([`metrics::record_outcome`]).
//!
//! The teams side (templates, board, launcher, ownership guard, worktrees)
//! calls these three and nothing else of the scheduler side; the scheduler
//! side never launches or stops a session itself.

// The teams side (docs/TEAMS.md): workflow templates, the task board,
// teams and their role sessions, a session of the user's taking a role,
// the ownership guard, delegation, the team's thread, the gate Mother
// Claude runs, pausing a team, routines, the playbooks, the MCP tools, the
// routes and the WebSocket frame.
pub mod activity;
pub mod application;
pub mod board;
pub mod charter;
pub mod computers;
pub mod copies;
pub mod delegation;
pub mod deliverables;
pub mod events;
pub mod gate;
pub mod guard;
pub mod launcher;
pub mod lines;
pub mod mcp;
pub mod merged;
pub mod moves;
pub mod needs;
pub mod pause;
pub mod playbook;
pub mod projects;
pub mod proposals;
pub mod requests;
pub mod retro;
pub mod revisions;
pub mod roster;
pub mod routes;
pub mod routines;
pub mod runner;
pub mod stand_in;
pub mod suggestions;
pub mod take;
pub mod teams;
pub mod templates;
pub mod thread;
pub mod timing;
pub mod unanswered;
pub mod work;

pub mod capacity;
pub mod metrics;
pub mod router;

// The scheduler side behind those three (docs/ROUTING.md): host metrics,
// settings, the routing policy, outcomes, budgets, reports and its routes.
pub mod budget;
pub mod capacity_api;
pub mod classify;
pub mod host;
pub mod limits;
pub mod links;
pub mod outcomes;
pub mod outside;
pub mod policy;
pub mod reports;
pub mod scheduler;
pub mod sources;
pub mod unasked;
