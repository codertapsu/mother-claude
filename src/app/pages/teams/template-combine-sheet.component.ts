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
import { toolParts } from '../../core/team-tools';
import {
  DANGEROUS_MODES,
  MAX_ROLES,
  RoleDef,
  TemplateEntry,
  byChatGpt,
  machineWords,
  prefersChatGpt,
  templateGroups,
} from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';
import { effortLabel, modeLabel } from '../../shared/util';
import { combine } from './template-combine';
import { TemplateEditor } from './template-editor';
import { leadOf, rolesOf } from './template-graph';

/** The tools of other apps by their app: "studio (12), maps (1)". */
function byApp(tools: readonly string[]): string {
  const apps = new Map<string, number>();
  for (const tool of tools) {
    const app = toolParts(tool)?.server ?? tool;
    apps.set(app, (apps.get(app) ?? 0) + 1);
  }
  return [...apps].map(([app, n]) => `${app} (${n})`).join(', ');
}

/**
 * *Add from a template…* in the template editor (docs/TEAMS.md "Adding
 * roles from another template"): choose a template, tick its roles, and read
 * what comes along and what does not before they are added. The template
 * being edited keeps its lead, reviews, checks and approvals.
 */
@Component({
  selector: 'mc-template-combine-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [SheetComponent, TPipe],
  template: `
    <mc-sheet
      [open]="open()"
      [title]="'Add roles from a template' | t"
      size="wide"
      (closed)="closed.emit()"
    >
      @if (open()) {
        <div class="stack">
          <p class="muted small">
            {{
              'Put the roles of two templates into one team. They come with their instructions, their files and their model; your lead, your reviews, your checks and who approves stay as they are.'
                | t
            }}
          </p>
          @if (error()) {
            <p class="notice danger small" role="alert">{{ error() }}</p>
          }
          <label class="field">
            <span class="lbl">{{ 'Template' | t }}</span>
            <select name="combine-template" [value]="fromId()" (change)="choose(value($event))">
              <option value="">{{ 'Choose a template' | t }}</option>
              @for (g of groups(); track g.key) {
                <optgroup [label]="g.label">
                  @for (t of g.templates; track t.id) {
                    <option [value]="t.id" [selected]="t.id === fromId()">{{ t.name }}</option>
                  }
                </optgroup>
              }
            </select>
          </label>
          @if (from(); as f) {
            @if (f.description) {
              <p class="small muted">{{ f.description }}</p>
            }
            <fieldset class="roles">
              <legend class="lbl">{{ 'Its roles' | t }}</legend>
              @for (r of roles(); track r.id) {
                <label class="role">
                  <input
                    type="checkbox"
                    [name]="'combine-' + r.id"
                    [checked]="picks().has(r.id)"
                    (change)="pick(r.id, checked($event))"
                  />
                  <span class="grow">
                    <span class="name">
                      <strong>{{ r.title || r.id }}</strong>
                      @if (r.lead) {
                        <span class="badge">{{ 'leads there' | t }}</span>
                      }
                      @if (dangerous(r)) {
                        <span class="badge danger">{{ 'never asks' | t }}</span>
                      }
                    </span>
                    @if (r.description) {
                      <span class="small">{{ r.description }}</span>
                    }
                    <span class="small muted">{{ runs(r) }}</span>
                  </span>
                </label>
              }
            </fieldset>
            @if (result(); as c) {
              @if (c.roles.length) {
                <ul class="facts small" aria-live="polite">
                  @for (line of facts(); track $index) {
                    <li>{{ line }}</li>
                  }
                </ul>
                @if (warnings().length) {
                  <div class="notice warn small" role="note">
                    @for (line of warnings(); track $index) {
                      <p>{{ line }}</p>
                    }
                  </div>
                }
              }
            }
          }
          <div class="row actions">
            <button
              class="btn primary"
              type="button"
              name="combine-add"
              [disabled]="!ready()"
              (click)="add()"
            >
              {{ addLabel() }}
            </button>
            <button class="btn ghost" type="button" (click)="closed.emit()">
              {{ 'Cancel' | t }}
            </button>
          </div>
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      p {
        margin: 0;
      }
      .notice p + p {
        margin-top: 0.35rem;
      }
      .lbl {
        font-size: 0.8rem;
        font-weight: 600;
        color: var(--muted);
      }
      .roles {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
        gap: 0.4rem;
        margin: 0;
        padding: 0;
        border: 0;
      }
      .roles legend {
        padding: 0;
        margin-bottom: 0.3rem;
      }
      .role {
        display: flex;
        align-items: flex-start;
        gap: 0.5rem;
        padding: 0.45rem 0.6rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        cursor: pointer;
      }
      .role:has(input:checked) {
        border-color: var(--accent);
        background: var(--accent-soft);
      }
      .role input {
        flex: none;
        margin-top: 0.2rem;
      }
      .role .grow {
        display: flex;
        flex-direction: column;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .name {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.35rem;
      }
      .facts {
        margin: 0;
        padding-left: 1.2rem;
        display: grid;
        gap: 0.2rem;
      }
      /* What it adds is said under a long list: its buttons stay in view. */
      .actions {
        position: sticky;
        bottom: 0;
        padding-top: 0.6rem;
        background: var(--panel);
      }
    `,
  ],
})
export class TemplateCombineSheetComponent {
  readonly open = input(false);
  readonly closed = output<void>();

  private readonly api = inject(ApiService);
  private readonly ed = inject(TemplateEditor);

  private readonly templates = signal<TemplateEntry[]>([]);
  protected readonly error = signal('');
  protected readonly fromId = signal('');
  protected readonly picks = signal<ReadonlySet<string>>(new Set());

  /** The templates to take roles from: any but the one being edited (a role
   * of its own is duplicated). One team has a copy of its own. */
  protected readonly groups = computed(() => {
    const own = this.ed.forTeam() ? '' : this.ed.template().id;
    return templateGroups(this.templates().filter((t) => t.id !== own));
  });
  protected readonly from = computed(
    () => this.templates().find((t) => t.id === this.fromId()) ?? null,
  );
  protected readonly roles = computed(() => {
    const f = this.from();
    return f ? rolesOf(f) : [];
  });
  private readonly running = computed(() => !!this.ed.running());
  protected readonly result = computed(() => {
    const f = this.from();
    return f && combine(this.ed.template(), f, this.picks(), { running: this.running() });
  });
  protected readonly ready = computed(() => {
    const c = this.result();
    return !!c && c.roles.length > 0 && !c.over && this.ed.editable();
  });
  protected readonly addLabel = computed(() => {
    const n = this.result()?.roles.length ?? 0;
    if (!n) return tr('Add the roles');
    return n === 1 ? tr('Add 1 role') : tr('Add {n} roles', { n });
  });

  /** What comes along, a line for each kind of thing. */
  protected readonly facts = computed<string[]>(() => {
    const c = this.result();
    if (!c) return [];
    const out: string[] = [];
    const names = (list: string[]) => list.join(', ');
    const renamed = c.roles.filter((r) => r.id !== r.from);
    if (renamed.length) {
      out.push(
        tr('Their id is taken here, so they get another: {names}.', {
          names: names(renamed.map((r) => `${r.from} → ${r.id}`)),
        }),
      );
    }
    if (c.handoffs) {
      out.push(
        c.handoffs === 1
          ? tr('1 handoff comes along: where a role’s finished work goes next.')
          : tr('{n} handoffs come along: where a role’s finished work goes next.', {
              n: c.handoffs,
            }),
      );
    }
    if (c.kinds.length) {
      out.push(
        tr('They share the tasks written for the kind {kinds} with roles you have.', {
          kinds: names(c.kinds),
        }),
      );
    }
    if (c.tools.length) {
      out.push(
        tr(
          'Tools of other apps they use: {names}. Whoever starts the team says which run unasked.',
          {
            names: byApp(c.tools),
          },
        ),
      );
    }
    if (c.folders.length) {
      out.push(tr('Folders they work in: {names}.', { names: names(c.folders) }));
    }
    if (c.routines.length) {
      out.push(tr('Routines for them: {names}.', { names: names(c.routines) }));
    }
    return out;
  });

  /** What to know before they are added: a lead that comes as a worker,
   * what stays behind, too many roles. */
  protected readonly warnings = computed<string[]>(() => {
    const c = this.result();
    if (!c) return [];
    const out: string[] = [];
    const names = (list: string[]) => list.join(', ');
    if (c.over) {
      out.push(
        c.over === 1
          ? tr('One role too many: a template has at most {max}.', { max: MAX_ROLES })
          : tr('{n} roles too many: a template has at most {max}.', { n: c.over, max: MAX_ROLES }),
      );
    }
    const led = c.roles.find((r) => r.led);
    if (led) {
      out.push(
        tr(
          '{role} leads there and is a worker here. Its instructions may still speak of leading: read them once it is added.',
          { role: led.title },
        ),
      );
    }
    if (c.unasked.length) {
      out.push(
        tr(
          'They review at a stage there, and the reviews here stay as they are: {names}. Add a stage for them under Review, or no finished work goes to them.',
          { names: names(c.unasked) },
        ),
      );
    }
    const left = (what: string) => c.left.filter((l) => l.what === what).map((l) => l.name);
    const [folders, routines, tools] = [left('folder'), left('routine'), left('tool')];
    if (this.running()) {
      if (folders.length) {
        out.push(
          tr(
            'A running team keeps its folders: roles that work in {names} there work in the team’s home folder here.',
            { names: folders.join(', ') },
          ),
        );
      }
      if (routines.length) {
        out.push(
          tr(
            'A running team keeps its routines: add these on its page if you want them: {names}.',
            {
              names: routines.join(', '),
            },
          ),
        );
      }
    } else {
      if (folders.length) {
        out.push(
          tr('No room for these folders, so their roles work in the home folder: {names}.', {
            names: folders.join(', '),
          }),
        );
      }
      if (routines.length) {
        out.push(tr('No room for these routines: {names}.', { names: routines.join(', ') }));
      }
    }
    if (tools.length) {
      out.push(
        tr('No room for these tools of other apps: {names}.', {
          names: byApp(tools),
        }),
      );
    }
    return out;
  });

  constructor() {
    effect(() => {
      if (this.open()) untracked(() => void this.load());
    });
  }

  private async load(): Promise<void> {
    this.fromId.set('');
    this.picks.set(new Set());
    this.error.set('');
    try {
      const { templates } = await this.api.getTeamTemplates();
      this.templates.set(templates);
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  /** Another template: all its roles but its lead, when they fit. */
  protected choose(id: string): void {
    this.fromId.set(id);
    const workers = this.roles().filter((r) => r.lead !== true || !leadOf(this.ed.template()));
    const room = MAX_ROLES - this.ed.roleCount();
    this.picks.set(new Set(workers.length <= room ? workers.map((r) => r.id) : []));
  }

  protected pick(id: string, on: boolean): void {
    this.picks.update((p) => {
      const next = new Set(p);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  protected add(): void {
    const f = this.from();
    if (!f || !this.ready()) return;
    this.ed.addFrom(f, this.picks());
    this.closed.emit();
  }

  protected dangerous(r: RoleDef): boolean {
    return DANGEROUS_MODES.includes(r.permissionMode ?? '');
  }

  /** Who and what runs it, and where: "sonnet · High · Accept edits". */
  protected runs(r: RoleDef): string {
    const who = byChatGpt(r)
      ? ['ChatGPT']
      : [
          ...(prefersChatGpt(r) ? [tr('ChatGPT, else Claude')] : []),
          r.model || tr('default model'),
          r.effort ? effortLabel(r.effort) : '',
          modeLabel(r.permissionMode || 'default'),
        ];
    return [...who, r.readOnly ? tr('changes nothing') : '', machineWords(r.machine ?? '')]
      .filter(Boolean)
      .join(' · ');
  }

  protected value(e: Event): string {
    return (e.target as HTMLSelectElement).value;
  }

  protected checked(e: Event): boolean {
    return (e.target as HTMLInputElement).checked;
  }
}
