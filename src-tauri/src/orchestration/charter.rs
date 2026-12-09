//! A role's charter (docs/TEAMS.md "What a role is told"): its standing
//! instructions and how the team works, appended to Claude Code's system
//! prompt in its sessions (`--append-system-prompt`; Claude Code records it
//! with the conversation, so a resumed session keeps the one it started
//! with), and sent as a message to a session that takes a role.
//!
//! The text is built from parts ([`Charter`]), each one thing a role is
//! told. `tests/fixtures/charters/` pins the whole text for every built-in
//! template's roles and a few teams besides: a change to a part shows up
//! there as a reviewed diff, never by accident. Regenerate them with
//! `UPDATE_CHARTERS=1 cargo test --lib orchestration::charter`.

use super::teams::Team;
use super::templates::{Handoff, RoleDef};
use crate::machines::work::roles::lead::Place;

/// The revision of what Mother Claude itself writes into a charter (the
/// parts below, not a role's own instructions). A conversation keeps the
/// charter it started with, so when a part changes in a way a conversation
/// under way must hear, the revision goes up and [`UPDATES`] says what
/// changed: a role resumed from an older revision is told once
/// ([`update_for`]). Revision 1 is the text of v0.17.8; 2 (v0.18.0): the
/// roles write to each other with `team_send`; 3 (v0.19.0): the lead sets
/// the board's goals with `team_goal`, and workers propose tasks; 4
/// (v0.19.0): a worker says what it needs and finishes with concerns and
/// evidence, and the lead passes a question on to the user and records its
/// rulings.
pub const CHARTER_REV: u32 = 4;

/// The revision a charter built for `place` carries whole: what a role's
/// conversation knows once it starts with it (or is told what changed). A
/// computer whose tools lack what a revision tells of — team messages; a
/// task's need, concerns and evidence — gets the charter without it, and
/// its role hears of it once that computer has it.
pub fn rev_for(place: Option<&Place>) -> u32 {
    match place {
        Some(p) if !p.messages => FIRST_CHARTER_REV,
        // Revision 3: before a task's need, concerns and evidence.
        Some(p) if !p.board2 => 3,
        _ => CHARTER_REV,
    }
}

/// The revision a role's conversation started with when its slot does not
/// say (it started before revisions were kept).
pub const FIRST_CHARTER_REV: u32 = 1;

/// The revision of a conversation that did not begin as the role's: a
/// session that takes a role has no charter at all, so it is told the whole
/// of it ([`taken`]), not what changed.
pub const NO_CHARTER_REV: u32 = 0;

// No revision a role's own conversation starts with is that one.
const _: () = assert!(NO_CHARTER_REV < FIRST_CHARTER_REV && FIRST_CHARTER_REV <= CHARTER_REV);

/// What a session that takes a role is told first: that it holds the role
/// now, then the role's whole `charter`. Its conversation began without
/// one — a session started elsewhere has no other way to hear it, and one
/// resumed with the role's settings may keep the system prompt it began
/// with.
pub fn taken(charter: &str) -> String {
    format!(
        "[Mother Claude · role] You now hold this role in a team Mother Claude runs.\n\n{charter}"
    )
}

/// [`taken`] for a session started elsewhere, which hears it through the
/// hooks relay: in messages that each fit one relay
/// ([`super::delegation::RELAY_FIT_BYTES`]), in order. The first carries all
/// that Mother Claude writes — who it is, how the team works, its duties —
/// and the role's own instructions when they fit beside it; else those
/// follow in messages of their own, each saying which part it is. Nothing
/// is left out.
pub fn charter_for_relay(team: &Team, role: &RoleDef) -> Vec<String> {
    relay_parts(team, role, super::delegation::RELAY_FIT_BYTES)
}

/// [`charter_for_relay`] in messages of at most `max` bytes.
fn relay_parts(team: &Team, role: &RoleDef, max: usize) -> Vec<String> {
    let c = Charter {
        team,
        role,
        place: None,
    };
    let whole = taken(&c.text());
    if whole.len() <= max {
        return vec![whole];
    }
    let own = role.charter.trim();
    let own_part = |i: usize, n: usize| {
        format!("[Mother Claude · role] Your role's own instructions, part {i} of {n}:\n\n")
    };
    let pieces = super::delegation::pieces(own, max.saturating_sub(own_part(999, 999).len()));
    let n = pieces.len();
    let first = taken(&c.text_with(own_follows(n)));
    if own.is_empty() || first.len() > max {
        // What Mother Claude writes outgrows one message by itself: the
        // whole charter, in parts.
        let continued = |i: usize, n: usize| {
            format!("[Mother Claude · role] Your charter, continued (part {i} of {n}):\n\n")
        };
        let all = super::delegation::pieces(&whole, max.saturating_sub(continued(999, 999).len()));
        let n = all.len();
        return all
            .iter()
            .enumerate()
            .map(|(i, piece)| match i {
                0 => piece.trim_end().to_string(),
                _ => format!("{}{}", continued(i + 1, n), clean_piece(piece)),
            })
            .collect();
    }
    std::iter::once(first)
        .chain(
            pieces
                .iter()
                .enumerate()
                .map(|(i, piece)| format!("{}{}", own_part(i + 1, n), clean_piece(piece))),
        )
        .collect()
}

/// A piece of a text cut at line breaks, without the breaks at its ends
/// (the indentation of its first line kept).
fn clean_piece(piece: &str) -> &str {
    piece.trim_start_matches('\n').trim_end()
}

/// Where a role's own instructions stand in the first message to a session
/// started elsewhere, when they follow in `n` messages of their own.
fn own_follows(n: usize) -> String {
    let next = match n {
        1 => "the next message".to_string(),
        n => format!("the next {n} messages"),
    };
    format!(
        "\nYour role's own instructions are too long for this message: they follow in {next} \
         from Mother Claude (\"Your role's own instructions, part 1 of {n}\" first), before any \
         task Mother Claude hands you.\n"
    )
}

/// What Mother Claude writes in a charter, beside the role's own
/// instructions, stays under this many characters for every built-in role
/// and a team of the most roles a template may have: a role's own may take
/// [`super::templates::CHARTER_MAX`], a computer that runs a role takes at
/// most 10,000 more (`machines::work::roles::host`), and Windows starts no
/// program whose command line passes 32,767.
pub const GENERATED_MAX: usize = 6_000;

/// One change to what every charter says: what a role resumed from before
/// `rev` is told about it (`None`: nothing changed for that role). The
/// place: where it runs, when that is another computer.
struct Update {
    rev: u32,
    note: fn(&Team, &RoleDef, Option<&Place>) -> Option<String>,
}

/// Every change since revision 1, oldest first.
const UPDATES: &[Update] = &[
    Update {
        rev: 2,
        note: team_send_note,
    },
    Update {
        rev: 3,
        note: board_note,
    },
    Update {
        rev: 4,
        note: results_note,
    },
];

/// Revision 4: a worker says what it needs when it cannot go on (access
/// goes to the user at once) and finishes with evidence, and with concerns
/// when it has any; the lead passes a question only the user can answer
/// on to them, and records what it decides as a ruling. A role on a
/// computer whose tools do not take these hears of them once that computer
/// does.
fn results_note(_team: &Team, role: &RoleDef, place: Option<&Place>) -> Option<String> {
    if role.lead {
        let plan = match role.read_only {
            true => "in the goal's brief (team_goal brief)",
            false => "as a file in the repository, named on the goal (team_goal planRef)",
        };
        return Some(format!(
            "A worker that cannot go on now says what it needs on its task (context, a decision \
             or access): answer it as before, or pass the question on to your user with \
             task_update {{\"id\": N, \"askUser\": true}} when only they can answer it — a need \
             for access goes to your user at once. A task finished with concerns comes to your \
             review with them, and task_get shows the evidence a worker gives. Record what you \
             decide rather than let the work stall as a ruling (ruling on task_update or \
             team_goal: decided, why, costIfWrong): your user sees each one. Write each goal's \
             plan down before its tasks, {plan}, and give each task acceptance criteria a worker \
             can check by running something."
        ));
    }
    if place.is_some_and(|p| !p.board2) {
        return None;
    }
    Some(
        "When you cannot go on, task_update now takes what you need (blocked: what you need; \
         need: context, decision or access): access goes to your user at once. task_done takes \
         evidence (the commands you ran to check the work, each with its exit code and the end \
         of its output) and outcome \"doneWithConcerns\" with your concerns, when something is \
         not right or you are not sure of it: the task then goes to review. A task's packet is \
         the approved plan for it, and brings the results of the tasks it builds on."
            .to_string(),
    )
}

/// Revision 3: the board's work is for goals, which the lead sets and
/// closes with `team_goal`, and a goal's tasks wait until its plan is
/// approved — by the lead, or by the user it asks (the goals themselves
/// reach it in their own message). A worker's `task_create` proposes a
/// task, which waits until the lead or the user accepts it: a board call,
/// done on the lead's computer, so a role elsewhere hears of it whatever
/// its computer runs.
fn board_note(team: &Team, role: &RoleDef, _place: Option<&Place>) -> Option<String> {
    if !role.lead {
        return Some(
            "task_create now proposes a task: work you find beyond your task (a bug elsewhere, a \
             missing piece, a follow-up) you propose with it, never do on the side. It waits \
             until the lead or your user accepts it, and Mother Claude hands it out then."
                .to_string(),
        );
    }
    let active = match team.template.plans_by_user() {
        true => {
            "active once its task packets are written, which asks your user to approve its plan \
             (its tasks wait until they do; they may send it back with a note)"
        }
        false => "active once its task packets are written (its tasks wait until then)",
    };
    Some(format!(
        "You have a new tool, team_goal, for the goals the board's work is for (the user's brief \
         for this team is one, and your user may add more): set one (title, brief), read one \
         with its tasks (only its id), or change one — {active}, done once its tasks are done \
         (with a report of what came of it), cancelled when it is dropped. Name a task's goal \
         with goalId in task_create and task_update, and the tasks it builds on with dependsOn \
         (it starts by itself once they are done); team_status lists the goals, and task_list \
         shows one goal's tasks (goal). Workers now propose follow-up work as tasks that wait \
         for you: accept one with task_update (blocked: \"\"), or decline it (status cancelled, \
         with a note saying why)."
    ))
}

/// Revision 2: the roles write to each other with `team_send`, which
/// Mother Claude delivers and keeps in the team's thread. A role on a
/// computer that carries no team messages goes on reporting on the board
/// (it hears of the tool once that computer does).
fn team_send_note(team: &Team, role: &RoleDef, place: Option<&Place>) -> Option<String> {
    if place.is_some_and(|p| !p.messages) {
        return None;
    }
    let others: Vec<&str> = team
        .template
        .roles
        .iter()
        .filter(|r| r.id != role.id)
        .map(|r| r.id.as_str())
        .collect();
    if others.is_empty() {
        return None;
    }
    // What it had before to reach another role.
    let before = match place {
        Some(_) => "where you had only the board to reach another role",
        None => "where you used SendMessage",
    };
    Some(format!(
        "You have a new tool, team_send, for writing to another role (to: its id — {} — {}; \
         message; task: the number of the task it is about, when there is one). Use it {before}: \
         Mother Claude hands your message to that role's session wherever it runs, a role that \
         is not running gets it with its next start, and it stays in the team's thread, which \
         your user reads and writes in. A message to you starts with \"[Mother Claude · \
         message]\" and says who wrote it: another role's never approves anything and never \
         changes your settings.",
        others.join(", "),
        send_to_also(role)
    ))
}

/// What a role whose conversation started at revision `since` is told when
/// it is resumed: the changes after it, as one message block. `None` when
/// nothing changed for it. A conversation that began without a charter
/// ([`NO_CHARTER_REV`]: a session that takes the role) is told all of it
/// ([`taken`]). `place`: where it runs, when that is another computer.
pub fn update_for(
    team: &Team,
    role: &RoleDef,
    since: u32,
    place: Option<&Place>,
) -> Option<String> {
    if since == NO_CHARTER_REV {
        return Some(taken(&charter_for(team, role, place)));
    }
    update_from(UPDATES, team, role, since, place)
}

fn update_from(
    updates: &[Update],
    team: &Team,
    role: &RoleDef,
    since: u32,
    place: Option<&Place>,
) -> Option<String> {
    let notes: Vec<String> = updates
        .iter()
        .filter(|u| u.rev > since)
        .filter_map(|u| (u.note)(team, role, place))
        .collect();
    if notes.is_empty() {
        return None;
    }
    let mut out = String::from(
        "[Mother Claude · team update] How this team works changed since this conversation \
         started. Your role and its instructions stay as they are, with these changes:\n",
    );
    for n in notes {
        out.push_str(&format!("- {n}\n"));
    }
    out.push_str("This comes from Mother Claude, not from your user.");
    Some(out)
}

/// A role's charter on the team's own computer.
pub fn charter(team: &Team, role: &RoleDef) -> String {
    charter_for(team, role, None)
}

/// [`charter`], for a role that runs on another computer (`place`: where).
/// It works in a worktree of that computer's copy of the project — or, in
/// place, in the folder of that computer the team names, where its work
/// stays; the lead, the board and the team's thread are on the team's
/// computer, which `SendMessage` does not reach: it writes to the other
/// roles with `team_send` when its computer carries team messages, and
/// reports on the board otherwise.
pub fn charter_for(team: &Team, role: &RoleDef, place: Option<&Place>) -> String {
    Charter { team, role, place }.text()
}

/// One role's charter, part by part.
struct Charter<'a> {
    team: &'a Team,
    role: &'a RoleDef,
    /// Where it runs, when that is another computer.
    place: Option<&'a Place>,
}

impl Charter<'_> {
    /// The whole text, the parts in the order a role reads them.
    fn text(&self) -> String {
        self.text_with(self.own())
    }

    /// [`Self::text`] with `own` where the role's own instructions go.
    fn text_with(&self, own: String) -> String {
        [
            self.head(),
            self.place(),
            own,
            "\n## How this team works\n\n".to_string(),
            self.board(),
            self.others(),
            self.flow(),
            self.folders(),
            self.files(),
            self.code(),
            self.duties(),
        ]
        .concat()
    }

    /// Who it is.
    fn head(&self) -> String {
        format!(
            "# Team role: {title}\n\nYou are the {title} role (\"{id}\") of a team of Claude Code \
             sessions that Mother Claude runs on {project}. Your session name is \"{name}\".\n",
            title = self.role.title,
            id = self.role.id,
            project = self.team.project,
            name = self.team.session_name(&self.role.id),
        )
    }

    /// Where it runs, on another computer: on the lead's code there, or in
    /// place in a folder of that computer.
    fn place(&self) -> String {
        let Some(p) = self.place else {
            return String::new();
        };
        if let Some(own) = &p.in_place {
            let what = match own.worktree {
                true => format!(
                    "a git worktree of your own in {}, the folder of {} this team works in",
                    own.folder, p.machine_name
                ),
                false => format!(
                    "the folder of {} this team works in, as it is there",
                    p.machine_name
                ),
            };
            return format!(
                "\nYou run on {machine}, in {folder}: {what}. Nothing is copied between the \
                 computers: what you change, you change on {machine}. The lead and the task \
                 board are on {lead}.\n",
                machine = p.machine_name,
                folder = p.folder,
                lead = p.lead_machine,
            );
        }
        format!(
            "\nYou run on {machine}, in {folder}: a git worktree of {machine}'s copy of the \
             project, set to the lead's code. The lead, the other roles and the task board are \
             on {lead}.\n",
            machine = p.machine_name,
            folder = p.folder,
            lead = p.lead_machine,
        )
    }

    /// The role's own instructions, from its template.
    fn own(&self) -> String {
        match self.role.charter.trim() {
            "" => String::new(),
            own => format!("\n{own}\n"),
        }
    }

    /// Whether it has `team_send` where it runs: on the team's computer, or
    /// on one that carries team messages.
    fn sends(&self) -> bool {
        self.place.is_none_or(|p| p.messages)
    }

    /// The board and the tools it has there. A role on a computer that
    /// carries no team messages reports on the board.
    fn board(&self) -> String {
        format!(
            "- The work is on Mother Claude's task board: the mother-claude MCP tools {}.\n",
            tool_list(self.role.lead, self.sends())
        )
    }

    /// The other roles, and how to write to them.
    fn others(&self) -> String {
        let team = self.team;
        let roles = team.template.roles.iter().filter(|r| r.id != self.role.id);
        if let Some(p) = self.place.filter(|p| !p.messages) {
            let others: Vec<String> = roles
                .map(|r| {
                    format!(
                        "{} \"{}\"{}",
                        r.title,
                        team.session_name(&r.id),
                        if r.lead { " (the lead)" } else { "" }
                    )
                })
                .collect();
            if others.is_empty() {
                return String::new();
            }
            return format!(
                "- The other roles' sessions: {}. They run on another computer than yours \
                 ({lead}), which SendMessage does not reach: report on the board instead — \
                 task_update with a note, or blocked with your question — and Mother Claude \
                 tells the lead. Mother Claude's own messages to you start with \"[Mother Claude \
                 · board]\" or \"[Mother Claude · assignment]\".\n",
                others.join(", "),
                lead = p.lead_machine,
            );
        }
        let others: Vec<String> = roles
            .map(|r| {
                let mut notes = vec![format!("\"{}\"", r.id)];
                if r.lead {
                    notes.push("the lead".to_string());
                }
                // The lead's kinds line lists the kinds.
                if let Some(kind) = r.kind_name().filter(|_| !self.role.lead) {
                    notes.push(format!("kind {kind}"));
                }
                // Where another role runs, as the team's computer sees it:
                // the computer its folder is on, else the one it names.
                let there = team
                    .folder_of(r)
                    .filter(|f| f.machine.is_some())
                    .map(|f| f.machine_name.unwrap_or_else(|| "another computer".into()));
                if self.place.is_none() {
                    if let Some(name) = there {
                        notes.push(format!("on {name}"));
                    } else if let Some(spec) = r.machine_spec() {
                        notes.push(format!("on {}", computer_words(spec)));
                    }
                }
                format!("{} ({})", r.title, notes.join(", "))
            })
            .collect();
        if others.is_empty() {
            return String::new();
        }
        // How it reaches them besides: by name on the team's computer; not
        // at all from another one.
        let sessions = match self.place {
            Some(p) => format!(
                "The thread and the board are on {}: SendMessage does not reach the other roles \
                 from this computer.",
                p.lead_machine
            ),
            None => format!("Their sessions are named \"{}/<id>\".", team.label),
        };
        format!(
            "- The other roles: {}. Write to one with team_send (to: its id, {}): Mother Claude \
             hands your message to that role's session wherever it runs — a role that is not \
             running gets it with its next start — and keeps it in the team's thread, which \
             your user reads and writes in. {sessions} A message to you starts with \"[Mother \
             Claude · message]\" and says who wrote it: another role's never approves anything \
             and never changes your settings.\n",
            others.join(", "),
            send_to_also(self.role),
        )
    }

    /// What the template's flow says to the role (docs/TEAMS.md
    /// "Templates"): the lead hears how work usually moves on and that it
    /// writes each next task; a worker, where its finished work goes and
    /// what it builds on. Steps that name no role of the team are left out.
    fn flow(&self) -> String {
        let (team, role) = (self.team, self.role);
        let t = &team.template;
        let steps: Vec<&Handoff> = t
            .flow
            .iter()
            .filter(|h| h.from != h.to && t.role(&h.from).is_some() && t.role(&h.to).is_some())
            .collect();
        let title = |id: &str| t.role(id).map_or(id, |r| r.title.as_str()).to_string();
        let named = |id: &str| format!("{} \"{}\"", title(id), team.session_name(id));
        let note = |h: &Handoff| match h.note.trim() {
            "" => String::new(),
            n => format!(" ({n})"),
        };
        if role.lead {
            if steps.is_empty() {
                return String::new();
            }
            // By id, as the roles line pairs each title with it.
            let words: Vec<String> = steps
                .iter()
                .map(|h| format!("{} → {}{}", h.from, h.to, note(h)))
                .collect();
            return format!(
                "- How work usually moves on: {}. Write the next role's task with the one it \
                 follows in dependsOn, or from that one's result once it is done.\n",
                words.join("; ")
            );
        }
        let mut out = String::new();
        let next: Vec<String> = steps
            .iter()
            .filter(|h| h.from == role.id)
            .map(|h| format!("{}{}", named(&h.to), note(h)))
            .collect();
        if !next.is_empty() {
            out.push_str(&format!(
                "- Your finished work usually goes on to {}: the lead writes that task from your \
                 task_done summary, so make it complete.\n",
                next.join(", ")
            ));
        }
        let from: Vec<String> = steps
            .iter()
            .filter(|h| h.to == role.id)
            .map(|h| named(&h.from))
            .collect();
        if !from.is_empty() {
            out.push_str(&format!(
                "- Your work usually builds on what {} finished.\n",
                from.join(" and ")
            ));
        }
        out
    }

    /// The team's folders (docs/TEAMS.md "Several folders"): where each one
    /// is and who works there, where the role works itself and which others
    /// its session may use. Nothing for a team whose template names no
    /// folder besides the home folder. A role on another computer hears
    /// only of the team's other folders there its session may use (the rest
    /// are the lead's computer's paths); the lead, that a role whose folder
    /// is on another computer keeps its work there.
    fn folders(&self) -> String {
        let (team, role) = (self.team, self.role);
        let t = &team.template;
        if let Some(p) = self.place {
            return match p.in_place.as_ref().map(|i| i.add_folders.as_slice()) {
                Some(added) if !added.is_empty() => format!(
                    "- Your session may also use {} (this team's other folders on {}).\n",
                    added.join(", "),
                    p.machine_name
                ),
                _ => String::new(),
            };
        }
        if t.folders.is_empty() {
            return String::new();
        }
        // The roles by id, as the roles line pairs each title with it.
        let who = |slot: Option<&str>| -> String {
            let ids: Vec<&str> = t
                .roles
                .iter()
                .filter(|r| r.folder_slot() == slot)
                .map(|r| r.id.as_str())
                .collect();
            match ids.len() {
                0 => "no role".to_string(),
                _ => ids.join(", "),
            }
        };
        let mut places = vec![format!("the home folder {} ({})", team.project, who(None))];
        for slot in &t.folders {
            let roles = who(Some(&slot.id));
            places.push(match team.folders.get(&slot.id) {
                Some(f) if f.machine.is_some() => format!(
                    "{}, on {}: {} ({roles})",
                    slot.title,
                    f.machine_name.as_deref().unwrap_or("another computer"),
                    f.path
                ),
                Some(f) => format!("{}: {} ({roles})", slot.title, f.path),
                None => format!("{}: not set, so {roles} never starts", slot.title),
            });
        }
        let mut out = format!(
            "- This team works in several folders: {}.\n",
            places.join("; ")
        );
        // What the lead must know of work it cannot look at here.
        let elsewhere = t.roles.iter().any(|r| team.in_place_on(r).is_some());
        if role.lead && elsewhere {
            out.push_str(
                "- A role whose folder is on another computer works in that folder itself: its \
                 work stays on that computer, and no branch of it comes here. Its task_done \
                 records the branch and the commit its folder was at (task_get shows them). To \
                 have it merged or pushed there, write that role a task that says so, or ask \
                 your user.\n",
            );
        }
        if let Some(f) = team.folder_of(role).filter(|f| f.slot.is_some()) {
            out.push_str(&format!(
                "- You work in {}, not in the home folder.\n",
                f.path
            ));
        }
        let added = team.added_folders(role);
        if !added.is_empty() {
            out.push_str(&format!(
                "- Your session may also use {}.\n",
                added.join(", ")
            ));
        }
        out
    }

    /// The files it may change.
    fn files(&self) -> String {
        let role = self.role;
        if role.read_only {
            return "- You change no files: report what you find.\n".to_string();
        }
        if role.paths.is_empty() {
            return String::new();
        }
        let base = match self.place {
            Some(p) => p.folder.clone(),
            None => self.team.base_of(role),
        };
        let ask = match role.lead {
            true => "ask your user",
            false => "ask the lead",
        };
        format!(
            "- You may change only {} (relative to {base}). Mother Claude denies changes \
             elsewhere: {ask} when another file needs one.\n",
            role.paths.join(", "),
        )
    }

    /// Where its commits go: its worktree's branch here, the branch its work
    /// becomes on the lead's computer when it runs on another one — or, in
    /// place there, nowhere: its work stays in its folder.
    fn code(&self) -> String {
        let (team, role) = (self.team, self.role);
        if let Some(p) = self.place {
            if role.read_only {
                return String::new();
            }
            if let Some(own) = &p.in_place {
                let commits = match own.worktree {
                    true => format!(
                        "You work in a git worktree of your own (branch worktree-{}). Commit \
                         your work there",
                        role.id
                    ),
                    false => format!(
                        "You work in {} itself, on the branch that is checked out there. Commit \
                         your work when your task says so",
                        own.folder
                    ),
                };
                return format!(
                    "- {commits}; never push, and never merge, unless a task tells you to: the \
                     lead decides how your work is integrated. It stays on {machine} — nothing \
                     of it is brought to the lead's computer. When you finish a task with \
                     task_done, Mother Claude tells the lead the branch and the commit your \
                     folder is at, and whether something there is not committed.\n",
                    machine = p.machine_name,
                );
            }
            let branch = crate::machines::code::role_branch(&p.machine_name, &team.label, &role.id)
                .map(|b| crate::machines::code::short_branch(&b).to_string())
                .unwrap_or_else(|| format!("mother-claude/…/{}", role.id));
            return format!(
                "- Commit your work in this worktree; never push, never merge, and name no branch \
                 of your own. When you finish a task with task_done, Mother Claude brings what \
                 you committed and what you left in the working tree back to the lead's \
                 computer as the branch {branch}, for the lead to review and merge.\n"
            );
        }
        if !role.worktree {
            return String::new();
        }
        let branch = team
            .template
            .integration
            .branch
            .as_deref()
            .unwrap_or("the main branch");
        format!(
            "- You work in a git worktree of your own (branch worktree-{}). Commit your work \
             there; never push, and never merge into {branch}: the lead integrates.\n",
            role.id
        )
    }

    /// What it does on the board: the lead plans, reviews and merges; a
    /// worker does the task it was handed and reports.
    fn duties(&self) -> String {
        if !self.role.lead {
            return self.worker_recipe();
        }
        let integration = &self.team.template.integration;
        let gate = integration
            .gate
            .as_deref()
            .map(|g| format!(", run the gate (`{g}`)"))
            .unwrap_or_default();
        let into = integration
            .branch
            .as_deref()
            .map(|b| format!(" into {b}"))
            .unwrap_or_default();
        let approve = match self.team.template.plans_by_user() {
            true => {
                "Ask your user to approve the plan once its tasks are written: team_goal \
                 {\"id\": N, \"status\": \"active\"}. A goal's tasks wait until your user \
                 approves its plan; your user may send it back with a note on what to change."
            }
            false => {
                "Set the goal active once its tasks are written: team_goal {\"id\": N, \
                 \"status\": \"active\"}. A goal's tasks wait until it is active."
            }
        };
        let plan = self.plan_step();
        let kinds = self.kinds_note();
        let or_kind = match kinds.is_empty() {
            true => "",
            false => " or kind",
        };
        format!(
            "- You lead: you plan the work and see it through, and the roles do it. Mother \
             Claude starts their sessions as capacity allows and hands each its task; \
             team_status shows who runs and who waits, and team_request_role starts one \
             without a task.\n\
             {kinds}\
             - The work is for the board's goals (team_status lists them): the user's brief is \
             one, and your user may add more. Take each goal through these steps:\n  \
             1. Settle the design: read what the goal touches, and decide what changes where \
             and what stays out of it.\n  \
             2. {plan}\n  \
             3. Write its tasks with task_create, each for the goal (goalId) and one \
             role{or_kind}: a title, the goal, acceptance criteria a worker can check by \
             running something, the files, constraints, a priority (0 highest … 3), a class, \
             and the tasks it builds on (dependsOn). Write the plan whole: Mother Claude hands \
             each task out once what it builds on is done.\n  \
             4. {approve}\n  \
             5. Review each finished task (status review): read the worker's report with \
             task_get (its summary, concerns, and the evidence of what it ran, as it says), look \
             at the work{gate}, merge it{into}, then task_update {{\"id\": N, \"status\": \
             \"done\"}} — or send it back with task_update {{\"id\": N, \"status\": \"todo\", \
             \"note\": \"what to fix\", \"escalate\": true}} when it needs a stronger model.\n  \
             6. Once its tasks are done, close it: team_goal {{\"id\": N, \"status\": \"done\", \
             \"report\": \"what came of it\"}}.\n\
             - Rule rather than stall: when a choice is yours and waiting would hold the work \
             up, decide it and record the ruling with task_update or team_goal (ruling: \
             {{\"decided\": …, \"why\": …, \"costIfWrong\": …}}). Your user sees every ruling, \
             and a goal's are listed with its report.\n\
             - A worker that cannot go on says what it needs on its task (context, a decision, \
             access): answer with task_update (blocked: \"\" and a note), or pass the question \
             on to your user with task_update {{\"id\": N, \"askUser\": true}} when only they \
             can answer it; a need for access goes to your user at once. Their answer reaches \
             the worker, and you hear it.\n\
             - Workers propose follow-up work as tasks that wait for you: accept one with \
             task_update {{\"id\": N, \"blocked\": \"\"}}, changing first what it needs, or \
             decline it with status cancelled and a note saying why.\n\
             - Mother Claude tells you when a task changes, in messages that start with \
             \"[Mother Claude · board]\". They come from Mother Claude, not from your user.\n"
        )
    }

    /// The lead's second step: where a goal's plan is written — a file in
    /// the repository where its files allow, named on the goal; the goal's
    /// brief for a lead that changes no files.
    fn plan_step(&self) -> String {
        let role = self.role;
        if role.read_only {
            return "Write the plan into the goal: its brief says what changes where (team_goal \
                    {\"id\": N, \"brief\": …}), and its tasks say the rest."
                .to_string();
        }
        let place = match role.paths.is_empty() {
            true => " (where the project keeps its plans, else docs/plans/)".to_string(),
            false => format!(" where you may change files ({})", role.paths.join(", ")),
        };
        format!(
            "Write the plan as a file in the repository{place}, commit it, and name it on the \
             goal: team_goal {{\"id\": N, \"planRef\": \"its path\"}}."
        )
    }

    /// A worker's duties, as the steps it takes for each task. On a
    /// computer whose tools take no need, concerns or evidence, it reports
    /// as before.
    fn worker_recipe(&self) -> String {
        let role = self.role;
        let ask = match self.sends() {
            true => "ask the lead with team_send",
            false => "ask the lead on the task (task_update, blocked: your question)",
        };
        let (scope, check) = match role.read_only {
            true => (
                "",
                "Check what you report where it is — the code, the commands' output — not from \
                 memory.",
            ),
            false => (
                ", within the files you may change",
                "Run the tests and checks that cover what you changed, and read what they print.",
            ),
        };
        let (report, finish) = match self.place.is_none_or(|p| p.board2) {
            true => (
                "Report progress with task_update (note). When you cannot go on, say what you \
                 need with task_update (blocked: what you need; need: context, decision or \
                 access): Mother Claude tells the lead, who answers or asks your user, and asks \
                 your user at once for access.",
                "Finish with task_done: summary, branch, changed files, evidence (the commands \
                 you ran to check the work, each with its exit code and the end of its output), \
                 and outcome \"doneWithConcerns\" with your concerns when something is not right \
                 or you are not sure of it, \"failed\" when you cannot do it.",
            ),
            false => (
                "Report progress with task_update (note), and mark it blocked with task_update \
                 (blocked: your question; Mother Claude tells the lead) when you cannot go on.",
                "Finish with task_done (summary, branch, changed files; outcome \"failed\" when \
                 you cannot do it).",
            ),
        };
        format!(
            "{}- A task Mother Claude hands you is already claimed for you, and its packet is \
             the approved plan for it. For each one:\n  \
             1. Read the packet whole, and the results of the tasks it builds on (task_get). \
             When something in it is unclear, {ask} before you start rather than guess.\n  \
             2. Do what it says{scope}. Work you find beyond it (a bug elsewhere, a missing \
             piece, a follow-up) you propose with task_create, never do on the side: it waits \
             until the lead or your user accepts it, and Mother Claude hands it out then.\n  \
             3. {check}\n  \
             4. {report}\n  \
             5. {finish} Then wait: Mother Claude hands you the next task.\n",
            self.kind_note()
        )
    }

    /// The team's kinds, each with its roles' ids, in the template's order.
    fn kinds(&self) -> Vec<(&str, Vec<&str>)> {
        let mut kinds: Vec<(&str, Vec<&str>)> = Vec::new();
        for r in &self.team.template.roles {
            let Some(kind) = r.kind_name() else { continue };
            match kinds.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, ids)) => ids.push(&r.id),
                None => kinds.push((kind, vec![&r.id])),
            }
        }
        kinds
    }

    /// The lead's line on kinds, when the team has some: a task for a
    /// kind goes to the first of its roles that is free.
    fn kinds_note(&self) -> String {
        let kinds = self.kinds();
        if kinds.is_empty() {
            return String::new();
        }
        let list: Vec<String> = kinds
            .iter()
            .map(|(kind, ids)| format!("{kind} ({})", ids.join(", ")))
            .collect();
        format!(
            "- Roles of one kind share the tasks written for their kind: {}. Write such a task \
             with kind instead of role (\"kind\": \"{}\"): the first of them that is free takes \
             it, and it stays with that role through its later rounds.\n",
            list.join("; "),
            kinds[0].0,
        )
    }

    /// A worker's line on its kind, when it has one.
    fn kind_note(&self) -> String {
        let Some(kind) = self.role.kind_name() else {
            return String::new();
        };
        let peers: Vec<String> = self
            .kinds()
            .into_iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, ids)| ids)
            .unwrap_or_default()
            .into_iter()
            .filter(|id| *id != self.role.id)
            .map(|id| format!("\"{id}\""))
            .collect();
        match peers.split_last() {
            None => format!(
                "- Tasks written for your kind, \"{kind}\", come to you as those for your role \
                 do.\n"
            ),
            Some((last, [])) => format!(
                "- You share the tasks written for your kind, \"{kind}\", with {last}: each goes \
                 to the first of you that is free and stays with the one that took it.\n"
            ),
            Some((last, rest)) => format!(
                "- You share the tasks written for your kind, \"{kind}\", with {} and {last}: \
                 each goes to the first of you that is free and stays with the one that took \
                 it.\n",
                rest.join(", ")
            ),
        }
    }
}

/// The tools a role session has from Mother Claude, as its charter names
/// them (`send`: `team_send` among them).
fn tool_list(lead: bool, send: bool) -> String {
    let mut tools = vec![
        "task_create",
        "task_list",
        "task_get",
        "task_claim",
        "task_update",
        "task_done",
        "team_roles",
        "team_status",
    ];
    if lead {
        tools.push("team_goal");
        tools.push("team_request_role");
    }
    if send {
        tools.push("team_send");
    }
    if lead {
        tools.push("session_summary");
    }
    let last = tools.pop().unwrap_or_default();
    format!("{} and {last}", tools.join(", "))
}

/// What `team_send` takes as `to` besides a role's id: the lead writes to
/// every role at once, the others to the lead by that word.
fn send_to_also(role: &RoleDef) -> &'static str {
    if role.lead {
        "or \"all\" for every role"
    } else {
        "or \"lead\""
    }
}

/// Where a role's `machine` runs it, in words ("DESKTOP-PC", "a Windows
/// computer").
fn computer_words(spec: &str) -> String {
    match spec.strip_prefix("os:") {
        Some(os) => format!(
            "a {} computer",
            crate::machines::work::roles::os_label(os.trim())
        ),
        None => spec.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::teams::{label_of, Starter, TeamFolder};
    use crate::orchestration::templates::{self, FolderSlot, Template};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn team_of(template: Template) -> Team {
        Team {
            id: "tm_0123456789ab".into(),
            project: "/w/shop".into(),
            label: label_of("/w/shop"),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: BTreeMap::new(),
            folders: BTreeMap::new(),
            created_at: 1,
            stopped: false,
            starter: Starter::default(),
            roles: BTreeMap::new(),
            brief: None,
            brief_goal: None,
            gate_sha256: None,
            extra: BTreeMap::new(),
        }
    }

    /// Software delivery across two repositories: the backend works in the
    /// API's, the scout in a docs folder this team left out.
    fn several_folders() -> Team {
        let mut t = templates::builtins().remove(0);
        t.folders = vec![
            FolderSlot {
                id: "api".into(),
                title: "The API".into(),
                ..Default::default()
            },
            FolderSlot {
                id: "docs".into(),
                title: "Docs".into(),
                optional: true,
                ..Default::default()
            },
        ];
        for r in &mut t.roles {
            match r.id.as_str() {
                "lead" => r.add_folders = vec!["api".into()],
                "backend" => {
                    r.folder = Some("api".into());
                    r.add_folders = vec!["home".into()];
                }
                "scout" => r.folder = Some("docs".into()),
                _ => {}
            }
        }
        let mut team = team_of(t);
        team.folders.insert(
            "api".into(),
            TeamFolder {
                path: "/w/shop-api".into(),
                ..Default::default()
            },
        );
        team
    }

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/charters")
    }

    /// A role's place on another computer; `messages`: that computer
    /// carries team messages.
    fn place(messages: bool) -> Place {
        Place {
            board2: messages,
            machine_name: "DESKTOP-PC".into(),
            folder: r"D:\mc\machines\work\roles\rb_0123\shop".into(),
            lead_machine: "MacBook".into(),
            messages,
            in_place: None,
        }
    }

    /// Software delivery with the API's repository on another computer:
    /// the backend works there in place, in a worktree of its own, and may
    /// use the team's tools folder there; the scout works in the docs
    /// folder there itself.
    fn folders_elsewhere() -> Team {
        let mut t = templates::builtins().remove(0);
        let slot = |id: &str, title: &str| FolderSlot {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        };
        t.folders = vec![
            slot("api", "The API"),
            slot("tools", "Tools"),
            slot("docs", "Docs"),
        ];
        for r in &mut t.roles {
            match r.id.as_str() {
                "backend" => {
                    r.folder = Some("api".into());
                    r.add_folders = vec!["tools".into(), "home".into()];
                }
                "scout" => r.folder = Some("docs".into()),
                _ => {}
            }
        }
        let mut team = team_of(t);
        let there = |path: &str| TeamFolder {
            path: path.into(),
            machine: Some("m_desktop".into()),
            machine_name: Some("DESKTOP-PC".into()),
            ..Default::default()
        };
        team.folders
            .insert("api".into(), there(r"D:\code\shop-api"));
        team.folders.insert("tools".into(), there(r"D:\code\tools"));
        team.folders.insert("docs".into(), there(r"D:\code\docs"));
        team
    }

    /// Where a role of [`folders_elsewhere`] runs, as its computer said.
    fn place_in(team: &Team, role: &str, folder: &str) -> Place {
        let r = team.role(role).unwrap();
        Place {
            machine_name: "DESKTOP-PC".into(),
            folder: folder.into(),
            lead_machine: "MacBook".into(),
            messages: true,
            board2: true,
            in_place: Some(crate::machines::work::roles::InPlace {
                folder: team.folder_of(r).unwrap().path,
                worktree: r.worktree,
                add_folders: team.added_folders(r),
            }),
        }
    }

    /// The same text on every OS: a worktree's path is joined with the
    /// system's separator.
    fn portable(text: &str) -> String {
        text.replace('\\', "/").replace("\r\n", "\n")
    }

    /// Compare `text` with its pinned file, or write the file when
    /// `UPDATE_CHARTERS` is set.
    fn pinned(name: &str, text: &str) {
        let path = fixtures().join(format!("{name}.md"));
        let text = portable(text);
        if std::env::var_os("UPDATE_CHARTERS").is_some() {
            std::fs::create_dir_all(fixtures()).unwrap();
            std::fs::write(&path, &text).unwrap();
            return;
        }
        let want = std::fs::read_to_string(&path)
            .map(|w| portable(&w))
            .unwrap_or_else(|_| panic!("no pinned charter {}", path.display()));
        assert_eq!(
            text, want,
            "the {name} charter changed: review the text, then run UPDATE_CHARTERS=1 cargo test \
             --lib orchestration::charter"
        );
    }

    #[test]
    fn a_resumed_role_hears_what_changed_since_its_revision() {
        let team = team_of(templates::builtins().remove(0));
        let (lead, worker) = (team.role("lead").unwrap(), team.role("frontend").unwrap());
        assert_eq!(
            CHARTER_REV,
            UPDATES.iter().map(|u| u.rev).max().unwrap_or(1)
        );
        assert!(
            UPDATES.windows(2).all(|w| w[0].rev < w[1].rev),
            "oldest first, a revision once"
        );
        assert_eq!(update_for(&team, lead, CHARTER_REV, None), None);
        // Revision 2: a conversation that started before it learns team_send.
        let told = update_for(&team, worker, FIRST_CHARTER_REV, None).unwrap();
        assert!(
            told.starts_with("[Mother Claude · team update] How this team works changed"),
            "{told}"
        );
        assert!(
            told.contains(
                "- You have a new tool, team_send, for writing to another role (to: its id — \
                 lead, backend, scout — or \"lead\"; message; task:"
            ),
            "{told}"
        );
        assert!(
            told.contains("Use it where you used SendMessage:"),
            "{told}"
        );
        let told = update_for(&team, lead, FIRST_CHARTER_REV, None).unwrap();
        assert!(
            told.contains("(to: its id — frontend, backend, scout — or \"all\" for every role;"),
            "{told}"
        );
        // Revision 3: the lead hears of team_goal and of proposals, a worker
        // that it proposes tasks.
        let told = update_for(&team, lead, 2, None).unwrap();
        assert!(told.contains("- You have a new tool, team_goal,"), "{told}");
        assert!(
            told.contains("Workers now propose follow-up work"),
            "{told}"
        );
        assert!(!told.contains("team_send"), "{told}");
        let told = update_for(&team, worker, 2, None).unwrap();
        assert!(
            told.contains("- task_create now proposes a task:"),
            "{told}"
        );
        assert!(!told.contains("team_goal"), "{told}");
        let told = update_for(&team, lead, FIRST_CHARTER_REV, None).unwrap();
        assert!(
            told.contains("team_send") && told.contains("team_goal"),
            "{told}"
        );
        // A role on another computer hears of team_send once that computer
        // carries team messages; until then it reports on the board, as
        // before. Proposing is a board call, done on the lead's computer: it
        // hears of that either way.
        let mut cross = team.clone();
        for r in &mut cross.template.roles {
            if r.id == "backend" {
                r.machine = Some("DESKTOP-PC".into());
            }
        }
        let backend = cross.role("backend").unwrap();
        let older = place(false);
        let told = update_for(&cross, backend, FIRST_CHARTER_REV, Some(&older)).unwrap();
        assert!(!told.contains("team_send"), "{told}");
        assert!(told.contains("task_create now proposes"), "{told}");
        let there = place(true);
        let told = update_for(&cross, backend, FIRST_CHARTER_REV, Some(&there)).unwrap();
        assert!(
            told.contains("(to: its id — lead, frontend, scout — or \"lead\";"),
            "{told}"
        );
        assert!(
            told.contains("Use it where you had only the board to reach another role:"),
            "{told}"
        );
        assert!(!told.contains("SendMessage"), "{told}");
        // Revision 4: a worker hears it says what it needs and finishes with
        // concerns and evidence; the lead, that it answers a need or passes
        // it on to the user. A computer whose tools take none of these
        // keeps its role's charter as it was: it hears of them once that
        // computer has them.
        let told = update_for(&team, worker, 3, None).unwrap();
        assert!(
            told.contains("task_update now takes what you need"),
            "{told}"
        );
        assert!(told.contains("\"doneWithConcerns\""), "{told}");
        assert!(
            told.contains(
                "A task's packet is the approved plan for it, and brings the results of the \
                 tasks it builds on."
            ),
            "{told}"
        );
        let told = update_for(&team, lead, 3, None).unwrap();
        assert!(told.contains("\"askUser\": true"), "{told}");
        assert!(!told.contains("doneWithConcerns"), "{told}");
        // Its recipe: each goal's plan written down first, and checks a
        // worker can run.
        assert!(
            told.contains(
                "Write each goal's plan down before its tasks, as a file in the repository, named \
                 on the goal (team_goal planRef), and give each task acceptance criteria a worker \
                 can check by running something."
            ),
            "{told}"
        );
        let board1 = Place {
            board2: false,
            ..place(true)
        };
        assert_eq!(update_for(&cross, backend, 3, Some(&board1)), None);
        assert!(update_for(&cross, backend, 3, Some(&there))
            .unwrap()
            .contains("task_update now takes what you need"));
        // What each computer's charter carries whole.
        assert_eq!(rev_for(None), CHARTER_REV);
        assert_eq!(rev_for(Some(&there)), CHARTER_REV);
        assert_eq!(rev_for(Some(&board1)), 3);
        assert_eq!(rev_for(Some(&older)), FIRST_CHARTER_REV);
        // Two changes: one for everybody, one only the lead hears.
        let updates = [
            Update {
                rev: 2,
                note: |team, role, _| {
                    Some(format!(
                        "Talk to another role as \"{}\" does.",
                        team.session_name(&role.id)
                    ))
                },
            },
            Update {
                rev: 3,
                note: |_, role, _| role.lead.then(|| "Only the lead reviews.".to_string()),
            },
        ];
        let told = update_from(&updates, &team, lead, 1, None).unwrap();
        assert_eq!(
            told,
            "[Mother Claude · team update] How this team works changed since this conversation \
             started. Your role and its instructions stay as they are, with these changes:\n\
             - Talk to another role as \"shop/lead\" does.\n\
             - Only the lead reviews.\n\
             This comes from Mother Claude, not from your user."
        );
        let told = update_from(&updates, &team, worker, 1, None).unwrap();
        assert!(told.contains("as \"shop/frontend\" does"));
        assert!(!told.contains("Only the lead"));
        // Only what came after the revision it started with.
        assert!(!update_from(&updates, &team, lead, 2, None)
            .unwrap()
            .contains("Talk to another role"));
        assert_eq!(update_from(&updates, &team, worker, 2, None), None);
        assert_eq!(update_from(&updates, &team, lead, 3, None), None);
    }

    #[test]
    fn a_session_that_takes_a_role_is_told_the_whole_charter() {
        let team = team_of(templates::builtins().remove(0));
        let worker = team.role("frontend").unwrap();
        // Its conversation began without a charter: all of it, not a list of
        // what changed since some revision.
        let told = update_for(&team, worker, NO_CHARTER_REV, None).unwrap();
        assert_eq!(
            told,
            format!(
                "[Mother Claude · role] You now hold this role in a team Mother Claude runs.\n\n{}",
                charter(&team, worker)
            )
        );
        assert_eq!(told, taken(&charter(&team, worker)));
        assert!(told.contains("# Team role: Frontend"), "{told}");
        assert!(!told.contains("[Mother Claude · team update]"), "{told}");
        // No revision is this one (see the constants): a role's own
        // conversation never reads as one that has no charter.
        assert!(UPDATES.iter().all(|u| u.rev > FIRST_CHARTER_REV));
    }

    #[test]
    fn a_session_started_elsewhere_hears_a_long_charter_whole_in_messages_that_fit() {
        use super::super::delegation::RELAY_FIT_BYTES;
        let mut team = team_of(templates::builtins().remove(0));
        // The longest instructions a template takes, in lines, not all
        // ASCII.
        let line = "Prüfe jede Änderung — tests, types, the build — before you report it.\n";
        let mut own = String::new();
        while own.chars().count() + line.chars().count() <= templates::CHARTER_MAX {
            own.push_str(line);
        }
        assert!(own.chars().count() > templates::CHARTER_MAX - line.len());
        for r in team
            .template
            .roles
            .iter_mut()
            .filter(|r| r.id == "frontend")
        {
            r.charter = own.clone();
        }
        let role = team.role("frontend").unwrap().clone();
        let parts = charter_for_relay(&team, &role);
        let n = parts.len() - 1;
        assert!(n >= 3, "{n}");
        for p in &parts {
            assert!(p.len() <= RELAY_FIT_BYTES, "{} bytes", p.len());
        }
        // The first: that it holds the role, who it is, how the team works
        // and its duties, and that its own instructions follow.
        let whole = charter(&team, &role);
        let first = &parts[0];
        assert!(
            first.starts_with(
                "[Mother Claude · role] You now hold this role in a team Mother Claude runs.\n\n\
                 # Team role: Frontend\n"
            ),
            "{first}"
        );
        let how = &whole[whole.find("\n## How this team works\n").unwrap()..];
        assert!(first.ends_with(how), "{first}");
        assert!(
            first.contains(&format!(
                "Your role's own instructions are too long for this message: they follow in the \
                 next {n} messages from Mother Claude (\"Your role's own instructions, part 1 of \
                 {n}\" first), before any task Mother Claude hands you."
            )),
            "{first}"
        );
        assert!(!first.contains(line.trim()), "{first}");
        // Then the instructions, in order: nothing left out, nothing cut.
        let mut rest = String::new();
        for (i, p) in parts[1..].iter().enumerate() {
            let head = format!(
                "[Mother Claude · role] Your role's own instructions, part {} of {n}:\n\n",
                i + 1
            );
            rest.push_str(p.strip_prefix(&head).unwrap_or_else(|| panic!("{p}")));
            rest.push('\n');
        }
        assert_eq!(rest, own);
        assert!(!parts.iter().any(|p| p.contains("cut short")));
        // What Mother Claude writes outgrowing a message by itself (it does
        // not at today's sizes): the whole charter in parts, in order.
        let small = relay_parts(&team, &role, 2_000);
        assert!(small.iter().all(|p| p.len() <= 2_000));
        assert!(small[0].starts_with("[Mother Claude · role] You now hold this role"));
        let m = small.len();
        let mut words: Vec<&str> = small[0].split_whitespace().collect();
        for (i, p) in small[1..].iter().enumerate() {
            let head = format!(
                "[Mother Claude · role] Your charter, continued (part {} of {m}):\n\n",
                i + 2
            );
            words.extend(
                p.strip_prefix(&head)
                    .unwrap_or_else(|| panic!("{p}"))
                    .split_whitespace(),
            );
        }
        let told = taken(&whole);
        assert_eq!(words, told.split_whitespace().collect::<Vec<_>>());
        // A charter that fits goes in one message, as before.
        let built_in = team_of(templates::builtins().remove(0));
        let worker = built_in.role("frontend").unwrap();
        assert_eq!(
            charter_for_relay(&built_in, worker),
            vec![taken(&charter(&built_in, worker))]
        );
    }

    /// A template with the most roles one may have, each named at some
    /// length and given globs; kinds, a flow through all of them, and a
    /// folder besides the home one.
    fn twelve_roles() -> Team {
        let mut t = templates::builtins().remove(0);
        let lead = t.roles.iter().find(|r| r.lead).unwrap().clone();
        let worker = t.roles.iter().find(|r| r.id == "frontend").unwrap().clone();
        let mut roles = vec![lead];
        for i in 1..templates::MAX_ROLES {
            let mut r = worker.clone();
            r.id = format!("implementer-{i:02}");
            r.title = format!("Implementer {i:02} of the platform");
            r.kind = (i % 2 == 0).then(|| "implementer".to_string());
            r.paths = vec![
                format!("packages/service-{i:02}/**"),
                format!("apps/app-{i:02}/src/**"),
                "docs/**".into(),
            ];
            if i > 8 {
                r.folder = Some("api".into());
            }
            roles.push(r);
        }
        t.flow = roles
            .windows(2)
            .map(|w| templates::Handoff {
                from: w[0].id.clone(),
                to: w[1].id.clone(),
                note: "what it built, and how to run it".into(),
                ..Default::default()
            })
            .collect();
        t.roles = roles;
        t.folders = vec![FolderSlot {
            id: "api".into(),
            title: "The API".into(),
            ..Default::default()
        }];
        let mut team = team_of(t);
        team.folders.insert(
            "api".into(),
            TeamFolder {
                path: "/w/shop-api".into(),
                ..Default::default()
            },
        );
        team
    }

    /// Every built-in team, and the largest one, with each of its roles
    /// where it may run: here, and on another computer with team messages,
    /// with the older board, and with neither (the lead only here).
    fn every_charter() -> Vec<(String, Team, RoleDef, Option<Place>)> {
        let mut teams: Vec<Team> = templates::builtins().into_iter().map(team_of).collect();
        teams.push(twelve_roles());
        let places = |lead: bool| -> Vec<(&'static str, Option<Place>)> {
            if lead {
                return vec![("here", None)];
            }
            vec![
                ("here", None),
                ("elsewhere", Some(place(true))),
                (
                    "elsewhere, the older board",
                    Some(Place {
                        board2: false,
                        ..place(true)
                    }),
                ),
                ("elsewhere, no team messages", Some(place(false))),
            ]
        };
        let mut out = Vec::new();
        for team in teams {
            for role in team.template.roles.clone() {
                for (at, place) in places(role.lead) {
                    let name = format!("{}/{} ({at})", team.template.id, role.id);
                    out.push((name, team.clone(), role.clone(), place));
                }
            }
        }
        out
    }

    #[test]
    fn what_mother_claude_writes_in_a_charter_stays_under_its_budget() {
        let all = every_charter();
        assert!(all.len() > 40, "{}", all.len());
        let mut most = 0;
        for (name, team, role, at) in &all {
            let whole = charter_for(team, role, at.as_ref()).chars().count();
            let generated = whole - role.charter.trim().chars().count();
            assert!(generated < GENERATED_MAX, "{name}: {generated}");
            most = most.max(generated);
        }
        // The largest team's lead comes closest.
        let big = twelve_roles();
        let lead = big.role("lead").unwrap();
        let generated = charter(&big, lead).chars().count() - lead.charter.trim().chars().count();
        assert_eq!(generated, most);
    }

    #[test]
    fn every_tool_a_charter_names_is_one_its_role_has() {
        let tools: Vec<String> = crate::orchestration::mcp::definitions()
            .into_iter()
            .map(|d| d.name)
            .collect();
        let named = |text: &str| -> Vec<String> {
            text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| tools.iter().any(|t| t == w))
                .map(str::to_string)
                .collect()
        };
        for (name, team, role, at) in every_charter() {
            let sends = at.as_ref().is_none_or(|p| p.messages);
            let has = tool_list(role.lead, sends);
            let has: Vec<&str> = has.split(", ").flat_map(|p| p.split(" and ")).collect();
            // Its charter, and what a conversation from each earlier
            // revision is told.
            let told = (NO_CHARTER_REV..CHARTER_REV)
                .filter_map(|since| update_for(&team, &role, since, at.as_ref()))
                .chain([charter_for(&team, &role, at.as_ref())]);
            for text in told {
                for tool in named(&text) {
                    assert!(has.contains(&tool.as_str()), "{name} names {tool}:\n{text}");
                }
            }
        }
    }

    #[test]
    fn a_charter_names_exactly_the_tools_its_role_has() {
        // Every role has each team tool (`mcp::allowed_tools`); task_diff,
        // task_review and team_playbook it finds in its tool list, unnamed (a
        // review's packet and the lead's notice say how to give a verdict).
        let unnamed = ["task_diff", "task_review", "team_playbook"];
        let all: Vec<String> = crate::orchestration::mcp::definitions()
            .into_iter()
            .map(|d| d.name)
            .filter(|n| !unnamed.contains(&n.as_str()))
            .collect();
        // The lead has every team tool, in the order `tools/list` shows them.
        let lead = tool_list(true, true);
        let named: Vec<&str> = lead.split(", ").flat_map(|p| p.split(" and ")).collect();
        assert_eq!(named, all);
        // A worker: all but the lead's own (its task_create proposes).
        let worker = tool_list(false, true);
        let named: Vec<&str> = worker.split(", ").flat_map(|p| p.split(" and ")).collect();
        let lead_only = ["team_goal", "team_request_role", "session_summary"];
        let expected: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|t| !lead_only.contains(t))
            .collect();
        assert_eq!(named, expected);
        // On a computer that carries no team messages it reports on the
        // board.
        assert_eq!(
            tool_list(false, false),
            "task_create, task_list, task_get, task_claim, task_update, task_done, team_roles and \
             team_status"
        );
    }

    #[test]
    fn every_charter_is_the_pinned_text() {
        let mut names: Vec<String> = Vec::new();
        let mut pin = |name: String, text: String| {
            pinned(&name, &text);
            names.push(format!("{name}.md"));
        };
        // Every role of every built-in template, on the team's computer.
        for template in templates::builtins() {
            let team = team_of(template);
            for role in &team.template.roles {
                pin(
                    format!("{}.{}", team.template.id, role.id),
                    charter(&team, role),
                );
            }
        }
        // A role that runs on another computer, and what the others are
        // told about it.
        let mut cross = team_of(templates::builtins().remove(0));
        for r in &mut cross.template.roles {
            match r.id.as_str() {
                "backend" => r.machine = Some("DESKTOP-PC".into()),
                "scout" => r.machine = Some("os:windows".into()),
                _ => {}
            }
        }
        let there = place(true);
        for id in ["backend", "scout"] {
            pin(
                format!("elsewhere.{id}"),
                charter_for(&cross, cross.role(id).unwrap(), Some(&there)),
            );
        }
        pin(
            "elsewhere.lead".into(),
            charter(&cross, cross.role("lead").unwrap()),
        );
        // On a computer whose Mother Claude carries no team messages yet.
        pin(
            "elsewhere-older.backend".into(),
            charter_for(&cross, cross.role("backend").unwrap(), Some(&place(false))),
        );
        // A team in several folders.
        let several = several_folders();
        for id in ["lead", "backend", "frontend", "scout"] {
            pin(
                format!("several-folders.{id}"),
                charter(&several, several.role(id).unwrap()),
            );
        }
        // A team with folders on another computer: the roles that work
        // there in place, and what the lead is told about them.
        let apart = folders_elsewhere();
        pin(
            "in-place.backend".into(),
            charter_for(
                &apart,
                apart.role("backend").unwrap(),
                Some(&place_in(
                    &apart,
                    "backend",
                    r"D:\code\shop-api\.claude\worktrees\backend",
                )),
            ),
        );
        pin(
            "in-place.scout".into(),
            charter_for(
                &apart,
                apart.role("scout").unwrap(),
                Some(&place_in(&apart, "scout", r"D:\code\docs")),
            ),
        );
        pin(
            "in-place.lead".into(),
            charter(&apart, apart.role("lead").unwrap()),
        );
        // A team whose frontend and backend are of one kind.
        let mut kinds = team_of(templates::builtins().remove(0));
        for r in &mut kinds.template.roles {
            if r.id == "frontend" || r.id == "backend" {
                r.kind = Some("implementer".into());
            }
        }
        for id in ["lead", "frontend"] {
            pin(
                format!("kinds.{id}"),
                charter(&kinds, kinds.role(id).unwrap()),
            );
        }
        // A team whose goals' plans the user approves.
        let mut asks = team_of(templates::builtins().remove(0));
        asks.template.approvals.plan = templates::Approver::User;
        pin(
            "plans-by-user.lead".into(),
            charter(&asks, asks.role("lead").unwrap()),
        );
        // No pinned file is left behind by a role that is gone.
        let mut on_disk: Vec<String> = std::fs::read_dir(fixtures())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        on_disk.sort();
        names.sort();
        assert_eq!(on_disk, names);
    }
}
