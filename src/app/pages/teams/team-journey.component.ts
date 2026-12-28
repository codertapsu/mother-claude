import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  signal,
} from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { Approver, TeamTemplate } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import {
  JourneyBeat,
  JourneyLeader,
  JourneyStation,
  JourneyStep,
  teamJourney,
} from './team-journey';

/** How long the animation stays on a beat. */
const STEP_MS = 2600;

const reducedMotion = () =>
  typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/**
 * *How it works* for a template (docs/TEAMS.md "How a team works"): the
 * stations a goal's work passes, top to bottom — who acts at each and
 * what happens — and an animation that walks a task through them: where
 * the work is, which roles have it, what sends it back. It plays on its
 * own once it is in view (never under reduced motion) and waits while it
 * is not; Play, Pause and the steps take it over, and a station's dot
 * jumps there. The controls and the caption stay at the top while the
 * stations scroll, and the station the work is at scrolls into view.
 * Every word of it is on the page whether it plays or not.
 */
@Component({
  selector: 'mc-team-journey',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    <div class="top">
      <div class="controls">
        <button class="btn small" type="button" name="play" (click)="toggle()">
          <mc-icon [name]="playing() ? 'pause' : 'play'" [size]="14" />
          {{ playing() ? ('Pause' | t) : atEnd() ? ('Play again' | t) : ('Play' | t) }}
        </button>
        <button
          class="btn small ghost"
          type="button"
          name="previous"
          [disabled]="at() === 0"
          [attr.aria-label]="'Previous step' | t"
          (click)="go(at() - 1)"
        >
          <mc-icon name="back" [size]="14" />
        </button>
        <button
          class="btn small ghost"
          type="button"
          name="next"
          [disabled]="atEnd()"
          [attr.aria-label]="'Next step' | t"
          (click)="go(at() + 1)"
        >
          <mc-icon class="flip" name="back" [size]="14" />
        </button>
        <span class="count">{{
          'Step {n} of {total}' | t: { n: at() + 1, total: beats().length }
        }}</span>
      </div>
      <div class="caption-box" aria-live="polite">
        @for (b of [beat()]; track at()) {
          <p class="caption" [class]="b.tone">{{ b.caption }}</p>
        }
      </div>
    </div>
    <ol class="stations">
      @for (s of stations(); track s.id; let i = $index) {
        <li
          class="station"
          [class.passed]="i < active()"
          [class.active]="i === active()"
          [class.back]="i === active() && beat().tone === 'back'"
          [class.end]="i === active() && beat().tone === 'done'"
          [attr.aria-current]="i === active() ? 'step' : null"
        >
          <button
            class="dot"
            type="button"
            [attr.aria-label]="'Show the step {step}' | t: { step: s.title }"
            (click)="show(s.id)"
          >
            <mc-icon [name]="s.icon" [size]="14" />
          </button>
          @if (i < stations().length - 1) {
            <span class="line" aria-hidden="true"><span class="fill"></span></span>
          }
          <div class="body">
            <div class="head">
              <strong>{{ s.title }}</strong>
              <span class="who" [class]="'by-' + s.actor">{{ s.who }}</span>
              @if (i === active()) {
                <span class="here">{{
                  beat().tone === 'back'
                    ? ('Sent back' | t)
                    : beat().tone === 'done'
                      ? ('Done' | t)
                      : ('The work is here' | t)
                }}</span>
              }
            </div>
            <p class="text">{{ s.text }}</p>
            @if (s.lanes?.length) {
              <ul class="lanes" [attr.aria-label]="'Who does the work' | t">
                @for (l of s.lanes; track l.id) {
                  <li
                    class="lane"
                    [class.team]="l.team"
                    [class.on]="laneOn(s, l.id)"
                    [class.back]="laneOn(s, l.id) && beat().tone === 'back'"
                  >
                    <strong>
                      @if (l.team) {
                        <mc-icon name="layers" [size]="13" />
                      }
                      {{ l.title }}
                    </strong>
                    @if (l.detail) {
                      <span class="detail">{{ l.detail }}</span>
                    }
                  </li>
                }
              </ul>
            }
            @if (s.handoffs?.length) {
              <ul class="notes" [attr.aria-label]="'Where finished work goes next' | t">
                @for (h of s.handoffs; track $index) {
                  <li><mc-icon name="workflow" [size]="13" /> {{ h }}</li>
                }
              </ul>
            }
            @if (s.stages?.length) {
              <ol class="notes stages" [attr.aria-label]="'Review stages' | t">
                @for (st of s.stages; track $index) {
                  <li>
                    <strong>{{ st.who }}</strong>
                    @if (st.focus) {
                      — {{ st.focus }}
                    }
                    @if (st.only) {
                      <span class="only">{{ st.only }}</span>
                    }
                  </li>
                }
              </ol>
            }
            @if (s.back) {
              <p class="back-note"><mc-icon name="undo" [size]="13" /> {{ s.back }}</p>
            }
          </div>
        </li>
      }
    </ol>
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      p {
        margin: 0;
      }
      /* The controls and what happens now stay in view while the stations
         scroll under them. */
      .top {
        position: sticky;
        top: 0;
        z-index: 2;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        padding: 0.2rem 0 0.45rem;
        background: var(--panel);
      }
      .controls {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .flip {
        transform: scaleX(-1);
      }
      .count {
        margin-left: 0.35rem;
        color: var(--muted);
        font-size: 0.82rem;
      }
      .caption-box {
        min-height: 2.6rem;
      }
      .caption {
        border-left: 3px solid var(--accent);
        background: var(--accent-soft);
        border-radius: var(--radius-sm);
        padding: 0.45rem 0.7rem;
        font-size: 0.9rem;
        line-height: 1.4;
        animation: journey-in 0.35s ease-out;
      }
      .caption.back {
        border-left-color: var(--amber);
        background: var(--amber-soft);
      }
      .caption.done {
        border-left-color: var(--green);
        background: var(--green-soft);
      }
      .stations {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      .station {
        position: relative;
        display: grid;
        grid-template-columns: 2rem minmax(0, 1fr);
        column-gap: 0.75rem;
        padding-bottom: 0.9rem;
      }
      .dot {
        position: relative;
        z-index: 1;
        display: grid;
        place-items: center;
        width: 2rem;
        height: 2rem;
        padding: 0;
        border: 2px solid var(--border-strong);
        border-radius: 50%;
        background: var(--panel);
        color: var(--muted);
        cursor: pointer;
        transition:
          background 0.35s,
          border-color 0.35s,
          color 0.35s,
          transform 0.35s;
      }
      .dot:focus-visible {
        outline: 2px solid var(--focus);
        outline-offset: 2px;
      }
      .line {
        position: absolute;
        left: calc(1rem - 1px);
        top: 2rem;
        bottom: 0;
        width: 2px;
        background: var(--border);
        overflow: hidden;
      }
      .fill {
        position: absolute;
        inset: 0;
        background: var(--accent);
        transform: scaleY(0);
        transform-origin: top;
        transition: transform 0.5s ease;
      }
      .passed .fill {
        transform: scaleY(1);
      }
      .passed .dot {
        border-color: var(--accent);
        background: var(--accent-soft);
        color: var(--accent-text);
      }
      .active .dot {
        border-color: var(--accent);
        background: var(--accent);
        color: var(--on-accent);
        transform: scale(1.12);
      }
      .active .dot::after {
        content: '';
        position: absolute;
        inset: -2px;
        border-radius: 50%;
        color: var(--accent);
        animation: mc-pulse 1.6s ease-out infinite;
      }
      .back .dot {
        border-color: var(--amber);
        background: var(--amber);
      }
      .back .dot::after {
        color: var(--amber);
      }
      .end .dot {
        border-color: var(--green);
        background: var(--green);
      }
      .end .dot::after {
        color: var(--green);
      }
      .body {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        min-width: 0;
        padding-top: 0.25rem;
      }
      .head {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.3rem 0.5rem;
      }
      .who {
        font-size: 0.78rem;
        padding: 0.05rem 0.45rem;
        border-radius: 999px;
        border: 1px solid var(--border);
        color: var(--muted);
      }
      .who.by-you {
        border-color: var(--blue-border);
        background: var(--blue-soft);
        color: var(--text);
      }
      .who.by-mc {
        border-color: var(--green-border);
        background: var(--green-soft);
        color: var(--text);
      }
      .here {
        font-size: 0.75rem;
        font-weight: 600;
        padding: 0.05rem 0.5rem;
        border-radius: 999px;
        background: var(--accent);
        color: var(--on-accent);
        animation: journey-pop 0.35s ease-out;
      }
      .back .here {
        background: var(--amber);
      }
      .end .here {
        background: var(--green);
      }
      .text {
        font-size: 0.88rem;
        line-height: 1.45;
        overflow-wrap: anywhere;
      }
      .station:not(.active) .text {
        color: var(--muted);
      }
      .lanes {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
        margin: 0.15rem 0 0;
        padding: 0;
        list-style: none;
      }
      .lane {
        flex: 1 1 11rem;
        display: flex;
        flex-direction: column;
        gap: 0.1rem;
        min-width: 0;
        padding: 0.35rem 0.55rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        font-size: 0.85rem;
        transition:
          border-color 0.35s,
          background 0.35s,
          transform 0.35s;
      }
      .lane.team {
        border-style: dashed;
        border-color: var(--border-strong);
      }
      .lane.team mc-icon {
        color: var(--accent-text);
        vertical-align: -2px;
      }
      .lane.on {
        border-color: var(--accent);
        background: var(--accent-soft);
        transform: translateY(-2px);
      }
      .lane.on.back {
        border-color: var(--amber-border);
        background: var(--amber-soft);
      }
      .detail {
        color: var(--muted);
        font-size: 0.78rem;
        overflow-wrap: anywhere;
      }
      .notes {
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
        margin: 0.1rem 0 0;
        padding: 0;
        list-style: none;
        font-size: 0.82rem;
        color: var(--muted);
      }
      .notes li {
        display: flex;
        align-items: baseline;
        gap: 0.35rem;
        overflow-wrap: anywhere;
      }
      .notes mc-icon {
        flex: none;
        align-self: center;
        color: var(--accent-text);
      }
      .stages {
        list-style: decimal;
        padding-left: 1.2rem;
      }
      .stages li {
        display: list-item;
      }
      .only {
        color: var(--muted);
      }
      .back-note {
        display: flex;
        align-items: baseline;
        gap: 0.35rem;
        font-size: 0.82rem;
        color: var(--muted);
      }
      .back-note mc-icon {
        flex: none;
        align-self: center;
        color: var(--amber);
      }
      @keyframes journey-in {
        from {
          opacity: 0;
          transform: translateY(-4px);
        }
      }
      @keyframes journey-pop {
        from {
          opacity: 0;
          transform: scale(0.8);
        }
      }
    `,
  ],
})
export class TeamJourneyComponent {
  readonly template = input.required<TeamTemplate>();
  /** Who approves a goal's plan and gives the final verdict, when the
   * start sheet chose (else the template's). */
  readonly plan = input<Approver | undefined>(undefined);
  readonly finish = input<Approver | undefined>(undefined);
  /** The team it is started for, when it is to work for one. */
  readonly leader = input<JourneyLeader | null>(null);
  /** Play on its own once in view (never under reduced motion). */
  readonly autoplay = input(true);
  private host?: HTMLElement;
  /** Some of it is on the screen: the animation waits while none is. */
  private readonly inView = signal(false);

  protected readonly journey = computed(() =>
    teamJourney(this.template(), {
      plan: this.plan(),
      finish: this.finish(),
      leader: this.leader(),
    }),
  );
  protected readonly stations = computed(() => this.journey().stations);
  protected readonly beats = computed(() => this.journey().beats);
  /** The beat shown: the first again whenever the journey changes. */
  protected readonly at = linkedSignal({ source: this.journey, computation: () => 0 });
  protected readonly playing = signal(false);
  protected readonly beat = computed<JourneyBeat>(
    () => this.beats()[Math.min(this.at(), this.beats().length - 1)],
  );
  protected readonly atEnd = computed(() => this.at() >= this.beats().length - 1);
  /** The station the work is at. */
  protected readonly active = computed(() =>
    this.stations().findIndex((s) => s.id === this.beat().station),
  );

  constructor() {
    effect((onCleanup) => {
      if (!this.playing()) return;
      const timer = setInterval(() => this.advance(), STEP_MS);
      onCleanup(() => clearInterval(timer));
    });
    const host: HTMLElement = inject(ElementRef).nativeElement;
    this.host = host;
    const destroyRef = inject(DestroyRef);
    // In view: it starts playing the first time (and waits while out of
    // view, a closed <details> too).
    afterNextRender(() => {
      if (typeof IntersectionObserver !== 'function') {
        this.inView.set(true);
        return;
      }
      let started = false;
      const seen = new IntersectionObserver((entries) => {
        const visible = entries.some((e) => e.isIntersecting);
        this.inView.set(visible);
        if (!visible || started) return;
        started = true;
        if (this.autoplay() && !reducedMotion() && this.at() === 0) this.playing.set(true);
      });
      seen.observe(host);
      destroyRef.onDestroy(() => seen.disconnect());
    });
  }

  protected toggle(): void {
    if (this.playing()) {
      this.playing.set(false);
      return;
    }
    if (this.atEnd()) {
      this.at.set(0);
      this.reveal();
    }
    this.playing.set(true);
  }

  /** A step chosen by hand: the animation stops there. */
  protected go(n: number): void {
    this.playing.set(false);
    this.at.set(Math.max(0, Math.min(n, this.beats().length - 1)));
    this.reveal();
  }

  /** A station's dot: its first beat. */
  protected show(step: JourneyStep): void {
    const n = this.beats().findIndex((b) => b.station === step);
    if (n >= 0) this.go(n);
  }

  /** The station the work is at, scrolled into view once drawn (only as
   * far as it takes). */
  private reveal(): void {
    requestAnimationFrame(() =>
      this.host
        ?.querySelector('.station.active')
        ?.scrollIntoView({ block: 'nearest', behavior: reducedMotion() ? 'auto' : 'smooth' }),
    );
  }

  protected laneOn(s: JourneyStation, lane: string): boolean {
    const b = this.beat();
    return s.id === 'work' && b.station === 'work' && !!b.lanes?.includes(lane);
  }

  private advance(): void {
    if (!this.inView()) return;
    if (this.atEnd()) {
      this.playing.set(false);
      return;
    }
    this.at.update((n) => n + 1);
    this.reveal();
  }
}
