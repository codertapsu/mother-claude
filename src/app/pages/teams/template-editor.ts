import { Injectable, computed, signal } from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { PeerMachine } from '../../core/machines';
import {
  MAX_ROLES,
  MERGE_NODE,
  NodePosition,
  REVIEW_NODE,
  RoleDef,
  TeamTemplate,
  TemplateIssue,
  TemplateReport,
  byChatGpt,
  parseTemplate,
  templateJson,
} from '../../core/teams';
import type { RoleChosen } from '../../core/role-models';
import {
  IssueTarget,
  RoleChoice,
  Selection,
  boxOf,
  canRemove,
  connect,
  disconnect,
  duplicateRole,
  freeSpot,
  giveRole,
  hasHandoff,
  hasRoutine,
  issueTarget,
  leadOf,
  localIssues,
  makeLead,
  newRole,
  newRoleId,
  renameRole,
  resolvedLayout,
  roleIdProblem,
  roleOf,
  rolesOf,
  titleOf,
  addRole as withRole,
  removeRole as withoutRole,
  updateRole,
} from './template-graph';
import { combine } from './template-combine';

/** A problem as the editor shows it: on its node or edge, and in the list. */
export interface EditorIssue extends TemplateIssue {
  level: 'error' | 'warning';
  target: IssueTarget;
  /** The server said it about the template before the last change. */
  stale: boolean;
}

const EMPTY: TeamTemplate = { id: '', name: '', roles: [] };

/**
 * A running team's template being changed (docs/TEAMS.md "Changing a
 * running team"): its roles keep their ids and its lead stays, and the
 * template's own name, id, description, folders and branch are not a
 * running team's to change.
 */
export interface RunningTeam {
  /** The roles the team has now. */
  roles: ReadonlySet<string>;
  /** Its workers go where there is room. */
  spread?: boolean;
  /** The Claude account it runs under. */
  account?: string;
}

/** A template changed for the one team that starts from it (docs/TEAMS.md
 * "Changing more for one team"). */
export interface StartingTeam {
  /** The Claude account it is to run under. */
  account?: string;
  /** Its workers go where there is room. */
  spread?: boolean;
}

/**
 * The template sheet's editing state, shared by its canvas and its panel
 * (provided by `TemplateSheetComponent`): the template being edited — the
 * parsed object, so fields this version does not know survive — its JSON
 * text, what is selected, and its problems: the instant ones
 * (`localIssues`) and what the server said at the last check.
 */
@Injectable()
export class TemplateEditor {
  readonly template = signal<TeamTemplate>(EMPTY);
  /** The JSON tab's text: the template's, or what is being typed there. */
  readonly text = signal('');
  /** Why the JSON tab's text is not a template ('' when it is). */
  readonly parseError = signal('');
  readonly readOnly = signal(false);
  /** A template not saved yet: its id may still change. */
  readonly isNew = signal(false);
  readonly selection = signal<Selection>(null);
  /** The paired computers a role may run on. */
  readonly peers = signal<PeerMachine[]>([]);
  /** Counts loads: the canvas fits each new template into view. */
  readonly loads = signal(0);
  /** Counts changes: a check made before the last one is out of date. */
  readonly revision = signal(0);
  /** A running team's template, being changed (null: a template's). */
  readonly running = signal<RunningTeam | null>(null);
  /** The template as one team starts from it, being changed. */
  readonly starting = signal<StartingTeam | null>(null);
  /** It is one team's: a role may have an account of its own, and what is
   * chosen for it holds, whatever the person's model rules say. */
  readonly forTeam = computed(() => !!this.running() || !!this.starting());
  /** … each role's own account ('' or absent: the team's). */
  readonly accounts = signal<Readonly<Record<string, string>>>({});
  /** … and what is chosen for it: its model, its effort. The template's own
   * stay beside it, as the default where those rules say nothing. */
  readonly chosen = signal<Readonly<Record<string, RoleChosen>>>({});
  private readonly report = signal<{ items: EditorIssue[]; revision: number } | null>(null);

  /** Nothing is editable in a built-in template, nor while the JSON tab's
   * text does not parse (the canvas shows the last template that did). */
  readonly editable = computed(() => !this.readOnly() && !this.parseError());
  /** The template's own fields — name, id, description, folders, branch —
   * stay as they are: nothing is editable, or a running team is changed. */
  readonly fixed = computed(() => !this.editable() || !!this.running());
  readonly positions = computed(() => resolvedLayout(this.template()));
  readonly roleCount = computed(() => rolesOf(this.template()).length);
  readonly full = computed(() => this.roleCount() >= MAX_ROLES);

  /**
   * Every problem: what the last check said (all of it while it is current;
   * once the template changed, only where the instant checks are silent,
   * marked out of date) and the instant checks where that check said
   * nothing.
   */
  readonly issues = computed<EditorIssue[]>(() => {
    const t = this.template();
    const local: EditorIssue[] = localIssues(t).map((i) => ({
      ...i,
      level: 'error',
      target: issueTarget(t, i.path),
      stale: false,
    }));
    const r = this.report();
    const stale = !!r && r.revision !== this.revision();
    const server = (r?.items ?? []).map((i) => ({ ...i, stale }));
    const fresh = new Set(server.filter((i) => !i.stale).map((i) => i.path));
    const mine = new Set(local.map((i) => i.path));
    return [
      ...server.filter((i) => !i.stale),
      ...local.filter((i) => !fresh.has(i.path)),
      ...server.filter((i) => i.stale && !mine.has(i.path)),
    ];
  });

  /** Start editing `t`; `running`: a running team's, `starting`: one to
   * start, each with its roles' own accounts and what is chosen for them. */
  load(
    t: TeamTemplate,
    opts: {
      readOnly: boolean;
      isNew: boolean;
      running?: RunningTeam;
      accounts?: Readonly<Record<string, string>>;
      starting?: StartingTeam;
      chosen?: Readonly<Record<string, RoleChosen>>;
    },
  ): void {
    this.template.set(t);
    this.text.set(templateJson(t));
    this.parseError.set('');
    this.readOnly.set(opts.readOnly);
    this.isNew.set(opts.isNew);
    this.running.set(opts.running ?? null);
    this.accounts.set(opts.accounts ?? {});
    this.starting.set(opts.starting ?? null);
    this.chosen.set(opts.chosen ?? {});
    this.selection.set(null);
    this.report.set(null);
    this.revision.set(0);
    this.loads.update((n) => n + 1);
  }

  /** What the server found in `checked` (the template as it was sent, at
   * `revision`). */
  setReport(r: TemplateReport | null, checked: TeamTemplate, revision = this.revision()): void {
    if (!r) {
      this.report.set(null);
      return;
    }
    const map =
      (level: EditorIssue['level']) =>
      (i: TemplateIssue): EditorIssue => ({
        ...i,
        level,
        target: issueTarget(checked, i.path),
        stale: false,
      });
    this.report.set({
      revision,
      items: [...r.errors.map(map('error')), ...r.warnings.map(map('warning'))],
    });
  }

  /** Take `next` as the template (from the canvas or the panel). */
  apply(next: TeamTemplate): void {
    if (!this.editable() || next === this.template()) return;
    this.template.set(next);
    this.text.set(templateJson(next));
    this.revision.update((n) => n + 1);
    this.keepSelection();
  }

  /** Text typed in the JSON tab: the template when it parses (one team's is
   * changed on the visual tab only). */
  setText(value: string): void {
    if (this.readOnly() || this.forTeam()) return;
    this.text.set(value);
    this.revision.update((n) => n + 1);
    const parsed = parseTemplate(value);
    if (!parsed.template) {
      this.parseError.set(parsed.error ?? '');
      return;
    }
    this.parseError.set('');
    this.template.set(parsed.template);
    this.keepSelection();
  }

  /** Drop the JSON tab's text for the last template that parsed. */
  restoreText(): void {
    this.text.set(templateJson(this.template()));
    this.parseError.set('');
  }

  select(s: Selection): void {
    this.selection.set(s);
  }

  /** A new role at `at`, selected (the lead, when there is none). */
  addRole(at: NodePosition): string | null {
    if (!this.editable() || this.full()) return null;
    const t = this.template();
    const { id, n } = newRoleId(t);
    const role = newRole(id, tr('Role {n}', { n }));
    if (!leadOf(t)) role.lead = true;
    this.apply(withRole(t, role, at));
    this.select({ kind: 'role', id });
    return id;
  }

  /** The roles `picks` names of another template, with what belongs to them
   * (`combine`); the canvas shows the whole again. */
  addFrom(from: TeamTemplate, picks: ReadonlySet<string>): boolean {
    if (!this.editable()) return false;
    const c = combine(this.template(), from, picks, { running: !!this.running() });
    if (!c.roles.length || c.over) return false;
    this.apply(c.template);
    this.select(null);
    this.loads.update((n) => n + 1);
    return true;
  }

  /** A copy of role `id` beside it, selected. */
  duplicateRole(id: string): string | null {
    if (!this.editable() || this.full()) return null;
    const t = this.template();
    const from = this.positions()[id];
    if (!from) return null;
    const taken = Object.values(this.positions()).map(boxOf);
    const at = freeSpot(taken, { x: from.x + 32, y: from.y + 32 });
    const copy = duplicateRole(t, id, tr('{title} (copy)', { title: titleOf(t, id) }), at);
    if (!copy) return null;
    this.apply(copy.template);
    const both = <T>(all: Readonly<Record<string, T>>) =>
      all[id] === undefined ? all : { ...all, [copy.id]: all[id] };
    this.chosen.update(both);
    this.accounts.update(both);
    this.select({ kind: 'role', id: copy.id });
    return copy.id;
  }

  /** Delete role `id` once the user confirms: its handoffs go with it. */
  deleteRole(id: string): boolean {
    const t = this.template();
    if (!this.editable() || !canRemove(t, id)) return false;
    const role = titleOf(t, id);
    const ask = this.running()?.roles.has(id)
      ? tr(
          'Remove the {role} role from the team? Its handoffs go with it. It goes when you save, once its session stopped and its work is over.',
          { role },
        )
      : hasRoutine(t, id)
        ? tr(
            'Delete the {role} role? Its handoffs go with it, and so do the routines that file tasks for it.',
            { role },
          )
        : tr('Delete the {role} role? Its handoffs go with it.', { role });
    if (!confirm(ask)) return false;
    this.apply(withoutRole(t, id));
    // (A new role may get its id again: it starts with nothing chosen.)
    const rest = <T>(all: Readonly<Record<string, T>>): Readonly<Record<string, T>> =>
      Object.fromEntries(Object.entries(all).filter(([role]) => role !== id));
    this.chosen.update(rest);
    this.accounts.update(rest);
    this.select(null);
    return true;
  }

  /** A running team's lead stays. */
  makeLead(id: string): void {
    if (this.running()) return;
    this.apply(makeLead(this.template(), id));
  }

  /** Rename role `from`: why it can't be `to`, or ''. A running team's role
   * keeps its id. */
  renameRole(from: string, to: string): string {
    const t = this.template();
    if (from !== to && this.running()?.roles.has(from)) {
      return tr('A running team’s role keeps its id: add a role with the other id instead.');
    }
    const problem = roleIdProblem(t, to, from);
    if (problem || from === to || !roleOf(t, from)) return problem;
    const s = this.selection();
    this.apply(renameRole(t, from, to));
    const moved = <T>(all: Readonly<Record<string, T>>): Readonly<Record<string, T>> => {
      if (all[from] === undefined) return all;
      const next = { ...all, [to]: all[from] };
      delete next[from];
      return next;
    };
    this.accounts.update(moved);
    this.chosen.update(moved);
    if (s?.kind === 'role' && s.id === from) this.select({ kind: 'role', id: to });
    return '';
  }

  /** A role's own account in one team ('': the team's). */
  setAccount(role: string, account: string): void {
    if (!this.editable() || !this.forTeam()) return;
    this.accounts.update((a) => ({ ...a, [role]: account }));
  }

  /** The model or effort chosen for `r` ('': none): in one team there, in a
   * template its default. One of ChatGPT's in a running team has no rules
   * beside it: whatever it names is its choice. */
  choice(r: RoleDef, key: 'model' | 'effort'): string {
    const own = typeof r[key] === 'string' ? r[key] : '';
    if (!this.forTeam()) return own;
    return this.chosen()[r.id]?.[key] ?? (this.running() && byChatGpt(r) ? own : '');
  }

  /** Choose it ('': none, which leaves its default). */
  choose(role: string, key: 'model' | 'effort', value: string): void {
    if (!this.editable()) return;
    const t = this.template();
    const free = !!this.running() && byChatGpt(roleOf(t, role));
    if (!this.forTeam() || (!value && free)) {
      this.apply(updateRole(t, role, { [key]: value || undefined }));
    }
    if (!this.forTeam()) return;
    this.chosen.update((all) => {
      const own = { ...all[role], [key]: value };
      if (!value) delete own[key];
      return { ...all, [role]: own };
    });
  }

  /** Role `id` given to Claude, to ChatGPT or to either: what was chosen for
   * the one before goes with it, and so does its Claude account. */
  giveRole(id: string, to: RoleChoice): void {
    if (!this.editable()) return;
    const t = this.template();
    const next = giveRole(t, id, to);
    if (byChatGpt(roleOf(t, id)) !== byChatGpt(roleOf(next, id))) {
      this.chosen.update((c) => ({ ...c, [id]: {} }));
      this.setAccount(id, '');
    }
    this.apply(next);
  }

  /** `from` hands its work to `to` (to the merge node: it merges; to the
   * review node: it reviews in a new stage), and what changed is selected
   * (a new handoff: to note what passes along). */
  connect(from: string, to: string): void {
    this.apply(connect(this.template(), from, to));
    if (to === MERGE_NODE) this.select({ kind: 'merge' });
    else if (to === REVIEW_NODE) this.select({ kind: 'review' });
    else this.select({ kind: 'handoff', from, to });
  }

  disconnect(from: string, to: string): void {
    this.apply(disconnect(this.template(), from, to));
  }

  /** The selection still names something after a change. */
  private keepSelection(): void {
    const s = this.selection();
    const t = this.template();
    if (s?.kind === 'role' && !roleOf(t, s.id)) this.selection.set(null);
    if (s?.kind === 'handoff' && !hasHandoff(t, s.from, s.to)) this.selection.set(null);
  }
}
