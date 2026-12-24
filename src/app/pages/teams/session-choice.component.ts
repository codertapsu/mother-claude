import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  input,
  model,
  signal,
  untracked,
} from '@angular/core';

import { ApiService } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineScopes } from '../../core/machine-scope';
import { SessionSummary } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { RemoteSessionsService } from '../../core/remote-sessions.service';
import { SOURCES_MAX, TeamSource, sourceWords } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { sessionName } from '../../shared/util';

/** How many sessions are offered at once. */
const OFFERED = 6;
/** Typing pauses this long before every session is searched. */
const SEARCH_AFTER_MS = 300;
/** Of each computer's, at most. */
const SEARCHED = 20;

const words = (s: string) => s.toLowerCase().split(/\s+/).filter(Boolean);

/**
 * The sessions a team may ask (docs/TEAMS.md "Sessions a team may ask"):
 * the ones chosen, each to take out again, and a search over the sessions
 * of this computer and the paired ones, the last used first. What was used
 * lately is there at once; a name typed finds every other one too.
 */
@Component({
  selector: 'mc-session-choice',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    @for (s of chosen(); track key(s)) {
      <div class="one" [attr.data-session]="s.session">
        <mc-icon name="chat" [size]="13" />
        <span class="what"
          ><strong>{{ s.name }}</strong>
          @if (about(s); as more) {
            <span class="muted small">{{ more }}</span>
          }
        </span>
        <button
          class="icon-btn"
          type="button"
          [attr.aria-label]="'Take out {name}' | t: { name: s.name }"
          (click)="remove(s)"
        >
          <mc-icon name="x" [size]="13" />
        </button>
      </div>
      @if (unprompted(s)) {
        <p class="small warn-line" data-role="unprompted">
          {{
            '“{name}” runs without permission prompts: it does what a role asks of it without asking you.'
              | t: { name: s.name }
          }}
        </p>
      }
    }
    @if (chosen().length < max) {
      <input
        type="search"
        name="find-session"
        autocomplete="off"
        [placeholder]="'Find a session by its name or project' | t"
        [attr.aria-label]="'Find a session by its name or project' | t"
        [value]="query()"
        (input)="query.set($any($event.target).value)"
        (keydown.enter)="$event.preventDefault()"
      />
      <ul class="found">
        @for (s of found(); track key(s)) {
          <li>
            <button type="button" class="pick" (click)="add(s)">
              <span class="name">{{ s.name }}</span>{{ ' '
              }}<span class="muted small">{{ about(s) }}</span>
            </button>
          </li>
        } @empty {
          <li class="muted small">
            {{ (searching() ? 'Searching…' : 'No session matches.') | t }}
          </li>
        }
      </ul>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .one {
        display: flex;
        align-items: center;
        gap: 0.45rem;
        padding: 0.3rem 0.35rem 0.3rem 0.6rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        min-width: 0;
      }
      .what {
        flex: 1;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .found {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
      }
      .pick {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.1rem 0.5rem;
        width: 100%;
        padding: 0.35rem 0.6rem;
        border: 0;
        border-radius: var(--radius-sm);
        background: none;
        color: inherit;
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .pick:hover,
      .pick:focus-visible {
        background: var(--panel-2);
      }
      .name {
        overflow-wrap: anywhere;
      }
      p {
        margin: 0;
      }
    `,
  ],
})
export class SessionChoiceComponent {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);
  private readonly remote = inject(RemoteSessionsService);
  private readonly scopes = inject(MachineScopes);

  /** The sessions chosen. */
  readonly chosen = model<TeamSource[]>([]);
  /** Sessions never offered, by id: the team's own roles. */
  readonly without = input<readonly string[]>([]);

  protected readonly max = SOURCES_MAX;
  protected readonly query = signal('');
  protected readonly about = sourceWords;

  /** Sessions the search found that nobody used lately. */
  private readonly older = signal<readonly SessionSummary[]>([]);
  /** The ones chosen from it, which stay known when the search is over. */
  private readonly picked = signal<readonly SessionSummary[]>([]);
  protected readonly searching = signal(false);

  /** Every session known here, each once. */
  private readonly known = computed(() => {
    const all = new Map<string, SessionSummary>();
    const found = [...this.picked(), ...this.older()];
    for (const s of [...found, ...this.realtime.sessions(), ...this.remote.sessions()]) {
      all.set(`${s.machine ?? ''}|${s.id}`, s);
    }
    return all;
  });
  private readonly all = computed<TeamSource[]>(() => {
    const last = (s: SessionSummary) => s.lastActivityAt ?? s.startedAt ?? 0;
    return [...this.known().values()]
      .sort((a, b) => last(b) - last(a))
      .map((s) => this.sourceOf(s));
  });
  protected readonly found = computed(() => {
    const has = new Set(this.chosen().map((s) => this.key(s)));
    const never = new Set(this.without());
    const want = words(this.query());
    const matches = (s: TeamSource) => {
      const text = [s.name, s.projectName, s.machineName, s.session].join(' ').toLowerCase();
      return want.every((w) => text.includes(w));
    };
    return this.all()
      .filter((s) => !has.has(this.key(s)) && !never.has(s.session) && matches(s))
      .slice(0, OFFERED);
  });

  constructor() {
    effect((done) => {
      const q = this.query().trim();
      untracked(() => {
        this.searching.set(!!q);
        if (!q) this.older.set([]);
      });
      if (!q) return;
      const timer = setTimeout(() => void this.search(q), SEARCH_AFTER_MS);
      done(() => clearTimeout(timer));
    });
  }

  /** Every session `q` names, here and on the computers that are on. */
  private async search(q: string): Promise<void> {
    const from = async (api: ApiService, machine?: string) => {
      const page = await api
        .listSessions({ scope: 'all', q, limit: SEARCHED })
        .catch(() => undefined);
      const found = page?.sessions ?? [];
      return machine ? found.map((s) => ({ ...s, machine })) : found;
    };
    const there = this.remote.list().filter((m) => m.online);
    const found = await Promise.all([
      from(this.api),
      ...there.map((m) => from(this.scopes.api(m.id), m.id)),
    ]);
    // (Something else was typed meanwhile.)
    if (this.query().trim() !== q) return;
    this.older.set(found.flat());
    this.searching.set(false);
  }

  /** It asks nobody before it acts, as far as is known here. */
  protected unprompted(s: TeamSource): boolean {
    return this.known().get(this.key(s))?.permissionMode === 'bypassPermissions';
  }

  private sourceOf(s: SessionSummary): TeamSource {
    const on = this.remote.tagOf(s);
    return {
      session: s.id,
      name: sessionName(s) || tr('Untitled session'),
      projectName: s.projectName || undefined,
      ...(s.machine ? { machine: s.machine, machineName: on?.name } : {}),
      ...(s.assistant ? { assistant: s.assistant } : {}),
    };
  }

  protected key(s: TeamSource): string {
    return `${s.machine ?? ''}|${s.session}`;
  }

  protected add(s: TeamSource): void {
    const known = this.known().get(this.key(s));
    if (known) this.picked.update((l) => [...l, known]);
    this.chosen.update((l) => [...l, s]);
    this.query.set('');
  }

  protected remove(s: TeamSource): void {
    this.chosen.update((l) => l.filter((x) => this.key(x) !== this.key(s)));
  }
}
