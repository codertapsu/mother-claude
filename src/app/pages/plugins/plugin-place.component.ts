import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  model,
  signal,
} from '@angular/core';

import { ApiService } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { ProjectInfo } from '../../core/models';
import { OfferKind, PluginScope } from '../../core/plugins';

/** The places something can go, with what each means for its kind (English,
 * translated where shown). An extension's files are on this computer alone,
 * so a project's shared settings cannot name one. */
const PLACES: { scope: PluginScope; label: string; hint: Partial<Record<OfferKind, string>> }[] = [
  {
    scope: 'user',
    label: 'Everywhere',
    hint: {
      plugin: 'Every session you start, in every project.',
      connector: 'Every session you start, in every project.',
      extension: 'Every session you start, in every project.',
    },
  },
  {
    scope: 'project',
    label: 'One project, for everyone',
    hint: {
      plugin:
        "Saved in the project's .claude/settings.json: whoever works on it (and commits it) gets it too.",
      connector:
        "Saved in the project's .mcp.json: whoever works on it (and commits it) gets it too. In a terminal, Claude Code asks each person once before it uses it.",
    },
  },
  {
    scope: 'local',
    label: 'One project, only you',
    hint: {
      plugin: "Saved in the project's .claude/settings.local.json, which stays on this computer.",
      connector: 'Every session you start in that project, on this computer.',
      extension: 'Every session you start in that project, on this computer.',
    },
  },
];

/** Where a plugin, a connector or an extension goes: everywhere, or one
 * project — for everyone or only you — picked from the ones Claude Code
 * knows. */
@Component({
  selector: 'mc-plugin-place',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    <fieldset class="places">
      <legend>{{ 'Where should it be on?' | t }}</legend>
      @for (o of places(); track o.scope) {
        <label class="place">
          <input
            type="radio"
            name="scope"
            [value]="o.scope"
            [checked]="scope() === o.scope"
            (change)="scope.set(o.scope)"
          />
          <span>
            <strong>{{ o.label | t }}</strong>
            <span class="muted small">
              @if (o.scope === 'user' && accountName()) {
                {{
                  'Every session of {account}, in every project.' | t: { account: accountName() }
                }}
              } @else {
                {{ o.hint | t }}
              }
            </span>
          </span>
        </label>
      }
    </fieldset>
    @if (scope() !== 'user') {
      <label class="field">
        <span>{{ 'Project' | t }}</span>
        <select [value]="project()" (change)="project.set($any($event.target).value)">
          <option value="">{{ 'Choose a project…' | t }}</option>
          @for (pr of projects(); track pr.path) {
            <option [value]="pr.path" [selected]="pr.path === project()">
              {{ pr.name }} — {{ pr.path }}
            </option>
          }
        </select>
      </label>
    }
  `,
  styles: [
    `
      .places {
        border: 0;
        margin: 0.5rem 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .places legend {
        font-weight: 500;
        margin-bottom: 0.35rem;
      }
      .place {
        display: flex;
        gap: 0.5rem;
        align-items: flex-start;
      }
      .place span {
        display: flex;
        flex-direction: column;
      }
      .place strong {
        font-weight: 500;
      }
      .field {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        margin: 0.5rem 0;
      }
    `,
  ],
})
export class PluginPlaceComponent {
  private readonly api = inject(ApiService);

  readonly kind = input<OfferKind>('plugin');
  /** Whose it is, when there are several Claude accounts ('' : just the one). */
  readonly accountName = input('');
  readonly scope = model<PluginScope>('user');
  readonly project = model('');

  protected readonly projects = signal<ProjectInfo[]>([]);
  protected readonly places = computed(() =>
    PLACES.flatMap((p) => {
      const hint = p.hint[this.kind()];
      return hint ? [{ scope: p.scope, label: p.label, hint }] : [];
    }),
  );

  constructor() {
    void this.loadProjects();
  }

  private async loadProjects(): Promise<void> {
    try {
      this.projects.set((await this.api.getProjects()).projects ?? []);
    } catch {
      this.projects.set([]);
    }
  }
}
