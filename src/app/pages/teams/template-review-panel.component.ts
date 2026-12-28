import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';

import { taskClassLabel } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  BY_LEAD,
  BY_USER,
  DEFAULT_MAX_ROUNDS,
  Integration,
  MAX_STAGES,
  ROUNDS_MAX,
  ReviewStage,
  STAGE_FOCUS_MAX,
  STAGE_ID_MAX,
  TASK_CLASSES,
  parseGlobs,
} from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { TemplateEditor } from './template-editor';
import {
  addStage,
  kindsOf,
  leadOf,
  moveStage,
  removeStage,
  roleOf,
  rolesOf,
  setMaxRounds,
  stageWho,
  stagesOf,
  titleOf,
  updateIntegration,
  updateStage,
} from './template-graph';

const str = (v: unknown) => (typeof v === 'string' ? v : '');
const strs = (v: unknown) =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
const value = (e: Event) => (e.target as HTMLInputElement).value;
const checked = (e: Event) => (e.target as HTMLInputElement).checked;

/** The classes a stage may review: every one but `review` (a review is never
 * reviewed itself). */
const STAGE_CLASSES = TASK_CLASSES.filter((c) => c !== 'review');

/**
 * The template sheet's panel for the review node (docs/TEAMS.md "Review
 * stages"): the stages a worker's finished task goes through in turn — who
 * reviews each (a role, any role of a kind, the lead, you), what it looks
 * at and which tasks it takes — and the rounds a task gets from its role's
 * conversation before a new session takes it.
 */
@Component({
  selector: 'mc-template-review-panel',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    <div class="head">
      <mc-icon class="review-ico" name="check" [size]="16" />
      <h3>{{ 'Review' | t }}</h3>
    </div>
    <p class="intro">
      {{
        'A worker’s finished task goes through these stages in turn, and the team cannot skip one: whoever reviews a stage reads the task’s diff, then approves it or sends it back with findings. The role that did the work never reviews it: there, the lead does.'
          | t
      }}
    </p>
    @for (i of generalIssues(); track $index) {
      <p
        class="notice small"
        [class.error]="i.level === 'error'"
        [class.warn]="i.level !== 'error'"
      >
        {{ i.message }}
      </p>
    }
    @if (!stages().length) {
      <p class="muted small">
        {{ 'No stages: a finished task is reviewed as Merge says.' | t }}
      </p>
    }
    <ol class="stages">
      @for (s of stages(); track $index; let n = $index, first = $first, last = $last) {
        <li class="stage" [attr.data-stage]="n">
          <div class="stage-head">
            <span class="num" aria-hidden="true">{{ n + 1 }}</span>
            <strong class="who">{{ who(s.by) }}</strong>
            @if (ed.editable()) {
              <button
                class="btn ghost small icon-only up"
                type="button"
                [disabled]="first"
                [attr.aria-label]="'Move stage {n} up' | t: { n: n + 1 }"
                [title]="'Earlier||a stage’s place' | t"
                (click)="move(n, -1)"
              >
                <mc-icon name="arrowDown" [size]="14" />
              </button>
              <button
                class="btn ghost small icon-only"
                type="button"
                [disabled]="last"
                [attr.aria-label]="'Move stage {n} down' | t: { n: n + 1 }"
                [title]="'Later||a stage’s place' | t"
                (click)="move(n, 1)"
              >
                <mc-icon name="arrowDown" [size]="14" />
              </button>
              <button
                class="btn ghost small icon-only danger"
                type="button"
                [attr.aria-label]="'Remove stage {n}' | t: { n: n + 1 }"
                [title]="'Remove this stage' | t"
                (click)="remove(n)"
              >
                <mc-icon name="trash" [size]="14" />
              </button>
            }
          </div>
          @for (i of issuesOf(n); track $index) {
            <p
              class="notice small"
              [class.error]="i.level === 'error'"
              [class.warn]="i.level !== 'error'"
            >
              {{ i.message }}
            </p>
          }
          <label class="field">
            <span class="lbl">{{ 'Reviewed by' | t }}</span>
            <select
              [name]="'stage-by-' + n"
              [disabled]="!ed.editable()"
              (change)="set(n, { by: value($event) })"
            >
              @for (r of workers(); track r.id) {
                <option [value]="r.id" [selected]="s.by === r.id">{{ r.title }}</option>
              }
              @for (k of kinds(); track k) {
                <option [value]="k" [selected]="s.by === k">
                  {{ 'Any {kind}' | t: { kind: k } }}
                </option>
              }
              <option [value]="byLead" [selected]="s.by === byLead">{{ leadWords() }}</option>
              <option [value]="byUser" [selected]="s.by === byUser">{{ 'You' | t }}</option>
              @if (!known(s.by)) {
                <option [value]="str(s.by)" selected>{{ str(s.by) || '—' }}</option>
              }
            </select>
            <span class="field-hint">{{ byHint(s.by) }}</span>
          </label>
          <label class="field">
            <span class="lbl">{{ 'What it looks at' | t }}</span>
            <textarea
              [name]="'stage-focus-' + n"
              rows="2"
              [attr.maxlength]="focusMax"
              [placeholder]="'Does the change do what its task asks, and nothing more?' | t"
              [value]="str(s.focus)"
              [readOnly]="!ed.editable()"
              (input)="set(n, { focus: value($event) || undefined })"
            ></textarea>
          </label>
          <label class="check">
            <input
              type="checkbox"
              [name]="'stage-final-' + n"
              [checked]="s.finalOnly === true"
              [disabled]="!ed.editable()"
              (change)="setFinalOnly(n, checked($event))"
            />
            <span>{{ 'Only a goal’s final review' | t }}</span>
          </label>
          <span class="field-hint">{{
            s.finalOnly
              ? ('It tries the whole change once, when the goal’s work has ended: no task goes through it.'
                | t)
              : ('Off: every task it takes, and each goal’s final review.' | t)
          }}</span>
          <fieldset class="classes">
            <legend class="lbl">
              {{ s.finalOnly ? ('Goals it is for' | t) : ('Tasks it reviews' | t) }}
            </legend>
            @for (c of classes; track c) {
              <label class="chip">
                <input
                  type="checkbox"
                  [name]="'stage-class-' + n + '-' + c"
                  [checked]="hasClass(s, c)"
                  [disabled]="!ed.editable()"
                  (change)="toggleClass(n, s, c, checked($event))"
                />
                <span>{{ className(c) }}</span>
              </label>
            }
          </fieldset>
          <span class="field-hint">{{ classesHint(s) }}</span>
          @if (s.finalOnly !== true) {
            <label class="field">
              <span class="lbl">{{ 'Only when these files change' | t }}</span>
              <textarea
                class="mono"
                [name]="'stage-paths-' + n"
                rows="2"
                spellcheck="false"
                autocapitalize="off"
                placeholder="server/auth/**"
                [value]="globsText(s.paths)"
                [readOnly]="!ed.editable()"
                (change)="setGlobs(n, value($event))"
              ></textarea>
              <span class="field-hint">{{
                'One glob per line, from the role’s folder: the stage takes a task only when it changed one of these files (or Mother Claude could not read what it changed). Empty: every task. A goal’s final review goes through every stage.'
                  | t
              }}</span>
            </label>
          }
          <label class="field">
            <span class="lbl">{{ 'Id' | t }}</span>
            <input
              class="mono"
              [name]="'stage-id-' + n"
              spellcheck="false"
              autocapitalize="off"
              [attr.maxlength]="idMax"
              [value]="str(s.id)"
              [readOnly]="!ed.editable()"
              (input)="set(n, { id: value($event).trim() })"
            />
          </label>
        </li>
      }
    </ol>
    @if (ed.editable()) {
      <div class="row">
        <button
          class="btn small"
          type="button"
          name="add-stage"
          [disabled]="stages().length >= maxStages"
          (click)="add()"
        >
          <mc-icon name="plus" [size]="13" /> {{ 'Add a stage' | t }}
        </button>
      </div>
      <span class="field-hint">{{
        stages().length >= maxStages
          ? ('A template has at most {n} stages.' | t: { n: maxStages })
          : ('Or drag from a role’s dot to Review.' | t)
      }}</span>
    }
    @if (partial()) {
      <label class="check">
        <input
          type="checkbox"
          name="merge-review"
          [checked]="integ().review !== false"
          [disabled]="!ed.editable()"
          (change)="integrate({ review: checked($event) })"
        />
        <span>{{ 'The lead reviews the tasks no stage takes' | t }}</span>
      </label>
      <span class="field-hint">{{ 'Off: such a task is done at once.' | t }}</span>
    }
    <label class="field">
      <span class="lbl">{{ 'Rounds before a new session' | t }}</span>
      <input
        type="number"
        name="max-rounds"
        min="1"
        [attr.max]="roundsMax"
        step="1"
        [placeholder]="defaultRounds"
        [value]="rounds()"
        [readOnly]="!ed.editable()"
        (change)="setRounds(value($event))"
      />
      <span class="field-hint">{{
        'Sent back this many times, a task goes to a new session of its role, on a stronger model unless you chose the role’s; sent back twice more, the lead rules on it.'
          | t
      }}</span>
    </label>
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.65rem;
        min-width: 0;
      }
      .head,
      .stage-head {
        display: flex;
        align-items: center;
        gap: 0.45rem;
      }
      h3 {
        margin: 0;
      }
      .review-ico {
        color: var(--blue);
      }
      .intro,
      .notice,
      p.muted {
        margin: 0;
      }
      .intro {
        font-size: 0.85rem;
        color: var(--muted);
        line-height: 1.45;
      }
      .lbl {
        font-size: 0.72rem;
        font-weight: 600;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .stages {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        margin: 0;
        padding: 0;
        list-style: none;
      }
      .stage {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        min-width: 0;
        padding: 0.55rem 0.65rem;
        border: 1px solid var(--border);
        border-left: 3px solid var(--blue);
        border-radius: var(--radius);
      }
      .num {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        flex: 0 0 auto;
        width: 1.3rem;
        height: 1.3rem;
        border-radius: 50%;
        background: var(--blue-soft);
        color: var(--blue);
        font-size: 0.75rem;
        font-weight: 700;
      }
      .who {
        flex: 1;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .up mc-icon {
        transform: rotate(180deg);
      }
      .danger {
        color: var(--red);
      }
      .classes {
        display: flex;
        flex-wrap: wrap;
        gap: 0.3rem 0.5rem;
        margin: 0;
        padding: 0;
        border: 0;
        min-width: 0;
      }
      .classes legend {
        margin-bottom: 0.35rem;
      }
      .chip {
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        padding: 0.15rem 0.55rem 0.15rem 0.4rem;
        border: 1px solid var(--border);
        border-radius: 1rem;
        font-size: 0.8rem;
      }
      .check {
        display: inline-flex;
        align-items: center;
        gap: 0.45rem;
        font-size: 0.88rem;
        cursor: pointer;
      }
    `,
  ],
})
export class TemplateReviewPanelComponent {
  protected readonly ed = inject(TemplateEditor);
  protected readonly classes = STAGE_CLASSES;
  protected readonly maxStages = MAX_STAGES;
  protected readonly focusMax = STAGE_FOCUS_MAX;
  protected readonly idMax = STAGE_ID_MAX;
  protected readonly roundsMax = ROUNDS_MAX;
  protected readonly defaultRounds = String(DEFAULT_MAX_ROUNDS);
  protected readonly byLead = BY_LEAD;
  protected readonly byUser = BY_USER;
  protected readonly str = str;
  protected readonly strs = strs;
  protected readonly value = value;
  protected readonly checked = checked;

  private readonly t = this.ed.template;
  protected readonly stages = computed(() => stagesOf(this.t()));
  protected readonly integ = computed<Integration>(() => {
    const i = this.t().integration;
    return i && typeof i === 'object' ? i : {};
  });
  /** The roles that may review a stage by name: every one but the lead,
   * who reviews as "the lead". */
  protected readonly workers = computed(() =>
    rolesOf(this.t())
      .filter((r) => r.lead !== true)
      .map((r) => ({ id: r.id, title: titleOf(this.t(), r.id) })),
  );
  protected readonly kinds = computed(() => kindsOf(this.t()));
  /** "Lead, the lead": the lead by its title. */
  protected readonly leadWords = computed(() => {
    const lead = leadOf(this.t());
    return lead ? tr('{role}, the lead', { role: titleOf(this.t(), lead.id) }) : tr('The lead');
  });
  /** Some stage takes only some classes, or every one is for the final
   * review alone: the other tasks are reviewed as `integration.review`
   * says. */
  protected readonly partial = computed(() => {
    const onTasks = this.stages().filter((s) => s.finalOnly !== true);
    return this.stages().length > 0 && onTasks.length === 0
      ? true
      : onTasks.some((s) => strs(s.classes).length);
  });
  protected readonly rounds = computed(() => {
    const r = this.t().review;
    const n = r && typeof r === 'object' ? r.maxRounds : undefined;
    return typeof n === 'number' ? String(n) : '';
  });
  /** The review's problems that are not one stage's. */
  protected readonly generalIssues = computed(() =>
    this.ed.issues().filter((i) => i.target.kind === 'review' && i.target.stage === undefined),
  );

  protected issuesOf(n: number) {
    return this.ed.issues().filter((i) => i.target.kind === 'review' && i.target.stage === n);
  }

  protected who(by: unknown): string {
    return stageWho(this.t(), by) || tr('Nobody yet');
  }

  /** Whether the select offers `by` itself. */
  protected known(by: unknown): boolean {
    const b = str(by);
    if (b === BY_LEAD || b === BY_USER) return true;
    return this.workers().some((r) => r.id === b) || this.kinds().includes(b);
  }

  /** What reviewing at a stage by `by` means. */
  protected byHint(by: unknown): string {
    const b = str(by);
    if (b === BY_LEAD) return tr('The lead reads the task’s diff and gives the verdict.');
    if (b === BY_USER) {
      return tr(
        'You give the verdict on the task’s sheet, here or on your phone; the task waits for you.',
      );
    }
    if (roleOf(this.t(), b)) {
      return tr('{role} reviews every task but its own: there, the lead does.', {
        role: titleOf(this.t(), b),
      });
    }
    if (this.kinds().includes(b)) {
      return tr('Any role of this kind but the one that did the work.');
    }
    return '';
  }

  protected className(c: string): string {
    return taskClassLabel(c);
  }

  protected hasClass(s: ReviewStage, c: string): boolean {
    return strs(s.classes).includes(c);
  }

  protected toggleClass(n: number, s: ReviewStage, c: string, on: boolean): void {
    const now = strs(s.classes);
    const list = on ? [...now.filter((x) => x !== c), c] : now.filter((x) => x !== c);
    this.set(n, { classes: list.length ? list : undefined });
  }

  /** What the ticked classes choose: tasks, or for a stage of the final
   * review alone the goals with such work. */
  protected classesHint(s: ReviewStage): string {
    const some = strs(s.classes).length > 0;
    if (s.finalOnly === true) {
      return some
        ? tr('Only a goal with work of these classes, or with work without a class.')
        : tr('None ticked: every goal. Tick the work a tester needs to have something to try.');
    }
    return some
      ? tr('Only tasks of these classes; a task without a class is of class Other.')
      : tr('None ticked: every task.');
  }

  /** For a goal's final review alone: which tasks it takes is then no
   * question. */
  protected setFinalOnly(n: number, on: boolean): void {
    this.set(
      n,
      on ? { finalOnly: true, classes: undefined, paths: undefined } : { finalOnly: undefined },
    );
  }

  /** Globs as typed: one per line. */
  protected globsText(v: unknown): string {
    return strs(v).join('\n');
  }

  protected setGlobs(n: number, text: string): void {
    const list = parseGlobs(text);
    this.set(n, { paths: list.length ? list : undefined });
  }

  protected set(n: number, patch: Partial<ReviewStage>): void {
    this.ed.apply(updateStage(this.t(), n, patch));
  }

  /** A new last stage: by a worker of the template that changes nothing and
   * reviews no stage yet, else by the lead (or you, when the lead does). */
  protected add(): void {
    const t = this.t();
    const taken = new Set(this.stages().map((s) => str(s.by)));
    const reader = rolesOf(t).find(
      (r) => r.lead !== true && r.readOnly === true && !taken.has(r.id),
    );
    const by = reader?.id ?? (taken.has(BY_LEAD) ? BY_USER : BY_LEAD);
    this.ed.apply(addStage(t, by));
  }

  protected move(n: number, by: -1 | 1): void {
    this.ed.apply(moveStage(this.t(), n, by));
  }

  /** Remove the stage at `n`; the last one asks first (the review node goes
   * with it). */
  protected remove(n: number): void {
    if (this.stages().length === 1) {
      const ask = tr('Remove the last stage? Finished tasks are then reviewed as Merge says.');
      if (!confirm(ask)) return;
    }
    this.ed.apply(removeStage(this.t(), n));
    if (!this.stages().length) this.ed.select({ kind: 'merge' });
  }

  protected integrate(p: Partial<Integration>): void {
    this.ed.apply(updateIntegration(this.t(), p));
  }

  protected setRounds(v: string): void {
    const n = v.trim() === '' ? NaN : Number(v);
    this.ed.apply(setMaxRounds(this.t(), Number.isFinite(n) ? Math.round(n) : undefined));
  }
}
