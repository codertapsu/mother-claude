import { Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  ANSWER_MAX,
  AnswerBody,
  GoalQuestion,
  TeamGoal,
  goalEnded,
  questionOpen,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/**
 * The lead's questions on a goal (docs/TEAMS.md "Questions on a goal"):
 * each that waits for your answer, with what its answer changes, its
 * options (the one the lead recommends marked; one or several picked) and a
 * field for your own words where it takes them; then what was agreed: each
 * answered question with your answer, and the ones the lead withdrew. A
 * phone answers each the same way. Answered, the goal comes back as it is
 * now (`changed`), and the lead hears it.
 */
@Component({
  selector: 'mc-goal-questions',
  imports: [FormsModule, TimeAgoComponent, TPipe],
  template: `
    @if (waiting().length) {
      <div class="questions">
        <div class="field-label">{{ 'The lead asks you' | t }}</div>
        @for (q of waiting(); track q.id) {
          <div class="card question" [attr.data-question]="q.id">
            <p class="text">{{ q.text }}</p>
            @if (q.why) {
              <p class="small muted why">{{ 'What it changes: {why}' | t: { why: q.why } }}</p>
            }
            @if (q.options?.length) {
              <div
                class="options"
                role="group"
                [attr.aria-label]="q.multi ? ('Pick one or more' | t) : ('Pick one' | t)"
              >
                @for (o of q.options; track $index) {
                  <button
                    class="option"
                    type="button"
                    [class.picked]="isPicked(q.id, $index + 1)"
                    [attr.aria-pressed]="isPicked(q.id, $index + 1)"
                    [disabled]="busy() !== null"
                    (click)="pick(q, $index + 1)"
                  >
                    <span>{{ o }}</span>
                    @if (q.recommended === $index + 1) {
                      {{ ' ' }}<span class="badge info rec">{{ 'recommended' | t }}</span>
                    }
                  </button>
                }
              </div>
              @if (q.multi) {
                <p class="small faint hint">{{ 'Pick one or more.' | t }}</p>
              }
            }
            @if (takesText(q)) {
              <label class="field">
                <span class="field-label">{{
                  q.options?.length ? ('Or in your words' | t) : ('Your answer' | t)
                }}</span>
                <textarea
                  rows="2"
                  [attr.name]="'answer-' + q.id"
                  [attr.maxlength]="answerMax"
                  [disabled]="busy() !== null"
                  [ngModel]="textOf(q.id)"
                  (ngModelChange)="setText(q.id, $event)"
                ></textarea>
              </label>
            }
            @if (errors()[q.id]; as e) {
              <p class="notice error" role="alert">{{ e }}</p>
            }
            <div class="row foot">
              <span class="small faint"
                >{{ 'asked by {who}' | t: { who: q.askedBy } }} · <mc-time [ms]="q.askedAt"
              /></span>
              <span class="spacer"></span>
              <button
                class="btn small primary"
                type="button"
                [disabled]="busy() !== null || !ready(q)"
                (click)="answer(q)"
              >
                {{ busy() === q.id ? ('Answering…' | t) : ('Answer' | t) }}
              </button>
            </div>
          </div>
        }
      </div>
    }
    @if (agreed().length) {
      <div class="agreed">
        <div class="field-label">{{ 'What was agreed' | t }}</div>
        @for (q of agreed(); track q.id) {
          <div class="small item" [attr.data-question]="q.id">
            <div class="text">{{ q.text }}</div>
            @if (q.answer; as a) {
              <div class="answer">
                @for (n of a.picked ?? []; track n) {
                  <span class="badge ok">{{ optionText(q, n) }}</span>{{ ' ' }}
                }
                @if (a.text) {
                  <span class="said">{{ a.text }}</span>
                }
              </div>
              <div class="faint">{{ a.by }} · <mc-time [ms]="a.at" /></div>
            } @else if (q.withdrawnAt !== undefined) {
              <div class="muted">{{ 'The lead withdrew it.' | t }}</div>
            } @else {
              <div class="muted">{{ 'Not answered before the goal ended.' | t }}</div>
            }
          </div>
        }
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      .questions,
      .agreed {
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
      }
      .question {
        margin: 0;
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
      }
      .question p {
        margin: 0;
      }
      .text {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .options {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .option {
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
        max-width: 100%;
        min-height: var(--btn-h);
        padding: 0.3rem 0.7rem;
        border: 1px solid var(--border);
        border-radius: 999px;
        background: var(--panel-2);
        color: inherit;
        font: inherit;
        text-align: left;
        cursor: pointer;
        overflow-wrap: anywhere;
      }
      .option:hover:not(:disabled) {
        border-color: var(--accent);
      }
      .option.picked {
        border-color: var(--accent);
        background: var(--accent-soft);
        font-weight: 600;
      }
      .option:disabled {
        cursor: default;
        opacity: 0.7;
      }
      .rec {
        font-weight: 400;
      }
      .foot {
        gap: 0.35rem;
      }
      .item + .item {
        margin-top: 0.35rem;
      }
      .answer {
        margin-top: 0.15rem;
        overflow-wrap: anywhere;
      }
      .said {
        white-space: pre-wrap;
      }
    `,
  ],
})
export class GoalQuestionsComponent {
  private api = inject(ApiService);

  /** The team's id. */
  readonly team = input.required<string>();
  readonly goal = input.required<TeamGoal>();
  /** Answered: the goal as it is now. */
  readonly changed = output<TeamGoal>();

  protected readonly answerMax = ANSWER_MAX;

  /** The questions that wait for your answer: none once the goal ended
   * (nothing is answered then). */
  protected readonly waiting = computed(() => {
    const g = this.goal();
    return goalEnded(g) ? [] : (g.questions ?? []).filter(questionOpen);
  });
  /** The others: answered, withdrawn, or left when the goal ended. */
  protected readonly agreed = computed(() => {
    const open = new Set(this.waiting().map((q) => q.id));
    return (this.goal().questions ?? []).filter((q) => !open.has(q.id));
  });

  /** What you picked and wrote, per question; another goal starts empty. */
  private readonly picks = linkedSignal<number, Record<number, number[]>>({
    source: () => this.goal().id,
    computation: () => ({}),
  });
  private readonly texts = linkedSignal<number, Record<number, string>>({
    source: () => this.goal().id,
    computation: () => ({}),
  });
  protected readonly errors = linkedSignal<number, Record<number, string>>({
    source: () => this.goal().id,
    computation: () => ({}),
  });
  /** The question whose answer is on its way. */
  protected readonly busy = signal<number | null>(null);

  protected isPicked(q: number, n: number): boolean {
    return (this.picks()[q] ?? []).includes(n);
  }

  protected textOf(q: number): string {
    return this.texts()[q] ?? '';
  }

  protected setText(q: number, text: string): void {
    this.texts.update((t) => ({ ...t, [q]: text }));
  }

  /** It takes an answer in words: it offers no options, or welcomes words
   * beside them. */
  protected takesText(q: GoalQuestion): boolean {
    return !q.options?.length || !!q.freeText;
  }

  /** Pick option `n`: one of several, or the one (picked again: none). */
  protected pick(q: GoalQuestion, n: number): void {
    this.picks.update((all) => {
      const now = all[q.id] ?? [];
      const next = now.includes(n)
        ? now.filter((x) => x !== n)
        : q.multi
          ? [...now, n].sort((a, b) => a - b)
          : [n];
      return { ...all, [q.id]: next };
    });
  }

  /** An option picked, or the words, as the question takes them. */
  protected ready(q: GoalQuestion): boolean {
    const text = this.textOf(q.id).trim();
    if (text.length > ANSWER_MAX) return false;
    const picked = this.picks()[q.id] ?? [];
    return picked.length > 0 || (this.takesText(q) && text.length > 0);
  }

  protected optionText(q: GoalQuestion, n: number): string {
    return q.options?.[n - 1] ?? `${n}`;
  }

  protected async answer(q: GoalQuestion): Promise<void> {
    if (this.busy() !== null || !this.ready(q)) return;
    const picked = this.picks()[q.id] ?? [];
    const text = this.takesText(q) ? this.textOf(q.id).trim() : '';
    const body: AnswerBody = {
      ...(picked.length ? { picked } : {}),
      ...(text ? { text } : {}),
    };
    const goal = this.goal().id;
    this.busy.set(q.id);
    this.errors.update((e) => ({ ...e, [q.id]: '' }));
    try {
      const g = await this.api.answerGoalQuestion(this.team(), goal, q.id, body);
      this.changed.emit(g);
    } catch (e) {
      if (this.goal().id === goal) {
        this.errors.update((all) => ({ ...all, [q.id]: describeError(e).text }));
      }
    } finally {
      this.busy.set(null);
    }
  }
}
