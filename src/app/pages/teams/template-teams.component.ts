import { Component, computed, inject, signal } from '@angular/core';

import { ApiService } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { MAX_TEAMS, TEAM_SLOT_ID_MAX, TeamSlot } from '../../core/team-links';
import { TemplateEntry, lines } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { TemplateEditor } from './template-editor';
import { updateTemplate } from './template-graph';
import { addTeam, removeTeam, sharedOf, teamsOf, updateTeam } from './template-teams';

/**
 * The teams a template names to work for its own, in the template editor:
 * each one's part of the work, the template it is started from, the files
 * it owns in its copy of the project, or the folder its own repository
 * belongs at. Naming one starts nothing: whoever starts the team starts
 * each of them too.
 */
@Component({
  selector: 'mc-template-teams',
  imports: [IconComponent, TPipe],
  template: `
    @if (teams().length || shared() || !ed.fixed()) {
      <section class="teams">
        <div class="head">
          <h4 class="lbl">{{ 'Teams that work for it' | t }}</h4>
          <span class="spacer"></span>
          @if (!ed.fixed()) {
            <button
              class="btn small"
              type="button"
              name="add-team"
              [disabled]="teams().length >= max"
              (click)="add()"
            >
              <mc-icon name="plus" [size]="13" /> {{ 'Add a team' | t }}
            </button>
          }
        </div>
        <span class="field-hint">{{
          'For an application too large for one team: each does a part of it with a lead and a board of its own, and its work comes back to this one. You start each from this team’s page.'
            | t
        }}</span>
        @for (i of issues(); track $index) {
          <p
            class="notice small"
            [class.error]="i.level === 'error'"
            [class.warn]="i.level !== 'error'"
          >
            {{ i.message }}
          </p>
        }
        @for (s of teams(); track $index; let n = $index) {
          <div class="team" [attr.data-team-slot]="n">
            <div class="two">
              <label class="field">
                <span class="lbl">{{ 'Title' | t }}</span>
                <input
                  [attr.name]="'team-title-' + n"
                  maxlength="60"
                  [value]="s.title"
                  [readOnly]="ed.fixed()"
                  (input)="set(n, { title: value($event) })"
                />
              </label>
              <label class="field">
                <span class="lbl">{{ 'Id' | t }}</span>
                <input
                  class="mono"
                  [attr.name]="'team-id-' + n"
                  spellcheck="false"
                  autocapitalize="off"
                  [attr.maxlength]="idMax"
                  [value]="s.id"
                  [readOnly]="ed.fixed()"
                  (input)="set(n, { id: value($event).trim() })"
                />
              </label>
            </div>
            <label class="field">
              <span class="lbl">{{ 'Its part of the work' | t }}</span>
              <input
                [attr.name]="'team-description-' + n"
                maxlength="300"
                [value]="s.description ?? ''"
                [readOnly]="ed.fixed()"
                (input)="set(n, { description: value($event) || undefined })"
              />
            </label>
            <label class="field">
              <span class="lbl">{{ 'Started from the template' | t }}</span>
              <select
                [attr.name]="'team-template-' + n"
                [disabled]="ed.fixed()"
                (change)="set(n, { template: value($event) })"
              >
                @if (!known(s.template)) {
                  <option [value]="s.template" selected>{{ s.template || '—' }}</option>
                }
                @for (t of templates(); track t.id) {
                  <option [value]="t.id" [selected]="t.id === s.template">{{ t.name }}</option>
                }
              </select>
            </label>
            <label class="field">
              <span class="lbl">{{ 'What it owns (one per line)' | t }}</span>
              <textarea
                class="mono"
                rows="2"
                [attr.name]="'team-owns-' + n"
                placeholder="src/pay/**"
                [value]="owns(s)"
                [readOnly]="ed.fixed()"
                (change)="setOwns(n, value($event))"
              ></textarea>
              <span class="field-hint">{{
                'The only files its roles may change in its copy of the project. None: every file.'
                  | t
              }}</span>
            </label>
            <label class="field">
              <span class="lbl">{{ 'Or a repository of its own, at the folder' | t }}</span>
              <input
                class="mono"
                [attr.name]="'team-mount-' + n"
                spellcheck="false"
                autocapitalize="off"
                placeholder="apps/pay"
                [value]="s.mount ?? ''"
                [readOnly]="ed.fixed()"
                (input)="set(n, { mount: value($event).trim() || undefined })"
              />
              <span class="field-hint">{{
                'Where it belongs in the whole application. Leave it empty for a team that works in a copy of this project.'
                  | t
              }}</span>
            </label>
            @if (!ed.fixed()) {
              <div class="row">
                <button
                  class="btn small danger"
                  type="button"
                  [attr.name]="'drop-team-' + n"
                  (click)="drop(n)"
                >
                  <mc-icon name="trash" [size]="13" /> {{ 'Remove this team' | t }}
                </button>
              </div>
            }
          </div>
        }
        @if (teams().length || shared()) {
          <label class="field">
            <span class="lbl">{{ 'Files they share (one per line)' | t }}</span>
            <textarea
              class="mono"
              rows="2"
              name="shared"
              placeholder="contracts/**"
              [value]="shared()"
              [readOnly]="!ed.editable()"
              (change)="setShared(value($event))"
            ></textarea>
            <span class="field-hint">{{
              'What the parts agree on: only this team changes it, and each of the others hears when it did.'
                | t
            }}</span>
          </label>
        }
      </section>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .teams,
      .team {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        min-width: 0;
      }
      .teams {
        padding-top: 0.7rem;
        border-top: 1px solid var(--border);
      }
      .head {
        display: flex;
        align-items: center;
        gap: 0.45rem;
      }
      h4 {
        margin: 0;
      }
      .lbl {
        font-size: 0.72rem;
        font-weight: 600;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .team {
        padding: 0.55rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
      }
      .two {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 0.5rem;
      }
      .notice {
        margin: 0;
      }
    `,
  ],
})
export class TemplateTeamsComponent {
  protected readonly ed = inject(TemplateEditor);
  private readonly api = inject(ApiService);
  protected readonly max = MAX_TEAMS;
  protected readonly idMax = TEAM_SLOT_ID_MAX;

  protected readonly teams = computed(() => teamsOf(this.ed.template()));
  /** The templates a team may be started from: every one but this. */
  private readonly library = signal<TemplateEntry[]>([]);
  protected readonly templates = computed(() =>
    this.library().filter((t) => t.id !== this.ed.template().id),
  );
  protected readonly issues = computed(() =>
    this.ed
      .issues()
      .filter((i) => i.target.kind === 'template' && /^(teams|shared)(\[|$)/.test(i.path)),
  );

  constructor() {
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      this.library.set((await this.api.getTeamTemplates()).templates);
    } catch {
      // Each shows the id it names; the server says if it is not there.
    }
  }

  protected value(e: Event): string {
    return (e.target as HTMLInputElement).value;
  }

  protected known(id: string): boolean {
    return this.templates().some((t) => t.id === id);
  }

  protected owns(s: TeamSlot): string {
    return Array.isArray(s.owns) ? s.owns.join('\n') : '';
  }

  protected add(): void {
    this.ed.apply(addTeam(this.ed.template(), this.templates()[0]?.id ?? ''));
  }

  protected set(n: number, patch: Partial<TeamSlot>): void {
    this.ed.apply(updateTeam(this.ed.template(), n, patch));
  }

  protected setOwns(n: number, typed: string): void {
    const owns = lines(typed);
    this.set(n, { owns: owns.length ? owns : undefined });
  }

  protected readonly shared = computed(() => sharedOf(this.ed.template()).join('\n'));

  protected setShared(typed: string): void {
    const shared = lines(typed);
    const t = this.ed.template();
    this.ed.apply(updateTemplate(t, { shared: shared.length ? shared : undefined }));
  }

  protected drop(n: number): void {
    this.ed.apply(removeTeam(this.ed.template(), n));
  }
}
