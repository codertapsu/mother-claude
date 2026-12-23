import { Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { LinkPlans, MAX_OWNS, linkWords } from '../../core/team-links';
import { TeamView, lines } from '../../core/teams';

/**
 * The team this one works for (docs/TEAMS.md "Teams that work for a team"),
 * on its page: what it owns there, the folder of the whole its own
 * repository belongs at and who answers its plans, which you may change
 * here. Nothing for a team that works for no other (the ones it leads are
 * in `TeamApplicationComponent`).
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
          @if (!l.copy && !l.gone) {
            <li>
              {{
                l.mount
                  ? ('In the whole application it belongs at {folder}: the checks on the whole run with its accepted version.'
                    | t: { folder: l.mount })
                  : ('It is not in the checks on the whole application: say where it belongs with Change.'
                    | t)
              }}
            </li>
          }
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
            @if (!l.copy) {
              <label class="field">
                <span class="field-label">{{
                  'Where it belongs in the whole application' | t
                }}</span>
                <input
                  name="mount"
                  class="mono"
                  spellcheck="false"
                  autocapitalize="off"
                  placeholder="apps/pay"
                  [ngModel]="mount()"
                  (ngModelChange)="mount.set($event)"
                />
                <span class="field-hint">{{
                  'The checks on the whole put its accepted version at this folder. Empty: it is left out.'
                    | t
                }}</span>
              </label>
            }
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
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .led {
        margin: 0 0 0.75rem;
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
    `,
  ],
})
export class TeamLinksComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<TeamView>();
  /** The link was changed: the team as it is now. */
  readonly changedTeam = output<TeamView>();

  protected readonly words = linkWords;
  protected readonly open = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** Set again from the link whenever that changes. */
  private readonly now = computed(() => ({
    owns: (this.team().ledBy?.owns ?? []).join('\n'),
    plans: this.team().ledBy?.plans ?? 'lead',
    mount: this.team().ledBy?.mount ?? '',
  }));
  protected readonly owns = linkedSignal(() => this.now().owns);
  protected readonly plans = linkedSignal<LinkPlans>(() => this.now().plans);
  protected readonly mount = linkedSignal(() => this.now().mount);
  protected readonly changed = computed(
    () =>
      lines(this.owns()).join('\n') !== this.now().owns ||
      this.plans() !== this.now().plans ||
      this.mount().trim() !== this.now().mount,
  );
  protected readonly tooMany = computed(() => lines(this.owns()).length > MAX_OWNS);

  protected toggle(): void {
    this.open.update((o) => !o);
    this.error.set('');
    this.owns.set(this.now().owns);
    this.plans.set(this.now().plans);
    this.mount.set(this.now().mount);
  }

  protected async save(): Promise<void> {
    if (this.busy() || !this.changed()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const mount = this.mount().trim();
      const body = {
        owns: lines(this.owns()),
        plans: this.plans(),
        ...(mount === this.now().mount ? {} : { mount }),
      };
      this.changedTeam.emit(await this.api.changeTeamLink(this.team().id, body));
      this.open.set(false);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
