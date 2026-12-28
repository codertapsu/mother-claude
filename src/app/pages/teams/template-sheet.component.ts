import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  TeamRevision,
  TeamTemplate,
  TeamView,
  TemplateEntry,
  asChosen,
  teamEditCount,
  teamEdits,
  templateJson,
} from '../../core/teams';
import { RoleChosen, marksOf } from '../../core/role-models';
import { ChecksAsk } from '../../core/team-checks';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { ChecksAskComponent } from './checks-ask.component';
import type { StartPreset } from './start-team-sheet.component';
import { TeamJourneyComponent } from './team-journey.component';
import { TemplateCanvasComponent } from './template-canvas.component';
import { EditorIssue, StartingTeam, TemplateEditor } from './template-editor';
import { TemplateExamplesComponent } from './template-examples.component';
import { selectionOf, titleOf } from './template-graph';
import { TemplatePanelComponent } from './template-panel.component';
import { TemplateVersionsComponent, VersionsOf } from './template-versions.component';

/** `team`: a running team's template, changed in place (docs/TEAMS.md
 * "Changing a running team"); `start`: a template as one team starts from it
 * ("Changing more for one team"). */
export type TemplateSheetMode = 'view' | 'edit' | 'new' | 'team' | 'start';

/** A template as it is changed for the one team that starts from it. */
export interface TeamDraft {
  template: TeamTemplate;
  /** What is chosen for its roles: a model, an effort. */
  chosen: Readonly<Record<string, RoleChosen>>;
  /** Its roles' own accounts (absent: the team's). */
  accounts: Readonly<Record<string, string>>;
}

type View = 'how' | 'visual' | 'json' | 'versions';

/** A skeleton for a new template. */
const NEW_TEMPLATE: TeamTemplate = {
  id: 'my-team',
  name: 'My team',
  description: '',
  roles: [
    {
      id: 'lead',
      title: 'Lead',
      lead: true,
      charter: 'You plan the work, write one task per role and review what comes back.',
      model: 'opus',
      effort: 'high',
      permissionMode: 'default',
      paths: ['docs/**', '*.md'],
      autostart: true,
    },
    {
      id: 'dev',
      title: 'Developer',
      charter: 'You implement the tasks you are given, with tests.',
      model: 'sonnet',
      effort: 'medium',
      permissionMode: 'acceptEdits',
      worktree: true,
      paths: ['src/**'],
    },
  ],
  integration: { branch: 'main', mergeBy: 'lead', gate: 'npm test', review: true },
  idleStopMinutes: 30,
};

let nextId = 0;

/** Each role's own account in a team's view (absent: the team's). */
function ownAccounts(team: TeamView): Record<string, string> {
  return Object.fromEntries(
    team.roles.filter((r) => !!r.account).map((r) => [r.id, r.account ?? '']),
  );
}

/** What was chosen for each of a team's roles. */
function chosenIn(team: TeamView): Record<string, RoleChosen> {
  return Object.fromEntries(team.roles.map((r) => [r.id, r.chosen ?? {}]));
}

/**
 * View a template, or edit one of the user's (docs/TEAMS.md "Templates"):
 * **How it works** — a task's way through its team, animated, and the
 * template's examples, each a brief to start a team with — **Visual** —
 * its roles as nodes on a canvas, the handoffs between them,
 * who merges, with a panel for what is selected — or **JSON**, the same
 * template as text, kept in step. Check asks the server what is wrong;
 * every problem shows on its node or edge and in the list below.
 *
 * In `team` mode it changes a running team: its roles added, changed and
 * removed, its settings, each role's account and what is chosen for it.
 * Saving sends what changed, in the order the server takes it (`teamEdits`);
 * what a failure left unsent is sent by the next save.
 *
 * In `start` mode it changes a template for the one team about to start from
 * it, and gives it back to the start sheet: nothing is saved.
 */
@Component({
  selector: 'mc-template-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    ChecksAskComponent,
    IconComponent,
    SheetComponent,
    TeamJourneyComponent,
    TemplateCanvasComponent,
    TemplateExamplesComponent,
    TemplatePanelComponent,
    TemplateVersionsComponent,
    TPipe,
  ],
  providers: [TemplateEditor],
  template: `
    <mc-sheet
      [open]="open()"
      [title]="title()"
      size="editor"
      [keeps]="!readOnly()"
      (closed)="closed.emit()"
    >
      <div class="shell">
        <div class="bar">
          <div class="tabs" role="tablist" [attr.aria-label]="'Template views' | t">
            @for (v of views(); track v; let i = $index) {
              <button
                type="button"
                role="tab"
                class="tab"
                [id]="tabId(v)"
                [attr.aria-selected]="view() === v"
                [attr.aria-controls]="panelId"
                [attr.tabindex]="view() === v ? 0 : -1"
                (click)="view.set(v)"
                (keydown)="tabKey($event, i)"
              >
                {{
                  v === 'how'
                    ? ('How it works' | t)
                    : v === 'visual'
                      ? ('Visual' | t)
                      : v === 'versions'
                        ? ('Earlier versions' | t)
                        : 'JSON'
                }}
              </button>
            }
          </div>
          @if (readOnly()) {
            <span class="muted small">
              {{ 'A built-in template cannot be changed: duplicate it to make your own.' | t }}
            </span>
          } @else if (isTeam()) {
            <span class="muted small">
              {{
                'A role whose session runs takes another model or effort at once, and any other change at its next start. One moves to another folder, computer or account, or goes, once its session stopped and its work is over.'
                  | t
              }}
            </span>
          } @else if (isStart()) {
            <span class="muted small">
              {{ 'What you change here is for this one team: the template stays as it is.' | t }}
            </span>
          }
        </div>
        @if (loading()) {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        }
        <div class="view" role="tabpanel" [id]="panelId" [attr.aria-labelledby]="tabId(view())">
          @if (view() === 'how') {
            <div class="how">
              <section class="journey" [attr.aria-label]="'How a team works' | t">
                <p class="muted small">
                  {{
                    'A goal’s way through a team made from this template: who acts at each step, and what sends the work back.'
                      | t
                  }}
                </p>
                <mc-team-journey [template]="walked()" />
              </section>
              @if (examples().length) {
                <section class="examples" [attr.aria-label]="'Examples' | t">
                  <h3>{{ 'Examples' | t }}</h3>
                  <mc-template-examples
                    [examples]="examples()"
                    [canStart]="canStartFrom()"
                    (use)="startWith.emit({ template: ed.template().id, brief: $event.brief })"
                  />
                </section>
              }
            </div>
          } @else if (view() === 'versions') {
            @if (versionsOf(); as of) {
              <mc-template-versions
                [of]="of"
                (restored)="onRestored($event)"
                (goBack)="goBackTo($event)"
              />
            }
          } @else if (view() === 'visual') {
            @if (ed.parseError()) {
              <div class="notice warn small stale-json">
                <span>{{
                  'The JSON has a mistake, so this shows the last version that worked. Fix it on the JSON tab, or go back to this version.'
                    | t
                }}</span>
                <button class="btn small" type="button" (click)="ed.restoreText()">
                  {{ 'Use this version' | t }}
                </button>
              </div>
            }
            <div class="editor">
              <mc-template-canvas />
              <mc-template-panel class="side" />
            </div>
          } @else {
            @if (ed.forTeam()) {
              <p class="muted small">
                {{
                  isTeam()
                    ? ('A running team is changed on the Visual tab: this is its template now.' | t)
                    : ('A team is changed on the Visual tab: this is its template now.' | t)
                }}
                {{ 'A model or effort you chose for a role is kept beside it.' | t }}
              </p>
            } @else if (!readOnly()) {
              <p class="muted small">
                {{
                  'Roles: id, title, lead, charter, model, effort, permissionMode, worktree, paths (globs relative to the project, gitignore style), readOnly, budgetUsd, autostart, addDirs, tools, classes, machine (the computer a role runs on: a paired computer’s name, or os:windows, os:macos), assistant (chatgpt: ChatGPT runs it instead of Claude). Exactly one role is the lead; it is Claude’s and runs here.'
                    | t
                }}
                {{
                  'The flow: {"from": "writer", "to": "qa", "note": "the draft"} — where a role’s finished work goes next.'
                    | t
                }}
                {{
                  'Examples: {"title", "setup", "brief", "outcome"} — briefs to start its team with, shown on How it works.'
                    | t
                }}
              </p>
            }
            <textarea
              class="mono json"
              name="json"
              spellcheck="false"
              [attr.aria-label]="'Template (JSON)' | t"
              [readOnly]="readOnly() || ed.forTeam()"
              [value]="ed.text()"
              (input)="ed.setText(value($event))"
            ></textarea>
            @if (ed.parseError()) {
              <p class="notice error small" role="alert">{{ ed.parseError() }}</p>
            }
          }
        </div>
        @if (ed.issues().length) {
          <ul class="issues" [attr.aria-label]="'Problems' | t">
            @for (i of ed.issues(); track $index) {
              <li>
                <button
                  type="button"
                  class="issue"
                  [class.warn]="i.level !== 'error'"
                  [class.stale]="i.stale"
                  (click)="goTo(i)"
                >
                  <mc-icon [name]="i.level === 'error' ? 'alert' : 'info'" [size]="14" />
                  <span>
                    @if (where(i); as w) {
                      <strong>{{ w }}:</strong>
                    }
                    {{ i.message }}
                    @if (i.stale) {
                      <span class="faint">{{ '(at the last check)' | t }}</span>
                    }
                  </span>
                </button>
              </li>
            }
          </ul>
        }
        @if (valid()) {
          <p class="notice ok small">{{ 'The template is valid.' | t }}</p>
        }
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        @if (note()) {
          <p class="notice small" role="status">{{ note() }}</p>
        }
        <mc-checks-ask
          [ask]="asks"
          [label]="'Run it and save' | t"
          [busy]="busy()"
          (answered)="saveTeam($event)"
        />
        <div class="row foot">
          <span class="spacer"></span>
          @if (readOnly()) {
            <button class="btn" type="button" [disabled]="busy()" (click)="duplicate()">
              {{ 'Duplicate to edit' | t }}
            </button>
          } @else if (isTeam()) {
            <button class="btn" type="button" [disabled]="busy() || loading()" (click)="check()">
              {{ 'Check' | t }}
            </button>
            <button
              class="btn primary"
              type="button"
              [disabled]="busy() || loading() || !!asks.command() || !!asks.computer()"
              (click)="saveTeam()"
            >
              {{ busy() ? ('Saving…' | t) : ('Save changes' | t) }}
            </button>
          } @else if (isStart()) {
            <button class="btn" type="button" (click)="closed.emit()">{{ 'Cancel' | t }}</button>
            <button class="btn" type="button" [disabled]="busy()" (click)="check()">
              {{ 'Check' | t }}
            </button>
            <button class="btn primary" type="button" [disabled]="busy()" (click)="useForTeam()">
              {{ busy() ? ('Checking…' | t) : ('Use for this team' | t) }}
            </button>
          } @else {
            <button class="btn" type="button" [disabled]="busy()" (click)="check()">
              {{ 'Check' | t }}
            </button>
            <button class="btn primary" type="button" [disabled]="busy()" (click)="save()">
              {{ busy() ? ('Saving…' | t) : ('Save' | t) }}
            </button>
          }
        </div>
      </div>
    </mc-sheet>
  `,
  styles: [
    `
      .shell {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      .shell p {
        margin: 0;
      }
      .bar {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.4rem 1rem;
      }
      .tabs {
        display: flex;
        gap: 0.15rem;
        border-bottom: 1px solid var(--border);
      }
      .tab {
        appearance: none;
        background: none;
        border: 0;
        border-bottom: 2px solid transparent;
        color: var(--muted);
        font: inherit;
        font-size: 0.9rem;
        font-weight: 500;
        padding: 0.35rem 0.85rem;
        min-height: var(--btn-h);
        cursor: pointer;
      }
      .tab[aria-selected='true'] {
        color: var(--text);
        border-bottom-color: var(--accent);
      }
      .view,
      .editor {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        min-height: 0;
      }
      .how {
        display: flex;
        flex-direction: column;
        gap: 1.25rem;
        min-height: 0;
      }
      .how h3 {
        margin: 0 0 0.5rem;
        font-size: 1rem;
      }
      .journey > p {
        margin-bottom: 0.6rem;
      }
      .stale-json {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.5rem;
      }
      .stale-json > span {
        flex: 1 1 16rem;
      }
      .json {
        min-height: 50dvh;
        font-size: 0.78rem;
        line-height: 1.45;
        white-space: pre;
        overflow: auto;
      }
      .issues {
        flex: none;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        max-height: 7.5rem;
        overflow: auto;
        margin: 0;
        padding: 0;
        list-style: none;
      }
      .issue {
        display: flex;
        align-items: flex-start;
        gap: 0.45rem;
        width: 100%;
        padding: 0.3rem 0.55rem;
        border: 1px solid var(--red-border);
        border-radius: var(--radius-sm);
        background: var(--red-soft);
        color: var(--text);
        font: inherit;
        font-size: 0.82rem;
        line-height: 1.4;
        text-align: left;
        cursor: pointer;
      }
      .issue > mc-icon {
        margin-top: 0.1rem;
        color: var(--red);
      }
      .issue.warn {
        border-color: var(--amber-border);
        background: var(--amber-soft);
      }
      .issue.warn > mc-icon {
        color: var(--amber);
      }
      .issue.stale {
        opacity: 0.75;
      }
      .foot {
        flex: none;
      }
      @media (min-width: 900px) {
        .shell {
          height: 100%;
        }
        .view {
          flex: 1;
        }
        .editor {
          flex: 1;
          display: grid;
          grid-template-columns: minmax(0, 1fr) 21rem;
          gap: 1rem;
        }
        .side {
          min-height: 0;
          overflow: auto;
          padding: 0.1rem 0.3rem 0.5rem 0.1rem;
        }
        .json {
          flex: 1;
          min-height: 0;
        }
        .how {
          flex: 1;
          overflow: auto;
          display: grid;
          grid-template-columns: minmax(0, 1fr) minmax(18rem, 26rem);
          align-items: start;
          gap: 1.5rem;
          padding-right: 0.3rem;
        }
      }
    `,
  ],
})
export class TemplateSheetComponent {
  private api = inject(ApiService);
  protected readonly ed = inject(TemplateEditor);

  readonly open = input(false);
  readonly entry = input<TemplateEntry | null>(null);
  readonly mode = input<TemplateSheetMode>('view');
  /** `team` mode: the running team, and the role to show first. */
  readonly team = input<TeamView | null>(null);
  readonly role = input<string | null>(null);
  /** `start` mode: the template as the start sheet has it for its team. */
  readonly draft = input<(TeamDraft & StartingTeam) | null>(null);
  readonly closed = output<void>();
  readonly saved = output<void>();
  readonly duplicated = output<void>();
  /** `team` mode: the team as a change left it. */
  readonly teamChanged = output<TeamView>();
  /** `start` mode: the template as the team is to have it. */
  readonly drafted = output<TeamDraft>();
  /** *Start a team with it*: the template, and the example's brief. */
  readonly startWith = output<StartPreset>();

  private readonly uid = nextId++;
  protected readonly panelId = `mc-template-view-${this.uid}`;
  /** Whose earlier versions the sheet shows: a running team's settings,
   * or a template of the user's that keeps some. */
  protected readonly versionsOf = computed<VersionsOf | null>(() => {
    if (this.isTeam()) {
      const team = this.team();
      return team ? { team: team.id } : null;
    }
    const e = this.entry();
    if (this.mode() === 'new' || this.isStart()) return null;
    if (!e || e.builtin || !e.revisions) return null;
    return { template: e.id, restore: true };
  });
  protected readonly views = computed<readonly View[]>(() =>
    this.versionsOf() ? ['how', 'visual', 'json', 'versions'] : ['how', 'visual', 'json'],
  );
  protected readonly view = signal<View>('visual');
  protected readonly error = signal('');
  /** What going back to a version did, said once. */
  protected readonly note = signal('');
  protected readonly busy = signal(false);
  /** The edit the last check was made at (−1: none). */
  private readonly checkedAt = signal(-1);
  /** `team` mode: the team's template is being read. */
  protected readonly loading = signal(false);
  /** `team` mode: what a change asks first about the checks Mother Claude
   * runs. */
  protected readonly asks = new ChecksAsk();
  /** `team` mode: the team's template as it was last read, each role's own
   * account then and what was chosen for it — what a save changes from. */
  private baseline: TeamTemplate | null = null;
  private accountsBefore: Record<string, string> = {};
  private chosenBefore: Record<string, RoleChosen> = {};

  /** The template as *How it works* shows it. */
  protected readonly walked = computed(() => {
    const t = this.ed.template();
    return this.ed.forTeam() ? asChosen(t, this.ed.chosen()) : t;
  });
  protected readonly isTeam = computed(() => this.mode() === 'team');
  protected readonly isStart = computed(() => this.mode() === 'start');
  /** The template's examples, as the editor has it now. */
  protected readonly examples = computed(() => {
    const x = this.ed.template().examples;
    return Array.isArray(x) ? x.filter((e) => !!e && typeof e.brief === 'string') : [];
  });
  /** A saved template's example may start a team (never a running team's
   * template, nor one not saved yet). */
  protected readonly canStartFrom = computed(
    () => this.mode() === 'view' || this.mode() === 'edit',
  );
  protected readonly readOnly = computed(
    () => this.mode() === 'view' || (!this.isStart() && !!this.entry()?.builtin),
  );
  protected readonly title = computed(() => {
    const team = this.team();
    if (this.isTeam() && team) return tr('Change the team on {project}', { project: team.label });
    const draft = this.draft();
    if (this.isStart() && draft) {
      return tr('{name}, for this team', { name: draft.template.name });
    }
    const e = this.entry();
    if (this.mode() === 'new' || !e) return tr('New template');
    return this.readOnly() ? e.name : tr('Edit {name}', { name: e.name });
  });
  /** Checked, nothing changed since, and no error. */
  protected readonly valid = computed(
    () =>
      this.checkedAt() === this.ed.revision() &&
      !this.ed.parseError() &&
      !this.ed.issues().some((i) => i.level === 'error'),
  );

  constructor() {
    effect(() => {
      if (!this.open()) return;
      const e = this.entry();
      const mode = this.mode();
      if (mode === 'team') {
        untracked(() => void this.loadTeam());
        return;
      }
      if (mode === 'start') {
        const draft = this.draft();
        if (draft) untracked(() => this.loadDraft(draft));
        return;
      }
      untracked(() => {
        const fresh = mode === 'new' || !e;
        const t: TeamTemplate = fresh
          ? structuredClone(NEW_TEMPLATE)
          : (JSON.parse(templateJson(e)) as TeamTemplate);
        this.ed.load(t, { readOnly: this.readOnly(), isNew: fresh });
        if (!fresh) this.ed.setReport(e.report ?? null, t);
        // A template you only read opens on how its team works; one you
        // change, on its canvas.
        this.view.set(this.readOnly() ? 'how' : 'visual');
        this.error.set('');
        this.note.set('');
        this.checkedAt.set(-1);
        if (!this.readOnly()) void this.loadPeers();
      });
    });
  }

  /** `start` mode: the template as the team would start with it. */
  private loadDraft(d: TeamDraft & StartingTeam): void {
    this.ed.load(structuredClone(d.template), {
      readOnly: false,
      isNew: false,
      starting: { account: d.account, spread: d.spread },
      accounts: d.accounts,
      chosen: d.chosen,
    });
    this.view.set('visual');
    this.error.set('');
    this.note.set('');
    this.checkedAt.set(-1);
    void this.loadPeers();
  }

  /** `start` mode: give it back, once the server finds nothing wrong. */
  protected async useForTeam(): Promise<void> {
    this.busy.set(true);
    try {
      if (!(await this.check())) return;
      const [template, chosen, accounts] = [
        this.ed.template(),
        this.ed.chosen(),
        this.ed.accounts(),
      ];
      this.drafted.emit({ template, chosen, accounts });
    } finally {
      this.busy.set(false);
    }
  }

  /** `team` mode: the team's template as it runs, to change. */
  private async loadTeam(): Promise<void> {
    const team = this.team();
    if (!team) return;
    this.view.set('visual');
    this.error.set('');
    this.note.set('');
    this.asks.clear();
    this.checkedAt.set(-1);
    this.loading.set(true);
    try {
      const t = await this.api.getTeamTemplate(team.id);
      const [accounts, chosen] = [ownAccounts(team), chosenIn(team)];
      this.baseline = structuredClone(t);
      this.accountsBefore = accounts;
      this.chosenBefore = chosen;
      this.ed.load(t, {
        readOnly: false,
        isNew: false,
        running: {
          roles: new Set(t.roles.map((r) => r.id)),
          spread: team.spread,
          account: team.account,
        },
        accounts,
        chosen,
      });
      const role = this.role();
      if (role && t.roles.some((r) => r.id === role)) this.ed.select({ kind: 'role', id: role });
      void this.loadPeers();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.loading.set(false);
    }
  }

  /** `team` mode: what a save changes from is the team as it is now (part
   * of a change was made); the editor keeps what is being changed. */
  private async rebase(): Promise<void> {
    const team = this.team();
    if (!team) return;
    try {
      const [t, view] = await Promise.all([
        this.api.getTeamTemplate(team.id),
        this.api.getTeam(team.id),
      ]);
      this.baseline = t;
      this.accountsBefore = ownAccounts(view);
      this.chosenBefore = chosenIn(view);
      this.ed.running.set({
        roles: new Set(t.roles.map((r) => r.id)),
        spread: view.spread,
        account: view.account,
      });
      this.teamChanged.emit(view);
    } catch {
      // The next save says what is wrong.
    }
  }

  private async loadPeers(): Promise<void> {
    try {
      this.ed.peers.set((await this.api.getMachines()).peers ?? []);
    } catch {
      // Machines unavailable (an older server, a phone without it): the
      // computer choice offers this one and any of an OS.
      this.ed.peers.set([]);
    }
  }

  protected value(e: Event): string {
    return (e.target as HTMLTextAreaElement).value;
  }

  protected tabId(v: View): string {
    return `mc-template-tab-${this.uid}-${v}`;
  }

  protected tabKey(e: KeyboardEvent, i: number): void {
    const views = this.views();
    const n = views.length;
    let next = -1;
    if (e.key === 'ArrowRight') next = (i + 1) % n;
    else if (e.key === 'ArrowLeft') next = (i - 1 + n) % n;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = n - 1;
    if (next < 0) return;
    e.preventDefault();
    const v = views[next];
    this.view.set(v);
    queueMicrotask(() => document.getElementById(this.tabId(v))?.focus());
  }

  /** Where a problem is, in the words of the tab shown. */
  protected where(i: EditorIssue): string {
    if (this.view() === 'json') return i.path;
    const t = this.ed.template();
    const g = i.target;
    switch (g.kind) {
      case 'role':
        return titleOf(t, g.id);
      case 'handoff':
        return `${titleOf(t, g.from)} → ${titleOf(t, g.to)}`;
      case 'merge':
        return tr('Merge');
      case 'review':
        return g.stage === undefined ? tr('Review') : tr('Review, stage {n}', { n: g.stage + 1 });
      default:
        return i.path;
    }
  }

  /** Show what a problem is about. */
  protected goTo(i: EditorIssue): void {
    this.view.set('visual');
    this.ed.select(selectionOf(i.target));
  }

  /** Validate on the server (what saving would say). */
  protected async check(): Promise<boolean> {
    this.error.set('');
    if (this.ed.parseError()) {
      this.error.set(this.ed.parseError());
      return false;
    }
    const t = this.ed.template();
    const at = this.ed.revision();
    try {
      const r = await this.api.validateTeamTemplate(t);
      this.ed.setReport(r, t, at);
      this.checkedAt.set(at);
      return r.ok;
    } catch (e) {
      this.error.set(describeError(e).text);
      return false;
    }
  }

  protected async save(): Promise<void> {
    this.busy.set(true);
    try {
      const t = this.ed.template();
      if (!(await this.check())) return;
      const e = this.entry();
      if (this.mode() === 'new' || !e) {
        await this.api.createTeamTemplate(t);
      } else {
        await this.api.saveTeamTemplate(e.id, t);
      }
      this.saved.emit();
      this.closed.emit();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  /**
   * `team` mode: send what changed — roles added, changed, the settings,
   * roles removed — then close. `accept`: the SHA-256 of the commands
   * Mother Claude is to run anew, once confirmed. A refusal says why and
   * keeps the sheet open; what was made before it is the team's.
   */
  protected async saveTeam(accept?: string): Promise<void> {
    const team = this.team();
    const before = this.baseline;
    if (!team || !before) return;
    this.busy.set(true);
    this.error.set('');
    let made = false;
    try {
      if (!(await this.check())) return;
      const edits = teamEdits(
        before,
        this.ed.template(),
        { before: this.accountsBefore, after: this.ed.accounts() },
        { before: this.chosenBefore, after: this.ed.chosen() },
      );
      if (!teamEditCount(edits)) {
        this.closed.emit();
        return;
      }
      let view: TeamView | undefined;
      for (const a of edits.add) {
        view = await this.api.addTeamRole(team.id, a);
        made = true;
      }
      for (const { id, ...change } of edits.change) {
        view = await this.api.changeTeamRole(team.id, id, change);
        made = true;
      }
      if (edits.settings) {
        view = await this.api.changeTeamSettings(team.id, edits.settings, this.asks.answer(accept));
        made = true;
      }
      for (const id of edits.remove) {
        view = await this.api.removeTeamRole(team.id, id);
        made = true;
      }
      this.asks.clear();
      if (view) this.teamChanged.emit(view);
      this.closed.emit();
    } catch (e) {
      if (!this.asks.asked(e, accept)) this.error.set(describeError(e).text);
      if (made) await this.rebase();
    } finally {
      this.busy.set(false);
    }
  }

  /** A template's version came back as its newest save. */
  protected onRestored(t: TeamTemplate): void {
    this.ed.load(t, { readOnly: this.readOnly(), isNew: false });
    this.checkedAt.set(-1);
    this.view.set(this.readOnly() ? 'how' : 'visual');
    this.note.set(tr('That version is back, saved as the newest.'));
    this.saved.emit();
  }

  /** `team` mode: a team's earlier settings in the editor, to save as the
   * edits that bring the team back to them. */
  protected goBackTo(v: TeamRevision): void {
    this.ed.load(structuredClone(v.template), {
      readOnly: false,
      isNew: false,
      running: {
        roles: new Set((this.baseline?.roles ?? []).map((r) => r.id)),
        spread: this.ed.running()?.spread,
        account: this.ed.running()?.account,
      },
      accounts: v.accounts ?? {},
      chosen: v.chosen ?? this.chosenThen(v.template),
    });
    this.checkedAt.set(-1);
    this.view.set('visual');
    this.note.set(
      tr(
        'The settings from before that change are in the editor. Nothing has changed yet: saving makes the edits that bring the team back to them.',
      ),
    );
  }

  /** What was chosen in a version from before that was kept: what is chosen
   * now, as that version had it. */
  private chosenThen(t: TeamTemplate): Record<string, RoleChosen> {
    const now = this.ed.chosen();
    return Object.fromEntries(
      t.roles.map(({ id, model, effort }) => {
        const is = marksOf(now[id]);
        return [id, { ...(is.model && { model }), ...(is.effort && { effort }) }];
      }),
    );
  }

  protected async duplicate(): Promise<void> {
    const e = this.entry();
    if (!e) return;
    this.busy.set(true);
    try {
      await this.api.duplicateTeamTemplate(e.id);
      this.duplicated.emit();
      this.closed.emit();
    } catch (err) {
      this.error.set(describeError(err).text);
    } finally {
      this.busy.set(false);
    }
  }
}
