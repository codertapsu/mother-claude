//! What an operation did to a task, as the board reports it.

use super::*;

/// What happened to a task (one operation can do several things).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Created,
    Claimed,
    Started,
    Note,
    Blocked,
    Unblocked,
    /// A task it depends on ended without being done: it cannot start
    /// (Mother Claude's; the lead hears of it, once).
    Stuck,
    /// A worker's proposal, accepted by the lead or the user.
    Accepted,
    /// A worker's proposal, declined (ended) before it was accepted.
    Declined,
    /// Its holder (or the lead) said what it needs to go on
    /// ([`WaitKind::Need`]).
    Needs,
    /// Its question went to the user: the lead passed it on, or it is for
    /// access.
    AskedUser,
    /// Mother Claude asked its holder for its result: the session stopped
    /// between turns holding it, with nothing to say
    /// ([`Board::ask_result`]).
    ResultAsked,
    /// Its holder stopped again without a result once it was asked: with
    /// [`ChangeKind::Needs`] it waits for the lead's decision
    /// ([`Board::no_result`]).
    NoResult,
    /// Its holder (or the lead or the user) set it aside until a time
    /// ([`WaitKind::Later`]).
    Aside,
    /// It waits for something the user does elsewhere, which they were not
    /// told of yet ([`Wait::for_user`]).
    ForUser,
    /// It is set aside no more: at its time (Mother Claude's), or as its
    /// holder, the lead or the user said ([`Board::look_again`]).
    LooksAgain,
    /// What it needed was answered: its question unblocked by the lead,
    /// the user or its holder.
    Answered,
    /// The lead or the user recorded a ruling on it (its history's last
    /// `ruling` line).
    Ruled,
    /// A reviewer gave a verdict on its work (its last [`Verdict`]): with
    /// [`ChangeKind::Review`] it went on to the next stage, with
    /// [`ChangeKind::Done`] it is done, with [`ChangeKind::Reopened`] it
    /// went back to its role.
    Reviewed,
    /// Sent back in its role's last round (or a new session's but the
    /// last): a new session of the role takes it.
    Fresh,
    /// Sent back after the new sessions' rounds too: it waits for the
    /// lead's ruling.
    RulingDue,
    /// Mother Claude queued its gate's run (at `task_done`, or run again).
    GateQueued,
    /// Its gate passed: with [`ChangeKind::Review`] its review goes on,
    /// with [`ChangeKind::Done`] it is done.
    GatePassed,
    /// Its gate failed or ran out of time: with [`ChangeKind::Reopened`]
    /// it went back to its role with the output, with
    /// [`ChangeKind::RulingDue`] it waits for the lead's ruling.
    GateFailed,
    /// Its gate was cancelled or could not run: its review goes on without
    /// it ([`ChangeKind::Review`]).
    GateSkipped,
    /// Where its work is on its way into the team's code changed
    /// ([`Merge`]): it waits to be merged, or it was found there.
    Merge,
    Review,
    Done,
    Failed,
    Cancelled,
    Reopened,
    Escalated,
    Edited,
    Reprioritised,
    Reassigned,
}

/// A task after an operation, and what the operation did.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub task: Task,
    pub kinds: Vec<ChangeKind>,
    pub actor: Actor,
    /// Its status before.
    pub before: TaskStatus,
    /// The session that held it before (a reassignment or cancel tells it).
    pub held_by: Option<String>,
}

impl Change {
    pub fn is(&self, k: ChangeKind) -> bool {
        self.kinds.contains(&k)
    }

    /// Whoever held it is not at it any more: handed in, ended, given away, set
    /// aside, or waiting for an answer. (What is said later of a task that ended
    /// is none of that, though it names its session on.)
    pub fn leaves_hand(&self) -> bool {
        let waits = self.is(ChangeKind::Aside) || self.is(ChangeKind::Blocked);
        self.before.held() && (!self.task.status.held() || waits)
    }

    /// It ended with this operation.
    pub fn ended(&self) -> bool {
        self.task.status.ended() && !self.before.ended()
    }
}
