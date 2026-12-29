//! A task its holder set aside until a time (docs/TEAMS.md "A task that looks
//! again later"): it waits for something outside of the team — a render, a
//! deployment, a sign-off in another app — that nobody on the board can
//! answer for. Its role keeps it and takes no other meanwhile; no model runs
//! for it, and nobody is reminded of it. At its time it goes back to its
//! holder with the note it was set aside with ([`Look`]). When what it waits
//! for is the user's to do elsewhere, a line says so to them ([`Told`]): it
//! stays on their list however often the task is set aside meanwhile, until
//! they or its holder say it is done.

use super::*;

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// The least and the most a task is set aside for at a time: each look is a
/// turn of its role's session.
pub const LATER_MIN_MS: i64 = 5 * MINUTE_MS;
pub const LATER_MAX_MS: i64 = 7 * DAY_MS;

/// When a task looks again (`task_update` `later`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Later {
    Now,
    /// In so many milliseconds.
    In(i64),
}

impl Later {
    /// `30m`, `2h`, `1h30m`, `1d`, or `now`.
    pub fn read(given: &str) -> Result<Self, String> {
        let how = || {
            "later takes a time from now, from \"5m\" to \"7d\" — \"30m\", \"2h\", \"1h30m\" — or \
             \"now\"."
                .to_string()
        };
        let text: String = given
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        if text == "now" {
            return Ok(Self::Now);
        }
        let (mut total, mut digits) = (0i64, String::new());
        // Each unit once, the larger one first.
        let mut last = i64::MAX;
        for c in text.chars() {
            let unit = match c {
                '0'..='9' if digits.len() < 6 => {
                    digits.push(c);
                    continue;
                }
                'm' => MINUTE_MS,
                'h' => HOUR_MS,
                'd' => DAY_MS,
                _ => return Err(how()),
            };
            let n: i64 = digits.parse().map_err(|_| how())?;
            if unit >= last {
                return Err(how());
            }
            (last, total) = (unit, total + n * unit);
            digits.clear();
        }
        if !digits.is_empty() || !(LATER_MIN_MS..=LATER_MAX_MS).contains(&total) {
            return Err(how());
        }
        Ok(Self::In(total))
    }
}

/// A time as a sentence says it, by this computer's clock.
pub fn clock(at: i64) -> String {
    let time = chrono::DateTime::from_timestamp_millis(at).map(|t| t.with_timezone(&chrono::Local));
    time.map_or_else(String::new, |t| t.format("%b %-d, %H:%M").to_string())
}

/// A task that was set aside and is looked at again: what its holder is told
/// with it, until it has said something of it since.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    /// The time it was set aside until.
    pub until: i64,
    /// What it waited for, in its holder's words.
    pub note: String,
    /// When its holder was to look at it.
    pub at: i64,
    /// Who had it look again before that time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// What its user had to do elsewhere for it, as they were told it
    /// ([`Told`]), once they said that it is done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_did: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What a task waits for its user to do elsewhere, as its role last said it,
/// and since when: news once. It stands until the user says it is done, its
/// role says so (an empty `forUser`) or asks for something else, or the task
/// ends.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Told {
    pub line: String,
    pub at: i64,
}

impl Wait {
    /// Set aside until `until`, for what `note` says, and for what the user
    /// does meanwhile (`for_user`).
    pub(super) fn later(until: i64, note: String, for_user: Option<String>) -> Self {
        Self {
            kind: WaitKind::Later,
            until: Some(until),
            note: Some(note),
            for_user,
            ..Default::default()
        }
    }
}

/// How long a look at a task keeps what its user does elsewhere on their list:
/// its role says well within it how that stands. One that goes on working
/// waits for them no more.
const LOOK_SHOWS_MS: i64 = 10 * MINUTE_MS;

impl Task {
    /// Its wait while it is set aside.
    pub fn aside(&self) -> Option<&Wait> {
        let w = self.wait.as_ref()?;
        (w.kind == WaitKind::Later && !self.status.ended()).then_some(w)
    }

    /// What it waits for the user to do elsewhere, and since when: while it is
    /// set aside, and from its time on until its role says how that stands —
    /// but for one that `works` (its session is in a turn) long after `now`
    /// was its time.
    pub fn for_user(&self, works: bool, now: i64) -> Option<(&str, i64)> {
        let told = self.told_user.as_ref().filter(|_| !self.status.ended())?;
        let goes_on = |l: &Look| works && now - l.at >= LOOK_SHOWS_MS;
        let looks = |l: &Look| l.by.is_none() && !goes_on(l);
        let shown = self.aside().is_some() || self.look.as_ref().is_some_and(looks);
        shown.then_some((told.line.as_str(), told.at))
    }

    /// It is set aside no more: back with its holder, who hears what it
    /// waited for (`by`: who ended it before its time). Whether it was.
    pub(super) fn looks_again(&mut self, by: Option<&str>, now: i64) -> bool {
        let Some(w) = self.aside().cloned() else {
            return false;
        };
        self.look = Some(Look {
            until: w.until.unwrap_or(now),
            note: w.note.unwrap_or_default(),
            at: now,
            by: by.map(str::to_string),
            ..Default::default()
        });
        self.wait = None;
        self.blocked = None;
        // It is asked for its result anew, should it say nothing.
        self.result_asked_at = None;
        self.log(now, by.unwrap_or(SYSTEM), "looks again", None);
        true
    }

    /// [`Self::looks_again`], when somebody (`by`) asks for it: its holder,
    /// that may look at it just then, hears of it too.
    pub(super) fn asked_again(&mut self, by: &str, now: i64) -> bool {
        if self.looks_again(Some(by), now) {
            return true;
        }
        let Some(look) = self.look.as_mut() else {
            return false;
        };
        (look.by, look.at) = (Some(by.to_string()), now);
        true
    }

    /// Its line in the history: one for as long as it waits, however often its
    /// holder looks how that stands — not a hundred of them that push out what
    /// the task went through before. (Worked on in between, it waits anew.)
    pub(super) fn log_aside(&mut self, now: i64, by: &str, text: String) {
        let looked = |h: &HistoryEntry| {
            h.action == "looks again" && h.by == SYSTEM && now - h.at < LOOK_SHOWS_MS
        };
        let put = |h: &HistoryEntry| h.action == "set aside";
        let before = match self.history.as_slice() {
            [.., a, l] if put(a) && looked(l) => 2,
            [.., a] if put(a) => 1,
            _ => return self.log(now, by, "set aside", Some(text)),
        };
        self.history.truncate(self.history.len() + 1 - before);
        if let Some(h) = self.history.last_mut() {
            h.detail = Some(text);
        }
    }
}

impl Board {
    /// The task role `role` keeps set aside: it takes no other meanwhile.
    pub fn aside_of(&self, role: &str) -> Option<&Task> {
        self.tasks
            .iter()
            .filter(|t| t.status.held() && t.role.as_deref() == Some(role))
            .find(|t| t.aside().is_some())
    }

    /// The tasks set aside whose time has come by `now`.
    pub fn looks_due(&self, now: i64) -> Vec<u64> {
        self.tasks
            .iter()
            .filter(|t| t.aside().is_some_and(|w| w.until.is_none_or(|u| u <= now)))
            .map(|t| t.id)
            .collect()
    }

    /// Task `id` was set aside and its time has come: its holder goes on with
    /// it. One nobody holds any more is handed out again, once nothing else
    /// holds it.
    pub fn look_again(&mut self, id: u64, now: i64) -> Result<Change, BoardError> {
        let facts = self.wait_facts();
        let task = self.get_mut(id)?;
        if !task.looks_again(None, now) {
            return Err(BoardError::Conflict(format!("Task {id} is not set aside.")));
        }
        let want = facts.wanted(task);
        set_wait(task, want, now);
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::LooksAgain],
            actor: Actor::System,
            before: task.status,
            held_by: task.claimed_by.clone(),
        })
    }
}
