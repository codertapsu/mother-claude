import {
  Component,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Decision,
  GOAL_STATUS_LABELS,
  GoalFinished,
  GoalPatch,
  STATUS_LABELS,
  TeamGoal,
  TeamTask,
  TeamView,
  VerdictDraft,
  WorkDiff,
  finalVerdictIsYours,
  finishWords,
  finishedWords,
  gatePending,
  goalEnded,
  goalProgress,
  goalWaits,
  goalWorkUnderWay,
  goalsInOrder,
  openQuestions,
  orderLine,
  pushedWords,
  reviewerWords,
  shortCommit,
  tasksNamed,
  unmerged,
} from '../../core/teams';
import { sharedWords } from '../../core/application';
import { LinksAsk, asksLeader, atLeadingTeam } from '../../core/team-links';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { GoalQuestionsComponent } from './goal-questions.component';
import { GoalRetroComponent } from './goal-retro.component';
import { GoalPackagesComponent } from './goal-packages.component';
import { GoalResultsComponent } from './goal-results.component';
import { GoalSuggestionsComponent } from './goal-suggestions.component';
import { LinksAskComponent } from './links-ask.component';
import { TaskGateComponent } from './task-gate.component';
import { VerdictFormComponent, movedOn } from './verdict-form.component';
import { VerdictListComponent } from './verdict-list.component';
import { WorkDiffComponent } from './work-diff.component';

/** Whether a goal's final review waits for your verdict: at your stage, or
 * at the leading team's once nobody leads this one. */
function waitsForYou(g: TeamGoal, team: TeamView): boolean {
  if (g.status !== 'active' || g.review?.state !== 'open') return false;
  const at = g.review.at;
  return at.reviewer === 'user' || (at.reviewer === 'leading' && !atLeadingTeam(team, at));
}

/** The tone of a goal's status badge. */
export function goalTone(g: TeamGoal, team: TeamView): string {
  switch (g.status) {
    case 'active':
      if (waitsForYou(g, team)) return 'warn';
      return g.review?.state === 'approved' ? 'ok' : 'working';
    case 'done':
      return 'ok';
    case 'planning':
      return g.askedAt && !asksLeader(team, g) ? 'warn' : 'info';
    default:
      return '';
  }
}

/** A goal's status in the user's words: what waits for them says so, and
 * where its final review is. */
export function goalStatusLabel(g: TeamGoal, team: TeamView): string {
  if (g.status === 'planning' && g.askedAt) {
    return asksLeader(team, g)
      ? tr('Waits for the approval of {team}', { team: g.from?.label ?? '' })
      : tr('Waits for your approval');
  }
  if (g.status === 'active' && g.review) {
    if (waitsForYou(g, team)) return tr('Waits for your final verdict');
    if (g.review.state === 'open' && atLeadingTeam(team, g.review.at)) {
      return tr('{team} reviews it', { team: g.from?.label ?? '' });
    }
    if (g.review.state === 'approved') return tr('Approved: the lead finishes it');
    if (g.review.state === 'open' && gatePending(g.review.gate)) {
      return tr('Mother Claude runs its checks');
    }
    if (g.review.state === 'open') return tr('In its final review');
  }
  const known = GOAL_STATUS_LABELS[g.status];
  return known ? tr(known) : g.status;
}

/**
 * One goal of the board: its brief, where its plan is written, the lead's
 * questions on it (answered here) and what was agreed, the goals it comes
 * after, its tasks, its final review on the whole change (its stage, its
 * verdicts, what the change is) and how it was finished, the report of
 * what came of it and the rulings given on it; and what the user can do
 * with it — answer the lead's questions, change what it comes after,
 * approve the plan the lead asked about, send it back with what to change,
 * give a verdict in its final review, record a ruling, cancel it. A phone
 * can do each. An approval names the plan's revision as it was shown here,
 * and a verdict the commit the change read ended at: once either moved on
 * while you were looking, it waits until you say you read it again.
 */
@Component({
  selector: 'mc-goal-sheet',
  imports: [
    FormsModule,
    GoalPackagesComponent,
    GoalResultsComponent,
    GoalQuestionsComponent,
    GoalRetroComponent,
    GoalSuggestionsComponent,
    LinksAskComponent,
    RouterLink,
    SheetComponent,
    TaskGateComponent,
    TimeAgoComponent,
    TPipe,
    VerdictFormComponent,
    VerdictListComponent,
    WorkDiffComponent,
  ],
  template: `
    <mc-sheet [open]="open()" [title]="heading()" (closed)="closed.emit()">
      @if (goal(); as g) {
        <div class="stack">
          <div class="row">
            <span [class]="'badge ' + tone(g)">{{ statusLabel(g) }}</span>
            <span class="muted small"
              >{{ 'by {who}' | t: { who: g.createdBy } }} · <mc-time [ms]="g.createdAt"
            /></span>
          </div>
          @if (g.from; as from) {
            <p class="small from">
              {{ 'A task of the {team} team, which leads this one' | t: { team: from.label } }} ·
              <a [routerLink]="['/teams', from.team]" [queryParams]="{ task: from.task }">{{
                'its task #{id} there' | t: { id: from.task }
              }}</a>
            </p>
            @if (from.asked; as asked) {
              <div class="notice warn came-back">
                <strong>{{
                  'It came back: {team} asks for changes' | t: { team: from.label }
                }}</strong>
                <p class="brief small">{{ asked.text }}</p>
              </div>
            }
            @if (from.shared?.toldAt && from.shared; as s) {
              <p class="small muted shared">
                {{ sharedLine(s) }} · <mc-time [ms]="s.toldAt ?? 0" />
              </p>
            }
          }
          @if (theirs() && (questionsWaiting() || asked())) {
            <p class="notice ask theirs">
              {{
                asked()
                  ? ('Its plan waits for the lead of {team}. You may answer in its place.'
                    | t: { team: g.from?.label ?? '' })
                  : ('The lead asks {team} about this goal. You may answer in its place.'
                    | t: { team: g.from?.label ?? '' })
              }}
            </p>
          } @else if (questionsWaiting()) {
            <p class="notice warn ask">
              {{
                questionsWaiting() === 1
                  ? ('The lead asks you a question about this goal: answer it below.' | t)
                  : ('The lead asks you {n} questions about this goal: answer them below.'
                    | t: { n: questionsWaiting() })
              }}
            </p>
          }
          @if (asked() && !theirs()) {
            <p class="notice warn ask">
              {{
                'The lead asks you to approve this plan: its tasks wait until you do, or until you send it back with what to change.'
                  | t
              }}
            </p>
          } @else if (g.status === 'planning' && !asked()) {
            <p class="muted small">
              {{
                g.from && team().ledBy
                  ? ('The lead plans it: once its tasks are written, it asks for the plan’s approval.'
                    | t)
                  : byUser()
                    ? ('The lead plans it: once its tasks are written, it asks you to approve the plan.'
                      | t)
                    : ('The lead plans it, and sets it going once its tasks are written.' | t)
              }}
            </p>
          }
          @if (g.brief) {
            <p class="brief">{{ g.brief }}</p>
          }
          @if (g.planRef) {
            <div>
              <div class="field-label">{{ 'Plan file' | t }}</div>
              <div class="mono small wrap plan">{{ g.planRef }}</div>
            </div>
          }
          @if (g.questions?.length) {
            <mc-goal-questions [team]="team().id" [goal]="g" (changed)="changed.emit($event)" />
          }
          @if (g.after?.length) {
            <div class="order">
              <div class="field-label">{{ 'Comes after' | t }}</div>
              <ul class="tasks">
                @for (a of afterGoals(); track a.id) {
                  <li class="small" [attr.data-after]="a.id">
                    @if (a.goal; as x) {
                      <button class="link" type="button" (click)="openGoal.emit(x.id)">
                        <span class="faint">#{{ x.id }}</span> {{ x.title }}</button
                      >{{ ' '
                      }}<span
                        [class.muted]="x.status === 'done'"
                        [class.warn-line]="x.status !== 'done'"
                        >· {{ statusLabel(x) }}</span
                      >
                    } @else {
                      <span class="faint">#{{ a.id }}</span>
                    }
                  </li>
                }
              </ul>
              @if (order(); as line) {
                <p class="small order-line" [class.warn-line]="orderStuck()">{{ line }}</p>
              }
            </div>
          }
          <div>
            <div class="field-label">{{ 'Tasks' | t }}</div>
            @if (tasks().length) {
              <p class="small muted count">
                {{
                  'Done: {done} of {total}' | t: { done: progress().done, total: progress().total }
                }}
              </p>
              <ul class="tasks">
                @for (t of tasks(); track t.id) {
                  <li class="small">
                    <button class="link" type="button" (click)="openTask.emit(t.id)">
                      <span class="faint">#{{ t.id }}</span> {{ t.title }}</button
                    >{{ ' ' }}<span class="muted">· {{ taskStatus(t) }}</span>
                    @if (toMerge(t)) {
                      {{ ' ' }}<span class="warn-line">· {{ 'to be merged' | t }}</span>
                    }
                  </li>
                }
              </ul>
              @if (mergesText(); as line) {
                <p class="small muted merges">{{ line }}</p>
              }
            } @else {
              <p class="small muted">{{ 'No tasks yet: the lead writes them.' | t }}</p>
            }
          </div>
          @if (g.review; as r) {
            <div class="final" [attr.data-final]="r.state">
              <div class="field-label">{{ 'Final review' | t }}</div>
              @switch (r.state) {
                @case ('approved') {
                  <p class="small">
                    {{ 'Every stage approved its whole change.' | t }}
                    @if (r.approvedAt) {
                      {{ ' ' }}<mc-time class="faint" [ms]="r.approvedAt" />
                    }
                  </p>
                }
                @case ('changes') {
                  @if (checksFailed()) {
                    <p class="small warn-line">
                      {{
                        'The checks failed on its whole change: the lead writes the fix tasks, and the checks run again once they have ended, then stage {stage}.'
                          | t: { stage: r.at.stage }
                      }}
                    </p>
                  } @else {
                    <p class="small warn-line">
                      {{
                        'Changes asked at stage {stage}: the lead writes the fix tasks, and that stage reads the change again once they have ended.'
                          | t: { stage: r.at.stage }
                      }}
                    </p>
                  }
                }
                @default {
                  <p class="small">
                    {{
                      'At review stage {stage}, with {who} · round {round}'
                        | t: { stage: r.at.stage, who: finalWho(), round: r.at.round }
                    }}
                  </p>
                  @if (r.at.needsRuling) {
                    <p class="small warn-line">
                      {{ 'Changes asked for again: it waits for the lead’s ruling.' | t }}
                    </p>
                  }
                  @if (checksPending()) {
                    <p class="small muted">
                      {{
                        'Mother Claude runs the checks on its whole change first: its review opens once they pass.'
                          | t
                      }}
                    </p>
                  }
                  @if (finalChild(); as c) {
                    <div class="small">
                      <button class="link" type="button" (click)="openTask.emit(c.id)">
                        <span class="faint">#{{ c.id }}</span> {{ 'its review task' | t }}</button
                      >{{ ' ' }}<span class="muted">· {{ taskStatus(c) }}</span>
                    </div>
                  } @else if (
                    !checksPending() && (r.at.reviewer === 'role' || r.at.reviewer === 'kind')
                  ) {
                    <p class="small muted">{{ 'Mother Claude opens its review task.' | t }}</p>
                  }
                }
              }
              @if (r.gate) {
                <mc-task-gate [team]="team()" [goal]="g" (goalChanged)="changed.emit($event)" />
              }
              @if (r.state !== 'approved' && underWay().length) {
                <p class="small muted">
                  {{ 'Its work is under way again: its review goes on once that has ended.' | t }}
                </p>
              }
              <mc-verdict-list subject="goal" [verdicts]="r.verdicts" />
            </div>
          }
          <mc-goal-results
            [team]="team()"
            [goal]="g"
            [tasks]="tasks()"
            (openTask)="openTask.emit($event)"
          />
          @if (g.packages?.length) {
            <mc-goal-packages [team]="team()" [goal]="g" />
          }
          @if (finalYours()) {
            @if (finalMoved()) {
              <div class="notice warn moved final-moved" role="status">
                <p>
                  {{
                    'This changed while you were looking: the team’s branch moved on from {from} to {to}. Read the change again, then give your verdict on it as it is now.'
                      | t: { from: short(seenHead()), to: short(branchHead()) }
                  }}
                </p>
                <button class="btn small" type="button" (click)="readChangeAgain()">
                  {{ 'I read it again' | t }}
                </button>
              </div>
            }
            <mc-verdict-form
              subject="goal"
              [resetKey]="finalKey()"
              [approveOnly]="g.review?.state === 'changes'"
              [send]="sendVerdict"
              [blocked]="finalBlocked()"
            >
              @if (g.review?.state === 'changes') {
                <p class="small muted note">
                  {{
                    'Changes were asked for: the lead writes the fixes. Or approve the change as it is.'
                      | t
                  }}
                </p>
              } @else if (g.review?.at?.reviewer !== 'user') {
                <p class="small muted note">
                  {{
                    'It waits for {who} at this stage; your verdict counts in their place.'
                      | t: { who: finalWho() }
                  }}
                </p>
              }
            </mc-verdict-form>
          }
          @if (showsWork()) {
            <mc-work-diff
              [team]="team().id"
              [goal]="g.id"
              [version]="workVersion()"
              (read)="changeRead($event)"
            />
          }
          @if (g.finish; as f) {
            <div class="finish">
              <div class="field-label">{{ 'Finish step' | t }}</div>
              <p class="small">{{ finishedText(f) }}</p>
              @if (f.pullRequest) {
                <div class="mono small wrap">{{ f.pullRequest }}</div>
              }
              @if (pushedText(f); as p) {
                <p class="small pushed" [class.warn-line]="f.pushed !== true">{{ p }}</p>
              }
            </div>
          } @else if (g.status === 'active' && g.review?.state === 'approved') {
            <div class="finish">
              <div class="field-label">{{ 'Finish step' | t }}</div>
              <p class="small">
                {{ finishStep() }}
                {{ 'Then the lead closes the goal with its report.' | t }}
              </p>
            </div>
          }
          @if (g.report) {
            <div class="card report">
              <div class="field-label">{{ 'Report' | t }}</div>
              <p class="brief">{{ g.report }}</p>
            </div>
          }
          @if (tasks().length || ended()) {
            <mc-goal-retro class="card retro" [team]="team().id" [goal]="g" />
          }
          @if (g.suggestions?.length) {
            <mc-goal-suggestions [team]="team()" [goal]="g" (changed)="changed.emit($event)" />
          }
          @if (decisions().length) {
            <div>
              <div class="field-label">{{ 'Rulings' | t }}</div>
              @for (d of decisions(); track $index) {
                <div class="small ruling">
                  <div>
                    <strong>{{ d.decided }}</strong>
                    @if (d.task !== undefined) {
                      {{ ' '
                      }}<button class="link faint" type="button" (click)="openTask.emit(d.task)">
                        #{{ d.task }}
                      </button>
                    }
                  </div>
                  <div>{{ 'Why: {why}' | t: { why: d.why } }}</div>
                  <div class="muted">
                    {{ 'If it is wrong: {cost}' | t: { cost: d.costIfWrong } }}
                  </div>
                  <div class="faint">{{ d.by }} · <mc-time [ms]="d.at" /></div>
                </div>
              }
            </div>
          }
          @if (decisionsError()) {
            <p class="small muted" role="alert">
              {{ 'The rulings could not be read: {error}' | t: { error: decisionsError() } }}
            </p>
          }

          @if (!ended()) {
            @if (g.status === 'planning') {
              <label class="field">
                <span class="field-label">{{ 'What to change (to send it back)' | t }}</span>
                <textarea
                  name="send-back-note"
                  rows="2"
                  [disabled]="!asked()"
                  [ngModel]="note()"
                  (ngModelChange)="note.set($event)"
                ></textarea>
              </label>
            }
            @if (afterChoices().length) {
              <details class="rule order-edit">
                <summary class="muted small">{{ 'Change what it comes after' | t }}</summary>
                <div class="stack">
                  <p class="small muted">
                    {{
                      'Its tasks start once each goal it comes after is done; its plan can be approved before.'
                        | t
                    }}
                  </p>
                  @for (c of afterChoices(); track c.id) {
                    <label class="check small">
                      <input
                        type="checkbox"
                        [attr.name]="'after-' + c.id"
                        [checked]="afterPick().includes(c.id)"
                        (change)="toggleAfter(c.id)"
                      />
                      <span
                        ><span class="faint">#{{ c.id }}</span> {{ c.title }}</span
                      >
                    </label>
                  }
                  <div class="row">
                    <span class="spacer"></span>
                    <button
                      class="btn small"
                      type="button"
                      [disabled]="busy() || !afterChanged()"
                      (click)="saveAfter()"
                    >
                      {{ 'Save the order' | t }}
                    </button>
                  </div>
                </div>
              </details>
            }
            <details class="rule">
              <summary class="muted small">{{ 'Record a ruling' | t }}</summary>
              <div class="stack">
                <label class="field">
                  <span class="field-label">{{ 'Decided' | t }}</span>
                  <input
                    name="decided"
                    [ngModel]="decided()"
                    (ngModelChange)="decided.set($event)"
                  />
                </label>
                <label class="field">
                  <span class="field-label">{{ 'Why' | t }}</span>
                  <input name="why" [ngModel]="why()" (ngModelChange)="why.set($event)" />
                </label>
                <label class="field">
                  <span class="field-label">{{ 'What it costs if it is wrong' | t }}</span>
                  <input name="cost" [ngModel]="cost()" (ngModelChange)="cost.set($event)" />
                </label>
                <div class="row">
                  <span class="spacer"></span>
                  <button
                    class="btn small"
                    type="button"
                    [disabled]="busy() || !ruling()"
                    (click)="rule()"
                  >
                    {{ 'Record the ruling' | t }}
                  </button>
                </div>
              </div>
            </details>
          }
          @if (planMoved()) {
            <div class="notice warn moved plan-moved" role="status">
              <p>
                {{
                  'This plan changed while you were looking: its brief, its plan file or its tasks are not what they were. Read it again, then approve it as it is.'
                    | t
                }}
              </p>
              <button class="btn small" type="button" (click)="readPlanAgain()">
                {{ 'I read it again' | t }}
              </button>
            </div>
          }
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <mc-links-ask [ask]="ending" [busy]="busy()" />
          @if (!ended()) {
            <div class="row actions">
              <button class="btn small danger" type="button" [disabled]="busy()" (click)="cancel()">
                {{ 'Cancel the goal' | t }}
              </button>
              <span class="spacer"></span>
              @if (g.status === 'planning') {
                @if (asked()) {
                  <button
                    class="btn small"
                    type="button"
                    [disabled]="busy() || !note().trim()"
                    (click)="sendBack()"
                  >
                    {{ 'Send back' | t }}
                  </button>
                }
                <button
                  class="btn small ok"
                  type="button"
                  [disabled]="busy() || planMoved()"
                  (click)="approve()"
                >
                  {{ 'Approve the plan' | t }}
                </button>
              }
            </div>
          }
          @if (g.history?.length) {
            <details>
              <summary class="muted small">{{ 'History' | t }}</summary>
              @for (h of g.history; track $index) {
                <div class="small note">
                  <mc-time class="faint" [ms]="h.at" /> {{ h.by }} · {{ h.action }}
                  @if (h.detail) {
                    <span class="muted"> — {{ h.detail }}</span>
                  }
                </div>
              }
            </details>
          }
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .brief {
        white-space: pre-wrap;
        margin: 0;
        overflow-wrap: anywhere;
      }
      .ask,
      .from,
      .shared {
        margin: 0;
      }
      .moved {
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.4rem;
      }
      .moved p {
        margin: 0;
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .count {
        margin: 0.1rem 0 0.2rem;
      }
      .tasks {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      .tasks li + li {
        margin-top: 0.15rem;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        cursor: pointer;
        text-align: left;
      }
      .link:hover {
        text-decoration: underline;
      }
      .report {
        margin: 0;
      }
      .ruling {
        overflow-wrap: anywhere;
      }
      .ruling + .ruling {
        margin-top: 0.5rem;
      }
      .note {
        margin-top: 0.2rem;
        overflow-wrap: anywhere;
      }
      .actions {
        gap: 0.35rem;
      }
      .rule .stack {
        margin-top: 0.4rem;
      }
      .final {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      .final p,
      .finish p,
      .note {
        margin: 0;
      }
      .warn-line {
        color: var(--amber);
      }
      .order-line {
        margin: 0.2rem 0 0;
      }
      .check {
        display: flex;
        gap: 0.4rem;
        align-items: center;
      }
    `,
  ],
})
export class GoalSheetComponent {
  private api = inject(ApiService);
  protected readonly sharedLine = sharedWords;

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  readonly goal = input<TeamGoal | null>(null);
  /** The board's tasks: the goal's show here. */
  readonly allTasks = input<TeamTask[]>([]);
  /** The board's goals: what it comes after, and what it may. */
  readonly goals = input<TeamGoal[]>([]);
  readonly closed = output<void>();
  readonly changed = output<TeamGoal>();
  /** A task of the goal (or one a ruling was given on) was clicked. */
  readonly openTask = output<number>();
  /** A goal it comes after was clicked. */
  readonly openGoal = output<number>();

  protected readonly note = signal('');
  protected readonly decided = signal('');
  protected readonly why = signal('');
  protected readonly cost = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly decisions = signal<Decision[]>([]);
  protected readonly decisionsError = signal('');

  protected readonly heading = computed(() => {
    const g = this.goal();
    return g ? `#${g.id} ${g.title}` : tr('Goal');
  });
  protected readonly ended = computed(() => {
    const g = this.goal();
    return !g || goalEnded(g);
  });
  /** The lead asked the user to approve its plan. */
  protected readonly asked = computed(() => {
    const g = this.goal();
    return g?.status === 'planning' && !!g.askedAt;
  });
  protected readonly byUser = computed(() => this.team().approvals?.plan === 'user');
  /** What it waits for is the leading lead's to answer; you may as well. */
  protected readonly theirs = computed(() => {
    const g = this.goal();
    return !!g && asksLeader(this.team(), g);
  });
  /** What cancelling it asks first when another team waits for it, or works
   * on a task of it. */
  protected readonly ending = new LinksAsk();
  protected readonly tasks = computed(() => {
    const id = this.goal()?.id;
    return this.allTasks()
      .filter((t) => t.goalId === id)
      .sort((a, b) => a.id - b.id);
  });
  protected readonly progress = computed(() =>
    goalProgress(this.goal()?.id ?? -1, this.allTasks()),
  );
  /** Its finished work that waits for the lead's merge, and what waits
   * with it. */
  protected readonly mergesText = computed(() => {
    const g = this.goal();
    const ids = this.tasks()
      .filter(unmerged)
      .map((t) => t.id);
    if (!g || goalEnded(g) || !ids.length) return '';
    return tr(
      'The lead merges the work of {tasks}: what builds on it waits for that, and so do the checks, the final review and the close of this goal.',
      { tasks: tasksNamed(ids) },
    );
  });
  protected readonly ruling = computed(
    () => !!(this.decided().trim() && this.why().trim() && this.cost().trim()),
  );
  /** Its tasks (reviews aside) that have not ended. */
  protected readonly underWay = computed(() =>
    goalWorkUnderWay(this.goal()?.id ?? -1, this.allTasks()),
  );
  /** Mother Claude runs the checks on its whole change, or waits to. */
  protected readonly checksPending = computed(() => gatePending(this.goal()?.review?.gate));
  /** This round's checks on its whole change failed: the lead's fixes. */
  protected readonly checksFailed = computed(() => {
    const r = this.goal()?.review;
    const s = r?.gate?.state;
    return r?.state === 'changes' && (s === 'failed' || s === 'timedOut');
  });
  /** Your verdict in its final review may be given now. */
  protected readonly finalYours = computed(() => {
    const g = this.goal();
    return !!g && finalVerdictIsYours(g, this.allTasks());
  });
  /** Who gives the verdict at its final review's stage. */
  protected readonly finalWho = computed(() => {
    const s = this.goal()?.review?.at;
    return s ? reviewerWords(this.team(), s) : '';
  });
  /** The review task open at its final review's stage. */
  protected readonly finalChild = computed(() => {
    const id = this.goal()?.review?.at.child;
    return id === undefined ? undefined : this.allTasks().find((t) => t.id === id);
  });
  /** A verdict begun is for this round at this stage. */
  protected readonly finalKey = computed(() => {
    const g = this.goal();
    const r = g?.review;
    return `${g?.id}|${r?.openedAt}|${r?.state}|${r?.at.stage}`;
  });
  /** Its whole change can be read: its plan was approved where Mother
   * Claude kept the commit, or its final review opened. */
  protected readonly showsWork = computed(() => {
    const g = this.goal();
    return !!g && g.status !== 'planning' && (!!g.base || !!g.review);
  });
  /** Where the change is: a new round, the goal closing, or your reading
   * it again reads it again. */
  protected readonly workVersion = computed(() => {
    const g = this.goal();
    return g
      ? `${g.status}|${g.review?.openedAt ?? ''}|${g.review?.head ?? ''}|${this.readAgain()}`
      : '';
  });
  /** What the lead does once the final review approved the goal. */
  protected readonly finishStep = computed(() => {
    const l = this.team().ledBy;
    const handsOver = !!this.goal()?.from?.code && !!l && !l.gone;
    return finishWords(handsOver ? { finish: 'handOver' } : this.team().integration);
  });
  /** How many of the lead's questions wait for your answer. */
  protected readonly questionsWaiting = computed(() => {
    const g = this.goal();
    return g && !goalEnded(g) ? openQuestions(g).length : 0;
  });

  /** The goals it comes after, each as the board has it (none: no longer
   * there). */
  protected readonly afterGoals = computed(() =>
    (this.goal()?.after ?? []).map((id) => ({
      id,
      goal: this.goals().find((x) => x.id === id),
    })),
  );
  /** Where it stands in the order, in your words. */
  protected readonly order = computed(() => {
    const g = this.goal();
    return g ? orderLine(g, this.goals()) : '';
  });
  /** A goal it comes after was cancelled: its work cannot start. */
  protected readonly orderStuck = computed(() => {
    const g = this.goal();
    return !!g && goalWaits(g, this.goals()).cancelled.length > 0;
  });
  /** What it may come after: the board's other goals that were not
   * cancelled, and any it comes after already (to leave out). */
  protected readonly afterChoices = computed(() => {
    const g = this.goal();
    if (!g) return [];
    const now = g.after ?? [];
    return goalsInOrder(this.goals()).filter(
      (x) => x.id !== g.id && (x.status !== 'cancelled' || now.includes(x.id)),
    );
  });
  /** What it comes after as you set it here: its own list until you
   * change it (and again once the goal's list changes). */
  protected readonly afterPick = linkedSignal<string, number[]>({
    source: () => `${this.goal()?.id}|${(this.goal()?.after ?? []).join(',')}`,
    computation: () => [...(this.goal()?.after ?? [])],
  });
  protected readonly afterChanged = computed(() => {
    const now = [...(this.goal()?.after ?? [])].sort((a, b) => a - b);
    const picked = [...this.afterPick()].sort((a, b) => a - b);
    return now.join(',') !== picked.join(',');
  });

  /** The plan's revision when it was shown here: approving names it.
   * Kept while the plan changes, until you say you read it again. */
  protected readonly seenPlan = linkedSignal<{ id?: number; rev?: string }, string | undefined>({
    source: () => ({ id: this.goal()?.id, rev: this.goal()?.planRev }),
    computation: (now, before) =>
      before && before.source.id === now.id && before.value !== undefined ? before.value : now.rev,
  });
  /** Its plan changed since it was shown here. */
  protected readonly planMoved = computed(() => {
    const g = this.goal();
    const seen = this.seenPlan();
    return g?.status === 'planning' && !!seen && !!g.planRev && seen !== g.planRev;
  });

  /** The commit your final verdict names: where the change you read ended
   * (its diff, once read), else the team's branch when its round opened. */
  protected readonly seenHead = linkedSignal<{ key: string; head?: string }, string | undefined>({
    source: () => ({ key: this.finalKey(), head: this.goal()?.review?.head }),
    computation: (now, before) =>
      before && before.source.key === now.key && before.value !== undefined
        ? before.value
        : now.head,
  });
  /** Where the team's branch is, when a verdict was refused because it
   * moved on from the change you read. */
  protected readonly branchHead = linkedSignal<string, string | undefined>({
    source: this.finalKey,
    computation: () => undefined,
  });
  /** The branch moved on from the change you read. */
  protected readonly finalMoved = computed(() => {
    const now = this.branchHead();
    return !!now && now !== this.seenHead();
  });
  protected readonly finalBlocked = computed(() =>
    this.finalMoved()
      ? tr('Read it again first: the team’s branch moved on while you were looking.')
      : '',
  );
  /** Read again: what the change's diff shows starts again from it. */
  private readonly readAgain = signal(0);

  /** Your verdict in the goal's final review, on the change as you read it.
   * Refused because the branch moved on: where it is now, the verdict kept
   * as typed. */
  protected readonly sendVerdict = async (draft: VerdictDraft): Promise<boolean> => {
    const g = this.goal();
    if (!g) return true;
    const team = this.team().id;
    const head = this.seenHead();
    try {
      this.changed.emit(
        await this.api.reviewTeamGoal(team, g.id, head ? { ...draft, head } : draft),
      );
      return true;
    } catch (e) {
      if (!movedOn(e)) throw e;
      const now = (await this.api.getGoalDiff(team, g.id, { max: 0 })).head;
      // The board saw it move where this page cannot: say it as it came.
      if (!now || now === head) throw e;
      this.branchHead.set(now);
      return false;
    }
  };

  constructor() {
    // The rulings, read again when the sheet opens or the goal changes.
    effect(() => {
      const g = this.goal();
      if (!this.open() || !g) {
        this.loadedFor = '';
        return;
      }
      void this.loadDecisions(g.id, g.updatedAt);
    });
    effect(() => {
      if (!this.open()) return;
      this.error.set('');
      this.ending.clear();
    });
  }

  private loadedFor = '';

  private async loadDecisions(goal: number, at: number): Promise<void> {
    const key = `${goal}@${at}`;
    if (this.loadedFor === key) return;
    this.loadedFor = key;
    try {
      const r = await this.api.getTeamDecisions(this.team().id, { goal });
      if (this.loadedFor !== key) return;
      this.decisions.set(r.decisions);
      this.decisionsError.set('');
    } catch (e) {
      if (this.loadedFor !== key) return;
      this.decisions.set([]);
      this.decisionsError.set(describeError(e).text);
    }
  }

  protected tone(g: TeamGoal): string {
    return goalTone(g, this.team());
  }

  protected statusLabel(g: TeamGoal): string {
    return goalStatusLabel(g, this.team());
  }

  protected finishedText(f: GoalFinished): string {
    return finishedWords(f);
  }

  protected pushedText(f: GoalFinished): string {
    return pushedWords(f);
  }

  protected toggleAfter(id: number): void {
    this.afterPick.update((a) => (a.includes(id) ? a.filter((x) => x !== id) : [...a, id]));
  }

  /** What it comes after, as you set it: the whole list. */
  protected async saveAfter(): Promise<void> {
    if (!this.afterChanged()) return;
    await this.patch({ after: [...this.afterPick()].sort((a, b) => a - b) });
  }

  protected toMerge(t: TeamTask): boolean {
    return unmerged(t);
  }

  protected taskStatus(t: TeamTask): string {
    const known = STATUS_LABELS[t.status];
    return known ? tr(known) : t.status;
  }

  protected async patch(patch: GoalPatch): Promise<boolean> {
    const g = this.goal();
    if (!g || this.busy()) return false;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.updateTeamGoal(this.team().id, g.id, patch));
      return true;
    } catch (e) {
      const again = () => void this.patch({ ...patch, confirmLinks: true });
      if (!this.ending.asked(e, 'goal', again)) this.error.set(describeError(e).text);
      return false;
    } finally {
      this.busy.set(false);
    }
  }

  /** Approve the plan as it was shown here. Refused because it changed:
   * the goal as it is now, and the notice says so. */
  protected async approve(): Promise<void> {
    const g = this.goal();
    if (!g || this.busy() || this.planMoved()) return;
    const team = this.team().id;
    const planRev = this.seenPlan();
    this.busy.set(true);
    this.error.set('');
    try {
      const patch: GoalPatch = { status: 'active', ...(planRev ? { planRev } : {}) };
      this.changed.emit(await this.api.updateTeamGoal(team, g.id, patch));
    } catch (e) {
      if (movedOn(e)) {
        const now = await this.api.getTeamGoal(team, g.id).catch(() => null);
        if (now) this.changed.emit(now);
        // The notice says it, once the goal shows its new revision.
        if (now?.planRev && now.planRev !== planRev) return;
      }
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  /** You read the plan again: approving is for it as it is now. */
  protected readPlanAgain(): void {
    this.seenPlan.set(this.goal()?.planRev);
  }

  /** You read the change again: your verdict is on it as it is now, and
   * its diff, when shown, is read again. */
  protected readChangeAgain(): void {
    const now = this.branchHead();
    if (now) this.seenHead.set(now);
    this.branchHead.set(undefined);
    this.readAgain.update((n) => n + 1);
  }

  /** The change's diff was read: your verdict is on what it showed. */
  protected changeRead(d: WorkDiff): void {
    if (!d.head) return;
    this.seenHead.set(d.head);
    if (this.branchHead() === d.head) this.branchHead.set(undefined);
  }

  protected short(commit: string | undefined): string {
    return shortCommit(commit);
  }

  protected async sendBack(): Promise<void> {
    const g = this.goal();
    const note = this.note().trim();
    if (!g || !note || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.sendBackTeamGoal(this.team().id, g.id, note));
      this.note.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected async rule(): Promise<void> {
    const ok = await this.patch({
      ruling: {
        decided: this.decided().trim(),
        why: this.why().trim(),
        costIfWrong: this.cost().trim(),
      },
    });
    if (!ok) return;
    for (const s of [this.decided, this.why, this.cost]) s.set('');
  }

  protected async cancel(): Promise<void> {
    if (!confirm(tr('Cancel this goal? Its tasks that have not ended are cancelled with it.'))) {
      return;
    }
    await this.patch({ status: 'cancelled' });
  }
}
