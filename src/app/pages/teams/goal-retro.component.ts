import { Component, computed, effect, inject, input, signal, untracked } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { estimateNoteText, onChatGpt } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { GoalRetrospective, RoleRetro, TeamGoal, goalEnded } from '../../core/teams';
import { formatCountdown, formatUsd } from '../../shared/util';
import { GoalTimeComponent } from './goal-time.component';

/** The sentence the server flags a role with, read back into its numbers so
 * it is shown in the person's language (`retro::RoleRetro.flag`). */
const FLAG =
  /^Sent back on (\d+) of its (\d+) reviewed tasks; the rest of the team on (\d+) of (\d+)\.$/;

/** A role's flag in the person's language; the server's words when they are
 * not the sentence this version knows. */
export function flagLine(r: RoleRetro): string {
  const m = FLAG.exec(r.flag ?? '');
  if (!m) return r.flag ?? '';
  return tr('Sent back on {s} of its {n} reviewed tasks; the rest of the team on {so} of {no}.', {
    s: m[1],
    n: m[2],
    so: m[3],
    no: m[4],
  });
}

/**
 * How a goal went (`GET …/goals/{goal}/retrospective`): its tasks, the
 * ones accepted at their first review, the send-backs by stage, failed
 * checks, new sessions, rulings, how often it needed you, its time and
 * where that went, its cost, and a role whose record is clearly worse than the rest of the
 * team's. Computed by the server at each read: read again whenever the goal
 * changes, never kept.
 */
@Component({
  selector: 'mc-goal-retro',
  imports: [GoalTimeComponent, TPipe],
  template: `
    <div class="field-label">{{ ended() ? ('How it went' | t) : ('How it goes so far' | t) }}</div>
    @if (error()) {
      <p class="small muted retro-error">
        {{ 'How it went could not be read: {error}' | t: { error: error() } }}
      </p>
    } @else if (retro(); as r) {
      <dl class="facts small">
        <dt>{{ 'Tasks' | t }}</dt>
        <dd>{{ tasksLine(r) }}</dd>
        @if (r.reviewed) {
          <dt>{{ 'First review' | t }}</dt>
          <dd>
            {{ '{n} of {m} accepted at their first review' | t: { n: r.firstPass, m: r.reviewed } }}
          </dd>
        }
        @if (r.sentBack.length) {
          <dt>{{ 'Sent back' | t }}</dt>
          <dd>{{ sentBackLine(r) }}</dd>
        }
        @if (r.checksFailed || r.wholeFailed) {
          <dt>{{ 'Failed checks' | t }}</dt>
          <dd>{{ checksLine(r) }}</dd>
        }
        @if (r.freshSessions) {
          <dt>{{ 'New sessions' | t }}</dt>
          <dd>{{ r.freshSessions }}</dd>
        }
        @if (r.rulings) {
          <dt>{{ 'Rulings' | t }}</dt>
          <dd>{{ r.rulings }}</dd>
        }
        <dt>{{ 'Needed you' | t }}</dt>
        <dd class="needed">{{ neededLine(r) }}</dd>
        <dt>{{ 'Time' | t }}</dt>
        <dd>{{ time(r) }}</dd>
        @if (r.cost; as c) {
          <dt>{{ 'Est. cost' | t }}</dt>
          <dd>
            {{ usd(c.costUsd) }}
            @if (theirs(c); as what) {
              <span class="muted small">+ {{ what }}</span>
            }
          </dd>
        }
      </dl>
      @if (r.time; as spent) {
        <mc-goal-time [time]="spent" [roles]="titles()" />
      }
      @if (r.roles.length) {
        <div class="table-wrap">
          <table class="roles small">
            <thead>
              <tr>
                <th scope="col">{{ 'Role' | t }}</th>
                <th scope="col" class="n">{{ 'Tasks' | t }}</th>
                <th scope="col" class="n">{{ 'Sent back' | t }}</th>
                @if (r.time) {
                  <th scope="col" class="n">{{ 'Worked' | t }}</th>
                  <th scope="col" class="n">{{ 'Waited' | t }}</th>
                }
              </tr>
            </thead>
            <tbody>
              @for (x of r.roles; track x.role) {
                <tr [attr.data-role]="x.role" [class.flagged]="!!x.flag">
                  <th scope="row">{{ x.title }}</th>
                  <td class="n">{{ x.tasks }}</td>
                  <td class="n">{{ x.sentBack }}</td>
                  @if (r.time) {
                    <td class="n">{{ took(x.workedMs ?? 0) }}</td>
                    <td class="n">{{ took(x.waitedMs ?? 0) }}</td>
                  }
                </tr>
                @if (x.flag) {
                  <tr class="flag" [attr.data-flag]="x.role">
                    <td [attr.colspan]="r.time ? 5 : 3">{{ flag(x) }}</td>
                  </tr>
                }
              }
            </tbody>
          </table>
        </div>
      }
      @if (r.cost) {
        <p class="faint small">{{ note(r) }}</p>
      }
    } @else {
      <p class="muted small">{{ 'Loading…' | t }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
      }
      .facts {
        display: grid;
        grid-template-columns: max-content 1fr;
        gap: 0.2rem 0.75rem;
        margin: 0;
      }
      .facts dt {
        color: var(--muted);
      }
      .facts dd {
        margin: 0;
        overflow-wrap: anywhere;
      }
      .roles {
        width: 100%;
        border-collapse: collapse;
      }
      .roles th,
      .roles td {
        text-align: left;
        padding: 0.2rem 0.4rem 0.2rem 0;
      }
      .roles .n {
        text-align: right;
      }
      .flagged th {
        color: var(--warn, inherit);
      }
      .flag td {
        color: var(--muted);
        padding-top: 0;
      }
      p {
        margin: 0;
      }
    `,
  ],
})
export class GoalRetroComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<string>();
  readonly goal = input.required<TeamGoal>();

  protected readonly retro = signal<GoalRetrospective | null>(null);
  protected readonly error = signal('');
  protected readonly ended = computed(() => goalEnded(this.goal()));
  protected readonly usd = formatUsd;
  protected readonly theirs = onChatGpt;
  protected readonly flag = flagLine;
  protected readonly took = formatCountdown;
  protected readonly titles = computed(() =>
    Object.fromEntries((this.retro()?.roles ?? []).map((r) => [r.role, r.title])),
  );

  /** The read each change of the goal asks for; an older one's answer is
   * dropped. */
  private asked = 0;
  /** The goal's change the shown answer is of. */
  private shown = '';

  constructor() {
    effect(() => {
      const team = this.team();
      const g = this.goal();
      const key = `${g.id}@${g.updatedAt}`;
      untracked(() => void this.load(team, g.id, key));
    });
  }

  private async load(team: string, goal: number, key: string): Promise<void> {
    if (key === this.shown) return;
    this.shown = key;
    const n = ++this.asked;
    try {
      const r = await this.api.goalRetrospective(team, goal);
      if (n !== this.asked) return;
      this.retro.set(r);
      this.error.set('');
    } catch (e) {
      if (n !== this.asked) return;
      this.shown = '';
      this.error.set(describeError(e).text);
    }
  }

  protected tasksLine(r: GoalRetrospective): string {
    const t = r.tasks;
    const parts = [tr('{done} of {total} done', { done: t.done, total: t.total })];
    if (t.failed) parts.push(tr('failed: {n}', { n: t.failed }));
    if (t.cancelled) parts.push(tr('cancelled: {n}', { n: t.cancelled }));
    if (t.open) parts.push(tr('open: {n}', { n: t.open }));
    return parts.join(', ');
  }

  protected sentBackLine(r: GoalRetrospective): string {
    return r.sentBack
      .map((s) =>
        s.stage
          ? tr('at {stage}: {n}', { stage: s.stage, n: s.count })
          : tr('in review: {n}', { n: s.count }),
      )
      .join(', ');
  }

  protected checksLine(r: GoalRetrospective): string {
    const parts: string[] = [];
    if (r.checksFailed) parts.push(tr('on its tasks: {n}', { n: r.checksFailed }));
    if (r.wholeFailed) parts.push(tr('on the whole change: {n}', { n: r.wholeFailed }));
    return parts.join(', ');
  }

  protected neededLine(r: GoalRetrospective): string {
    const y = r.neededYou;
    if (!y.total) return tr('never');
    const parts: string[] = [];
    if (y.plans) parts.push(tr('plan approvals: {n}', { n: y.plans }));
    if (y.questions) parts.push(tr('questions: {n}', { n: y.questions }));
    if (y.taskQuestions) parts.push(tr('task questions: {n}', { n: y.taskQuestions }));
    if (y.verdicts) parts.push(tr('verdicts: {n}', { n: y.verdicts }));
    if (y.rulings) parts.push(tr('rulings: {n}', { n: y.rulings }));
    return `${y.total} (${parts.join(', ')})`;
  }

  protected time(r: GoalRetrospective): string {
    return formatCountdown(r.minutes * 60_000);
  }

  protected note(r: GoalRetrospective): string {
    return estimateNoteText(r.estimateNote);
  }
}
