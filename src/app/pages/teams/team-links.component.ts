import { Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { LinkPlans, MAX_OWNS, TeamName, TeamSlotView, linkWords } from '../../core/team-links';
import { TeamView, lines } from '../../core/teams';

/** A row of the teams that work for this one: a team, a part its template
 * names, or both. */
interface Row {
  key: string;
  title: string;
  team?: TeamName;
  slot?: TeamSlotView;
}

/**
 * The teams beside this one (docs/TEAMS.md "Teams that work for a team"), on
 * its page: the one it works for — what it owns there and who answers its
 * plans, which you may change here — or the ones that work for it, and the
 * parts its template names that nobody has started. Nothing for a team that
 * stands alone.
 */
@Component({
  selector: 'mc-team-links',
  imports: [FormsModule, RouterLink, TPipe],
  template: `
    @if (team().ledBy; as l) {
      <section class="card led" data-link="led">
        <div class="row">
          <span class="grow">
            {{ words(l) }}
            @if (!l.gone) {
              · <a [routerLink]="['/teams', l.team]">{{ 'Open {team}' | t: { team: l.label } }}</a>
            }
          </span>
          <button
            class="btn small ghost"
            type="button"
            name="change-link"
            [attr.aria-expanded]="open()"
            (click)="toggle()"
          >
            {{ 'Change' | t }}
          </button>
        </div>
        <ul class="facts small">
          <li>
            {{
              l.owns?.length
                ? ('Its roles may change only {files}.' | t: { files: l.owns!.join(', ') })
                : ('Its roles may change every file of its folder.' | t)
            }}
          </li>
          <li>
            {{
              l.plans === 'lead'
                ? ('The lead of {team} approves the plans of its goals and answers its questions; you may at any time.'
                  | t: { team: l.label })
                : ('You approve the plans of its goals and answer its questions.' | t)
            }}
          </li>
        </ul>
        @if (open()) {
          <form class="stack" (ngSubmit)="save()">
            <label class="field">
              <span class="field-label">{{ 'What it owns there (one per line)' | t }}</span>
              <textarea
                name="owns"
                rows="3"
                class="mono"
                [ngModel]="owns()"
                (ngModelChange)="owns.set($event)"
              ></textarea>
              <span class="field-hint">{{
                'The only files its roles may change, its lead’s too. None: every file.' | t
              }}</span>
            </label>
            <div class="field" role="radiogroup" [attr.aria-label]="'Its plans and questions' | t">
              <span class="field-label">{{ 'Its plans and questions' | t }}</span>
              <label class="check">
                <input
                  type="radio"
                  name="plans"
                  value="lead"
                  [checked]="plans() === 'lead'"
                  (change)="plans.set('lead')"
                />
                <span>{{ 'The lead of {team} answers' | t: { team: l.label } }}</span>
              </label>
              <label class="check">
                <input
                  type="radio"
                  name="plans"
                  value="user"
                  [checked]="plans() === 'user'"
                  (change)="plans.set('user')"
                />
                <span>{{ 'Ask me' | t }}</span>
              </label>
            </div>
            @if (error()) {
              <p class="notice error" role="alert">{{ error() }}</p>
            }
            <div class="row">
              <span class="spacer"></span>
              <button class="btn small" type="button" (click)="open.set(false)">
                {{ 'Cancel' | t }}
              </button>
              <button
                class="btn small primary"
                type="submit"
                name="save-link"
                [disabled]="busy() || !changed() || tooMany()"
              >
                {{ 'Save' | t }}
              </button>
            </div>
          </form>
        }
      </section>
    } @else if (rows().length) {
      <section data-link="leads">
        <h2>{{ 'Teams that work for it' | t }}</h2>
        <ul class="teams">
          @for (r of rows(); track r.key) {
            <li
              class="card item"
              [attr.data-team]="r.team?.team ?? null"
              [attr.data-slot]="r.slot?.id"
            >
              <div class="grow">
                <strong class="name">{{ r.title }}</strong>
                @if (r.team; as t) {
                  · <a [routerLink]="['/teams', t.team]">{{ t.label }}</a>
                } @else {
                  {{ ' ' }}<span class="badge">{{ 'not started' | t }}</span>
                }
                @if (r.slot?.description) {
                  <div class="small muted">{{ r.slot?.description }}</div>
                }
                @if (place(r); as p) {
                  <div class="mono small muted">{{ p }}</div>
                }
              </div>
              @if (!r.team && r.slot) {
                <button
                  class="btn small"
                  type="button"
                  name="start-slot"
                  [disabled]="team().stopped"
                  (click)="start.emit(r.slot)"
                >
                  {{ 'Start it' | t }}
                </button>
              }
            </li>
          }
        </ul>
      </section>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .led,
      .item {
        margin: 0;
      }
      .led {
        margin-bottom: 0.75rem;
      }
      .row {
        gap: 0.5rem;
      }
      .grow {
        flex: 1 1 14rem;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .facts {
        margin: 0.35rem 0 0;
        padding-left: 1.1rem;
        color: var(--muted);
      }
      .facts li {
        overflow-wrap: anywhere;
      }
      form {
        margin-top: 0.6rem;
      }
      .check {
        display: flex;
        gap: 0.4rem;
        align-items: baseline;
        font-size: 0.85rem;
      }
      .teams {
        list-style: none;
        margin: 0 0 1rem;
        padding: 0;
        display: grid;
        gap: 0.5rem;
      }
      .item {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
      }
    `,
  ],
})
export class TeamLinksComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<TeamView>();
  /** The link was changed: the team as it is now. */
  readonly changedTeam = output<TeamView>();
  /** A part nobody works on yet is to be started. */
  readonly start = output<TeamSlotView>();

  protected readonly words = linkWords;
  protected readonly open = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** Set again from the link whenever that changes. */
  private readonly now = computed(() => ({
    owns: (this.team().ledBy?.owns ?? []).join('\n'),
    plans: this.team().ledBy?.plans ?? 'lead',
  }));
  protected readonly owns = linkedSignal(() => this.now().owns);
  protected readonly plans = linkedSignal<LinkPlans>(() => this.now().plans);
  protected readonly changed = computed(
    () => lines(this.owns()).join('\n') !== this.now().owns || this.plans() !== this.now().plans,
  );
  protected readonly tooMany = computed(() => lines(this.owns()).length > MAX_OWNS);

  protected readonly rows = computed<Row[]>(() => {
    const t = this.team();
    const slots = t.teamSlots ?? [];
    const filled = new Set(slots.map((s) => s.started?.team));
    return [
      ...slots.map((s) => ({ key: `slot ${s.id}`, title: s.title, team: s.started, slot: s })),
      ...(t.leads ?? [])
        .filter((l) => !filled.has(l.team))
        .map((l) => ({ key: l.team, title: tr('Another part'), team: l })),
    ];
  });

  /** What it owns, or where its repository belongs in the whole. */
  protected place(r: Row): string {
    if (r.slot?.mount) {
      return tr('{folder}, a repository of its own', { folder: r.slot.mount });
    }
    return (r.slot?.owns ?? []).join(', ');
  }

  protected toggle(): void {
    this.open.update((o) => !o);
    this.error.set('');
    this.owns.set(this.now().owns);
    this.plans.set(this.now().plans);
  }

  protected async save(): Promise<void> {
    if (this.busy() || !this.changed()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const body = { owns: lines(this.owns()), plans: this.plans() };
      this.changedTeam.emit(await this.api.changeTeamLink(this.team().id, body));
      this.open.set(false);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
