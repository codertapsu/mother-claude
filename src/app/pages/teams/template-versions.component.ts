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
  TeamRevisionRow,
  TeamTemplate,
  TemplateRevision,
  TemplateRevisionRow,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** Whose earlier versions: a template's (`restore`: the person may bring
 * one back), or a running team's settings. */
export type VersionsOf = { template: string; restore: boolean } | { team: string };

type Row = TemplateRevisionRow | TeamRevisionRow;
type Whole = TemplateRevision | TeamRevision;

const isTeamRow = (r: Row): r is TeamRevisionRow => 'edit' in r;

/** Who made an edit, as a sentence's subject. */
function byWhom(by: string): string {
  if (by === 'desktop') return tr('The desktop app');
  if (by === 'lead') return tr('The lead');
  return by;
}

/** What replaced a team's earlier settings, in a line. */
export function editLine(r: TeamRevisionRow): string {
  const who = byWhom(r.by);
  const role = r.roleTitle || r.role || '';
  const words = r.words?.trim();
  switch (r.edit) {
    case 'add':
      return tr('{who} added {role}', { who, role });
    case 'remove':
      return tr('{who} removed {role}', { who, role });
    case 'change':
      return words
        ? tr('{who} changed {role}: {words}', { who, role, words })
        : tr('{who} changed {role}', { who, role });
    case 'settings':
      return words
        ? tr('{who} changed the settings: {words}', { who, words })
        : tr('{who} changed the settings', { who });
    default:
      return tr('{who} changed the team', { who });
  }
}

/**
 * The versions a template's saves replaced, or the settings a running
 * team's edits replaced (docs/TEAMS.md "Earlier versions"), the newest
 * first. One opens whole: its roles and, for a template, what a save would
 * say of it now. A template's comes back as its newest save (*Bring back*,
 * the one now kept too); a team's is loaded into the team's editor (*Go
 * back to this*), where saving makes the edits that bring the team there,
 * each checked as any edit is.
 */
@Component({
  selector: 'mc-template-versions',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TimeAgoComponent, TPipe],
  template: `
    @if (error()) {
      <p class="notice error small" role="alert">{{ error() }}</p>
    }
    @if (rows(); as list) {
      @if (!list.length) {
        <p class="muted small">
          {{
            isTeam()
              ? ('No earlier settings yet: each change of the running team keeps the settings it replaced.'
                | t)
              : ('No earlier versions yet: each save keeps the version it replaces.' | t)
          }}
        </p>
      } @else {
        <p class="muted small">
          {{
            isTeam()
              ? ('The team’s settings before each change, the newest first. Going back is a change too: you see it in the editor, and saving it makes the edits.'
                | t)
              : ('The versions earlier saves replaced, the newest first. Bringing one back saves it as the newest; the version now is kept too.'
                | t)
          }}
        </p>
        <ol class="versions" [attr.aria-label]="'Earlier versions' | t">
          @for (r of list; track r.n) {
            <li [class.open]="shown()?.n === r.n">
              <button
                type="button"
                class="row"
                name="version"
                [attr.aria-expanded]="shown()?.n === r.n"
                [disabled]="busy()"
                (click)="toggle(r.n)"
              >
                <span class="what">{{ line(r) }}</span>
                <span class="when muted small">
                  @if (r.savedAt) {
                    {{ 'saved' | t }} <mc-time [ms]="r.savedAt" /> ·
                  }
                  {{ 'replaced' | t }} <mc-time [ms]="r.replacedAt" />
                </span>
              </button>
              @if (shown(); as v) {
                @if (v.n === r.n) {
                  <div class="whole">
                    <p class="small">
                      <strong>{{ v.template.name }}</strong>
                      — {{ roleTitles(v.template) }}
                    </p>
                    @if (problem(v); as p) {
                      <p class="notice warn small">
                        {{ 'A save would refuse it as it is: {problem}' | t: { problem: p } }}
                      </p>
                    }
                    <div class="actions">
                      @if (isTeam()) {
                        <button
                          class="btn small primary"
                          type="button"
                          name="go-back"
                          (click)="goBack.emit(asTeam(v))"
                        >
                          {{ 'Go back to this' | t }}
                        </button>
                      } @else if (mayRestore()) {
                        @if (confirming() === v.n) {
                          <span class="small">{{
                            'Save version {n} as the newest?' | t: { n: v.n }
                          }}</span>
                          <button
                            class="btn small primary"
                            type="button"
                            name="restore"
                            [disabled]="busy() || !!problem(v)"
                            (click)="restore(v.n)"
                          >
                            {{ 'Bring it back' | t }}
                          </button>
                          <button
                            class="btn small"
                            type="button"
                            [disabled]="busy()"
                            (click)="confirming.set(null)"
                          >
                            {{ 'Cancel' | t }}
                          </button>
                        } @else {
                          <button
                            class="btn small"
                            type="button"
                            name="bring-back"
                            [disabled]="busy() || !!problem(v)"
                            (click)="confirming.set(v.n)"
                          >
                            {{ 'Bring back' | t }}
                          </button>
                        }
                      }
                    </div>
                  </div>
                }
              }
            </li>
          }
        </ol>
      }
    } @else if (!error()) {
      <p class="muted small">{{ 'Loading…' | t }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: block;
        padding: 0.75rem 0;
      }
      .versions {
        list-style: none;
        margin: 0.5rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      .versions > li {
        border: 1px solid var(--border);
        border-radius: 8px;
      }
      .versions > li.open {
        border-color: var(--accent);
      }
      .row {
        all: unset;
        box-sizing: border-box;
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem 0.75rem;
        align-items: baseline;
        justify-content: space-between;
        width: 100%;
        padding: 0.5rem 0.75rem;
        cursor: pointer;
      }
      .row:focus-visible {
        outline: 2px solid var(--accent);
        outline-offset: -2px;
        border-radius: 8px;
      }
      .whole {
        padding: 0 0.75rem 0.6rem;
      }
      .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
      }
    `,
  ],
})
export class TemplateVersionsComponent {
  private api = inject(ApiService);

  readonly of = input.required<VersionsOf>();
  /** A template's version brought back: the template as saved now. */
  readonly restored = output<TeamTemplate>();
  /** A team's earlier settings to go back to, for its editor. */
  readonly goBack = output<TeamRevision>();

  protected readonly rows = signal<Row[] | null>(null);
  protected readonly shown = signal<Whole | null>(null);
  protected readonly confirming = signal<number | null>(null);
  protected readonly error = signal('');
  protected readonly busy = signal(false);
  protected readonly isTeam = computed(() => 'team' in this.of());
  protected readonly mayRestore = computed(() => {
    const of = this.of();
    return 'template' in of && of.restore;
  });

  constructor() {
    effect(() => {
      const of = this.of();
      untracked(() => void this.load(of));
    });
  }

  private async load(of: VersionsOf): Promise<void> {
    this.rows.set(null);
    this.shown.set(null);
    this.confirming.set(null);
    this.error.set('');
    try {
      const r =
        'team' in of
          ? await this.api.teamRevisions(of.team)
          : await this.api.teamTemplateRevisions(of.template);
      this.rows.set(r.revisions ?? []);
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected line(r: Row): string {
    return isTeamRow(r) ? editLine(r) : tr('Version {n}: {name}', { n: r.n, name: r.name || '—' });
  }

  protected roleTitles(t: TeamTemplate): string {
    return (t.roles ?? []).map((r) => r.title || r.id).join(', ');
  }

  /** The first problem a save would have with a template's version. */
  protected problem(v: Whole): string {
    if (!('report' in v)) return '';
    const e = v.report?.errors?.[0];
    return e ? (e.path ? `${e.path}: ${e.message}` : e.message) : '';
  }

  protected asTeam(v: Whole): TeamRevision {
    return v as TeamRevision;
  }

  protected async toggle(n: number): Promise<void> {
    this.confirming.set(null);
    if (this.shown()?.n === n) {
      this.shown.set(null);
      return;
    }
    const of = this.of();
    this.busy.set(true);
    this.error.set('');
    try {
      const v =
        'team' in of
          ? await this.api.teamRevision(of.team, n)
          : await this.api.teamTemplateRevision(of.template, n);
      this.shown.set(v);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected async restore(n: number): Promise<void> {
    const of = this.of();
    if (!('template' in of)) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const t = await this.api.restoreTeamTemplateRevision(of.template, n);
      this.restored.emit(t);
      await this.load(of);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
