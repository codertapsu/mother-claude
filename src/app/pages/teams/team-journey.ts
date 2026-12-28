import { taskClassLabel } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { LinkPlans } from '../../core/team-links';
import {
  Approver,
  DEFAULT_MAX_ROUNDS,
  Integration,
  ReviewStage,
  RoleDef,
  TeamTemplate,
  byChatGpt,
  checksOf,
  finalReviewWords,
  finishWords,
  machineWords,
  prefersChatGpt,
  runsGateUnasked,
} from '../../core/teams';
import { IconName } from '../../shared/icon.component';
import {
  drawnFlow,
  folderTitleOf,
  leadOf,
  reviewersOf,
  rolesOf,
  stageWho,
  stagesOf,
  titleOf,
} from './template-graph';
import { sharedOf, teamsOf } from './template-teams';

/**
 * How a team made from a template works, step by step, for *How it works*
 * (docs/TEAMS.md "How a team works"): the stations a goal and its tasks go
 * through — the brief, the plan and its approval, the work, the gate, the
 * review, the merge, the final review and the finish — each with who acts,
 * and the beats an animation steps through, the send-backs among them. A
 * template that leads other teams has a lane for their work; a team started
 * for another gets its goals from there and hands its work over. It reads
 * the template (and that link) only, as the server runs it: the charters
 * say the same (`charter::review_step`, `finish_step`, `teams`).
 */

/** A station a goal's work passes. */
export type JourneyStep =
  'brief' | 'plan' | 'approve' | 'work' | 'gate' | 'review' | 'integrate' | 'final' | 'finish';

/** Who acts at a station: you, the lead, the team's roles, Mother Claude. */
export type JourneyActor = 'you' | 'lead' | 'roles' | 'mc';

/** The work's lanes: a role, or the roles of one kind, who share its
 * tasks; or another team, which does a part of it. */
export interface JourneyLane {
  /** A role's id, `kind:<kind>`, `team:<id>` or `teams`. */
  id: string;
  title: string;
  /** Who takes a task in it, for a sentence: "Fixer 1 or Fixer 2". */
  name: string;
  /** Its roles' ids. */
  roles: string[];
  /** How it works: its model, its worktree, its computer, its folder. */
  detail: string;
  /** It changes no files. */
  readOnly: boolean;
  /** Another team's: a part of the work it does on its own board. */
  team?: boolean;
}

export interface JourneyStage {
  who: string;
  focus: string;
  /** The goals it is for, when not every one. */
  only?: string;
}

export interface JourneyStation {
  id: JourneyStep;
  title: string;
  /** Who acts, in words: "You", the lead's title, "Mother Claude". */
  who: string;
  actor: JourneyActor;
  icon: IconName;
  text: string;
  /** What sends the work back from here. */
  back?: string;
  lanes?: JourneyLane[];
  /** Where finished work goes next: "Researcher → Copywriter". */
  handoffs?: string[];
  stages?: JourneyStage[];
}

/** `back`: the work goes back; `done`: the goal is closed. */
export type BeatTone = 'go' | 'back' | 'done';

/** One moment of the animation: where the work is, what happens. */
export interface JourneyBeat {
  station: JourneyStep;
  /** The work's lanes busy at this moment. */
  lanes?: string[];
  tone: BeatTone;
  caption: string;
}

export interface Journey {
  stations: JourneyStation[];
  beats: JourneyBeat[];
}

/** The team a team is started for (docs/TEAMS.md "Teams that work for a
 * team"): its goals come from there. */
export interface JourneyLeader {
  label: string;
  /** Who approves the plans of those goals: that team's lead, or you. */
  plans: LinkPlans;
  /** It works in a copy of that team's project, whose work is handed over;
   * else in a repository of its own, where it finishes it itself. */
  copy: boolean;
}

/** Who approves a goal's plan and its finish, when the start sheet chose
 * (else the template's, else the lead), and the team it is started for. */
export interface JourneyChoice {
  plan?: Approver;
  finish?: Approver;
  leader?: JourneyLeader | null;
}

const str = (v: unknown) => (typeof v === 'string' ? v.trim() : '');

/** The roles the review stages name, other than the lead: they review,
 * and do not take a lane of the work unless the flow hands them work. */
function stageReviewers(t: TeamTemplate): Set<string> {
  const lead = leadOf(t)?.id;
  const out = new Set<string>();
  for (const s of stagesOf(t)) {
    for (const id of reviewersOf(t, s.by)) if (id !== lead) out.add(id);
  }
  return out;
}

/** "sonnet · its own worktree · on any Windows computer". */
function laneDetail(t: TeamTemplate, roles: RoleDef[]): string {
  const r = roles[0];
  const parts: string[] = [];
  const model = str(r.model);
  if (byChatGpt(r)) parts.push('ChatGPT');
  if (prefersChatGpt(r)) parts.push(tr('ChatGPT, else Claude'));
  else if (model) parts.push(model);
  if (roles.length > 1)
    parts.push(tr('{n} roles of one kind: the first free one takes a task', { n: roles.length }));
  if (r.readOnly) parts.push(tr('changes nothing'));
  else if (r.worktree)
    parts.push(roles.length > 1 ? tr('each in its own worktree') : tr('its own worktree'));
  const where = machineWords(str(r.machine));
  if (where) parts.push(tr('on {computer}', { computer: where }));
  const folder = str(r.folder);
  if (folder) parts.push(tr('folder: {folder}', { folder: folderTitleOf(t, folder) }));
  return parts.join(' · ');
}

/** The work's lanes, in the template's order: a role each, the roles of a
 * kind together; never the lead, nor a role that only reviews at a stage. */
export function journeyLanes(t: TeamTemplate): JourneyLane[] {
  const reviewers = stageReviewers(t);
  const inFlow = new Set(drawnFlow(t).flatMap((h) => [h.from, h.to]));
  const lanes: JourneyLane[] = [];
  const byKind = new Map<string, RoleDef[]>();
  const order: (RoleDef | string)[] = [];
  for (const r of rolesOf(t)) {
    if (r.lead === true || (reviewers.has(r.id) && !inFlow.has(r.id))) continue;
    const kind = str(r.kind);
    if (!kind) {
      order.push(r);
      continue;
    }
    if (!byKind.has(kind)) {
      byKind.set(kind, []);
      order.push(kind);
    }
    byKind.get(kind)?.push(r);
  }
  for (const o of order) {
    const roles = typeof o === 'string' ? (byKind.get(o) ?? []) : [o];
    if (!roles.length) continue;
    const id = typeof o === 'string' ? `kind:${o}` : o.id;
    const titles = roles.map((r) => titleOf(t, r.id));
    lanes.push({
      id,
      title: titles.join(' · '),
      name:
        titles.length > 1
          ? tr('{some} or {last}', {
              some: titles.slice(0, -1).join(', '),
              last: titles[titles.length - 1],
            })
          : titles[0],
      roles: roles.map((r) => r.id),
      detail: laneDetail(t, roles),
      readOnly: roles.every((r) => r.readOnly === true),
    });
  }
  return lanes;
}

/** The other teams a template leads, each a lane of the work: the ones it
 * names, else one for whichever its lead asks for, when it says what they
 * share. */
export function teamLanes(t: TeamTemplate): JourneyLane[] {
  const lane = (id: string, title: string, detail: string): JourneyLane => ({
    id,
    title,
    name: title,
    roles: [],
    detail,
    readOnly: false,
    team: true,
  });
  const named = teamsOf(t);
  if (named.length) {
    return named.map((s, n) => {
      const mount = str(s.mount);
      const owns = (Array.isArray(s.owns) ? s.owns : []).map(str).filter(Boolean);
      const where = mount
        ? tr('{folder}, a repository of its own', { folder: mount })
        : owns.slice(0, 3).join(', ') + (owns.length > 3 ? ', …' : '');
      return lane(
        `team:${str(s.id) || n}`,
        str(s.title) || str(s.id),
        [tr('a team of its own'), where].filter(Boolean).join(' · '),
      );
    });
  }
  if (!sharedOf(t).length) return [];
  return [
    lane(
      'teams',
      tr('Other teams'),
      tr('each with a lead and a board of its own: the lead asks you for them, you start them'),
    ),
  ];
}

/** The lanes the work passes first: along the flow from where it starts
 * (each lane once), else the lanes at once. */
function workPath(t: TeamTemplate, lanes: JourneyLane[]): { path: string[]; chained: boolean } {
  const laneOf = new Map<string, string>();
  for (const l of lanes) for (const r of l.roles) laneOf.set(r, l.id);
  const edges: [string, string][] = [];
  for (const h of drawnFlow(t)) {
    const a = laneOf.get(h.from);
    const b = laneOf.get(h.to);
    if (a && b && a !== b && !edges.some(([x, y]) => x === a && y === b)) edges.push([a, b]);
  }
  if (!edges.length) return { path: lanes.slice(0, 3).map((l) => l.id), chained: false };
  const into = new Set(edges.map(([, b]) => b));
  const start =
    lanes.find((l) => !into.has(l.id) && edges.some(([a]) => a === l.id))?.id ?? edges[0][0];
  const path = [start];
  for (;;) {
    const at = path[path.length - 1];
    const next = edges.find(([a, b]) => a === at && !path.includes(b));
    if (!next) break;
    path.push(next[1]);
  }
  return { path, chained: true };
}

/** Whether the lead merges each task's work: some worker writes in a
 * worktree of its own or on another computer (`charter::merges`). */
function leadMerges(t: TeamTemplate): boolean {
  const lead = leadOf(t);
  if (!lead || lead.readOnly) return false;
  return rolesOf(t).some(
    (r) => r.lead !== true && !r.readOnly && (r.worktree === true || !!str(r.machine)),
  );
}

/** Where the repository of the team in lane `id` belongs in the whole. */
function mountOf(t: TeamTemplate, id: string): string {
  return str(teamsOf(t).find((s) => `team:${str(s.id)}` === id)?.mount);
}

/** The template's integration, whatever its JSON holds. */
function integrationOf(t: TeamTemplate): Integration {
  return t.integration && typeof t.integration === 'object' ? t.integration : {};
}

/** The checks on each task, or on a goal's whole change, by what they are
 * called and where they run: "The tests on Windows (any Windows
 * computer)". */
function checksText(i: Integration, whole: boolean): string {
  return checksOf(i)
    .filter((c) => (c.whole === true) === whole && !!str(c.cmd))
    .map((c) => {
      const name = str(c.title) || str(c.cmd);
      const where = machineWords(str(c.machine));
      return where ? tr('{check} ({computer})', { check: name, computer: where }) : name;
    })
    .join('; ');
}

/** Which goals a stage of the final review alone is for: the ones with work
 * of its classes; empty for every goal. */
function onlyFor(s: ReviewStage): string {
  const classes = Array.isArray(s.classes) ? s.classes : [];
  if (!classes.length) return '';
  return tr('Only for a goal with such work: {classes}.', {
    classes: classes.map((c) => taskClassLabel(str(c))).join(', '),
  });
}

/** How a team made from `t` works, and the beats that animate it. */
export function teamJourney(t: TeamTemplate, choice: JourneyChoice = {}): Journey {
  // Started for another team, its goals come from there: that team's lead
  // answers for them, and nobody asks for your last verdict, unless the
  // link leaves them to you.
  const leader = choice.leader ?? null;
  const theirs = leader?.plans === 'lead';
  const plan: Approver = leader ? 'user' : (choice.plan ?? t.approvals?.plan ?? 'lead');
  const finish: Approver = theirs ? 'lead' : (choice.finish ?? t.approvals?.finish ?? 'lead');
  const leading = leader ? tr('The lead of {team}', { team: leader.label }) : '';
  const i = integrationOf(t);
  const lead = leadOf(t);
  const leadTitle = lead ? titleOf(t, lead.id) : tr('The lead');
  const you = tr('You');
  const gate = str(i.gate);
  const auto = runsGateUnasked(t);
  // The checks besides the gate, on each task and on the whole change.
  const taskChecks = auto ? checksText(i, false) : '';
  const wholeChecks = auto ? checksText(i, true) : '';
  const branch = str(i.branch);
  const merges = leadMerges(t);
  // A stage for the final review alone takes no task.
  const everyStage = stagesOf(t).filter((s) => !!str(s.by));
  const stages = everyStage.filter((s) => s.finalOnly !== true);
  const leadReviews = !stages.length && i.review !== false;
  const max = t.review?.maxRounds;
  const rounds = typeof max === 'number' && max > 0 ? max : DEFAULT_MAX_ROUNDS;
  const own = journeyLanes(t);
  const { path, chained } = workPath(t, own);
  // (A team that works for another leads none.)
  const teams = leader ? [] : teamLanes(t);
  const lanes = [...own, ...teams];
  const laneOf = (id: string) => lanes.find((l) => l.id === id);
  const laneTitle = (id: string) => laneOf(id)?.name ?? id;
  // The lane a send-back returns to: the last one on the path that writes,
  // or the team that did it.
  const doer =
    teams[teams.length - 1]?.id ??
    [...path].reverse().find((id) => !laneOf(id)?.readOnly) ??
    path[0];

  const stations: JourneyStation[] = [];
  const beats: JourneyBeat[] = [];

  if (leader) {
    stations.push({
      id: 'brief',
      title: tr('Its part'),
      who: leading,
      actor: 'lead',
      icon: 'send',
      text: tr(
        'The lead of the {team} team gives this one its part of the application and says what is true once it is done. It becomes a goal here.',
        { team: leader.label },
      ),
    });
    beats.push({
      station: 'brief',
      tone: 'go',
      caption: tr('The {team} team gives it a part of the application.', { team: leader.label }),
    });
  } else {
    stations.push({
      id: 'brief',
      title: tr('Brief'),
      who: you,
      actor: 'you',
      icon: 'send',
      text: t.folders?.length
        ? tr(
            'You choose its folders, on this computer or a paired one, and give the team a brief: what you want and what done looks like. The brief becomes its first goal.',
          )
        : tr(
            'You choose a folder, or a new project, and give the team a brief: what you want and what done looks like. The brief becomes its first goal.',
          ),
    });
    beats.push({
      station: 'brief',
      tone: 'go',
      caption: tr('You give the team a brief: it becomes the team’s first goal.'),
    });
  }

  stations.push({
    id: 'plan',
    title: tr('Plan'),
    who: leadTitle,
    actor: 'lead',
    icon: 'list',
    text: theirs
      ? tr(
          'The lead writes the plan as a file and splits it into tasks on the board: who does each, what it waits for, and how it is checked.',
        )
      : tr(
          'The lead agrees the approach with you, writes the plan as a file and splits it into tasks on the board: who does each, what it waits for, and how it is checked.',
        ),
  });
  beats.push({
    station: 'plan',
    tone: 'go',
    caption: tr('The lead writes the plan and its tasks.'),
  });

  if (leader && theirs) {
    const team = leader.label;
    stations.push({
      id: 'approve',
      title: tr('Plan approval'),
      who: leading,
      actor: 'lead',
      icon: 'check',
      text: tr(
        'The lead of the {team} team approves the plan and answers its questions, or passes them on to you. Its tasks wait until then.',
        { team },
      ),
    });
    beats.push({
      station: 'approve',
      tone: 'go',
      caption: tr('The lead of the {team} team approves the plan.', { team }),
    });
  } else {
    stations.push(
      plan === 'user'
        ? {
            id: 'approve',
            title: tr('Plan approval'),
            who: you,
            actor: 'you',
            icon: 'check',
            text: tr(
              'You approve the plan, here or on your phone, or send it back with a note. Its tasks wait until you do.',
            ),
          }
        : {
            id: 'approve',
            title: tr('Plan approval'),
            who: leadTitle,
            actor: 'lead',
            icon: 'check',
            text: tr('The lead approves its own plan, and the work starts at once.'),
          },
    );
    beats.push({
      station: 'approve',
      tone: 'go',
      caption: plan === 'user' ? tr('You approve the plan.') : tr('The lead approves its plan.'),
    });
  }

  stations.push({
    id: 'work',
    title: tr('Work'),
    who: lanes.length ? tr('The roles') : leadTitle,
    actor: lanes.length ? 'roles' : 'lead',
    icon: 'workflow',
    text: [
      tr(
        'Mother Claude starts a role when one of its tasks can begin, as your limits allow, and stops it once it is idle. A worker reports what it did, with evidence, and proposes follow-up work instead of doing it.',
      ),
      ...(teams.length
        ? [
            tr(
              'A part for another team becomes a goal there: its lead plans it, this team’s lead approves the plan, and the finished work comes back here.',
            ),
          ]
        : []),
    ].join(' '),
    lanes,
    handoffs: drawnFlow(t).map((h) => {
      const step = `${titleOf(t, h.from)} → ${titleOf(t, h.to)}`;
      const note = str(h.note);
      return note ? `${step}: ${note}` : step;
    }),
  });
  if (!lanes.length) {
    beats.push({ station: 'work', tone: 'go', caption: tr('The lead does the work itself.') });
  } else if (teams.length) {
    if (path.length) {
      beats.push({
        station: 'work',
        lanes: path,
        tone: 'go',
        caption: sharedOf(t).length
          ? tr('First what the teams share: {role} writes it, and the lead merges it.', {
              role: laneTitle(path[0]),
            })
          : tr('{role} takes the first task.', { role: laneTitle(path[0]) }),
      });
    }
    beats.push({
      station: 'work',
      lanes: teams.map((l) => l.id),
      tone: 'go',
      caption: tr('Each team gets its part, and plans, builds and reviews it on its own board.'),
    });
    beats.push({
      station: 'work',
      lanes: [doer],
      tone: 'go',
      caption: tr('A team hands its work over: from here it goes on as any finished task.'),
    });
  } else if (chained) {
    beats.push({
      station: 'work',
      lanes: [path[0]],
      tone: 'go',
      caption: tr('{role} takes the first task.', { role: laneTitle(path[0]) }),
    });
    for (let k = 1; k < path.length; k++) {
      beats.push({
        station: 'work',
        lanes: [path[k]],
        tone: 'go',
        caption: laneOf(path[k])?.readOnly
          ? tr('{to} checks what {from} finished.', {
              to: laneTitle(path[k]),
              from: laneTitle(path[k - 1]),
            })
          : tr('{to} builds on what {from} finished.', {
              to: laneTitle(path[k]),
              from: laneTitle(path[k - 1]),
            }),
      });
    }
  } else {
    beats.push({
      station: 'work',
      lanes: path,
      tone: 'go',
      caption:
        path.length > 1
          ? tr('The roles work at the same time, each on its own task.')
          : tr('{role} takes the first task.', { role: laneTitle(path[0]) }),
    });
  }
  const sentBack = (caption: string): JourneyBeat => ({
    station: 'work',
    lanes: doer ? [doer] : undefined,
    tone: 'back',
    caption,
  });
  const doerTitle = doer ? laneTitle(doer) : leadTitle;
  // What the one the work goes back to does with it, in words.
  const goesBack = teams.length
    ? tr('The work goes back to that team, with the output.')
    : tr('The task goes back to {role}, with the output.', { role: doerTitle });
  const passes = teams.length
    ? tr('That team fixes it, and {command} passes.', { command: gate })
    : tr('{role} fixes it, and {command} passes.', { role: doerTitle, command: gate });
  const fixes = teams.length
    ? tr('That team fixes what the findings name.')
    : tr('{role} fixes what the findings name.', { role: doerTitle });
  // Work that comes from elsewhere is checked too: another computer's once
  // a check names one, another team's always.
  const away =
    checksOf(i).some((c) => !!str(c.machine)) &&
    rolesOf(t).some((r) => r.lead !== true && !r.readOnly && !!str(r.machine));

  if (gate && auto) {
    stations.push({
      id: 'gate',
      title: tr('Gate'),
      who: tr('Mother Claude'),
      actor: 'mc',
      icon: 'terminal',
      text: [
        tr(
          'Mother Claude runs {command} in the worker’s own worktree as soon as it reports a task done. A pass is the evidence that counts.',
          { command: gate },
        ),
        ...(taskChecks ? [tr('Then its checks: {checks}.', { checks: taskChecks })] : []),
        ...(away
          ? [
              tr(
                'Work that comes from another computer is checked the same way, in a folder of its own.',
              ),
            ]
          : []),
        ...(teams.length
          ? [tr('What another team hands over is checked the same way, in a folder of its own.')]
          : []),
      ].join(' '),
      back: tr('A failure goes straight back to the worker, with the output.'),
    });
    beats.push({
      station: 'gate',
      tone: 'back',
      caption: tr('Mother Claude runs {command}, and it fails.', { command: gate }),
    });
    beats.push(sentBack(goesBack));
    beats.push({ station: 'gate', tone: 'go', caption: passes });
  }

  const backText = tr(
    'Sent back, a task returns to its role with the findings. After {n} rounds a new session takes it over; after that the lead rules.',
    { n: rounds },
  );
  if (stages.length) {
    const first = stages[0];
    const firstBy = str(first.by);
    stations.push({
      id: 'review',
      title: tr('Review'),
      who: stages.map((s) => stageWho(t, s.by)).join(' → '),
      actor: firstBy === 'user' ? 'you' : firstBy === 'lead' ? 'lead' : 'roles',
      icon: 'shield',
      text: tr(
        'Each finished task goes through the team’s review stages, in order. A reviewer reads the change itself, not only the report, and never reviews its own work.',
      ),
      back: backText,
      stages: stages.map((s) => ({ who: stageWho(t, s.by), focus: str(s.focus) })),
    });
    const who = (by: string) =>
      by === 'user' ? tr('You approve it.') : tr('{who} approves it.', { who: stageWho(t, by) });
    beats.push({
      station: 'review',
      tone: 'back',
      caption:
        firstBy === 'user'
          ? tr('You read the change and send it back with findings.')
          : tr('{who} reads the change and sends it back with findings.', {
              who: stageWho(t, firstBy),
            }),
    });
    beats.push(sentBack(fixes));
    if (gate && auto) {
      beats.push({
        station: 'gate',
        tone: 'go',
        caption: tr('{command} passes again.', { command: gate }),
      });
    }
    for (const s of stages) beats.push({ station: 'review', tone: 'go', caption: who(str(s.by)) });
  } else if (leadReviews) {
    stations.push({
      id: 'review',
      title: tr('Review'),
      who: leadTitle,
      actor: 'lead',
      icon: 'shield',
      text: tr(
        'The lead reads each finished task’s change, not only its report, and accepts it or sends it back with findings.',
      ),
      back: backText,
    });
    beats.push({
      station: 'review',
      tone: 'back',
      caption: tr('The lead reads the change and sends it back with findings.'),
    });
    beats.push(sentBack(fixes));
    if (gate && auto) {
      beats.push({
        station: 'gate',
        tone: 'go',
        caption: tr('{command} passes again.', { command: gate }),
      });
    }
    beats.push({ station: 'review', tone: 'go', caption: tr('The lead accepts it.') });
  }

  // What the lead does with each task's work once it is done.
  const into = branch || tr('the team’s branch');
  const leadGate = gate && !auto;
  if (leadGate || merges) {
    const does =
      leadGate && merges
        ? tr('Once a task is done, the lead runs {command} on it and merges it into {branch}.', {
            command: gate,
            branch: into,
          })
        : leadGate
          ? tr('Once a task is done, the lead runs {command} on it.', { command: gate })
          : tr('Once a task is done, the lead merges it into {branch}.', { branch: into });
    const text = merges ? `${does} ${tr('What builds on it starts from there.')}` : does;
    stations.push({
      id: 'integrate',
      title: leadGate ? tr('Gate and merge') : tr('Merge'),
      who: leadTitle,
      actor: 'lead',
      icon: 'branch',
      text,
    });
    beats.push({ station: 'integrate', tone: 'go', caption: text });
  }

  // Who reviews the whole change: the stages, else the lead when the team
  // reviews, then you when you give the final verdict.
  const finalWho = everyStage.length
    ? everyStage.map((s) => stageWho(t, s.by))
    : i.review !== false
      ? [leadTitle]
      : [];
  if (finish === 'user' && finalWho[finalWho.length - 1] !== you) finalWho.push(you);
  // In a repository of its own that team's lead reads it there, last.
  if (leader && !leader.copy) finalWho.push(leading);
  const tries = everyStage.filter((s) => s.finalOnly === true);
  const checks = teams.some((l) => l.id.startsWith('team:') && !!mountOf(t, l.id))
    ? tr('Mother Claude first puts the repositories together, then checks the whole: {checks}.', {
        checks: wholeChecks,
      })
    : tr('Mother Claude first checks the whole change: {checks}.', { checks: wholeChecks });
  stations.push({
    id: 'final',
    title: tr('Final review'),
    who: finalWho.join(' → ') || leadTitle,
    actor: finish === 'user' ? 'you' : 'lead',
    icon: 'diff',
    text: wholeChecks ? `${checks} ${finalReviewWords(t, finish)}` : finalReviewWords(t, finish),
    // Who takes part only here, and what for.
    stages: tries.map((s) => ({ who: stageWho(t, s.by), focus: str(s.focus), only: onlyFor(s) })),
    back: tr('Changes asked for become fix tasks that the lead writes.'),
  });
  beats.push({
    station: 'final',
    tone: 'go',
    caption:
      finish === 'user'
        ? tr('Once every task is done, the whole change is reviewed, and you approve it.')
        : tr('Once every task is done, the whole change is reviewed.'),
  });

  if (leader?.copy) {
    const team = leader.label;
    stations.push({
      id: 'finish',
      title: tr('Hand-over'),
      who: tr('Mother Claude'),
      actor: 'mc',
      icon: 'check',
      text: tr(
        'The lead closes the goal with its report, and Mother Claude brings the approved work to the {team} team, which reviews and merges it. What that team asks for opens the goal again.',
        { team },
      ),
    });
    beats.push({
      station: 'finish',
      tone: 'done',
      caption: tr('The work is handed over to the {team} team.', { team }),
    });
    return { stations, beats };
  }
  const step = i.finish ?? 'keep';
  const kept =
    step === 'keep' && !branch ? tr('The work stays in the team’s folders.') : finishWords(i);
  stations.push({
    id: 'finish',
    title: tr('Finish'),
    who: leadTitle,
    actor: 'lead',
    icon: 'check',
    text: `${kept} ${tr('Then the lead closes the goal with a report of what came of it, its rulings listed.')}`,
  });
  const target = str(i.target) || tr('its target branch');
  beats.push({
    station: 'finish',
    tone: 'done',
    caption:
      step === 'merge'
        ? tr('The lead merges into {target} and closes the goal with its report.', { target })
        : step === 'pr'
          ? tr('The lead opens a pull request and closes the goal with its report.')
          : tr('The lead closes the goal with its report.'),
  });

  return { stations, beats };
}
