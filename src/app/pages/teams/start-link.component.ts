import {
  Component,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { formatBytes } from '../../core/data-jobs';
import { FolderPickerService } from '../../core/folder-picker.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { folderAbove } from '../../core/paths';
import {
  CopyPreview,
  LinkPlans,
  MAX_OWNS,
  StartLink,
  TeamRequest,
  TeamSlot,
} from '../../core/team-links';
import { PROJECT_NAME_MAX, TeamView, lines, projectNameProblem } from '../../core/teams';
import { JourneyLeader } from './team-journey';

/** The team a start is opened to work for, and what it is there: the lead's
 * request, or a team of that team's template. */
export interface LinkPreset {
  team: string;
  request?: TeamRequest;
  slot?: TeamSlot;
}

/** Where it works: a copy of that team's project, made as it starts, or a
 * folder you choose. */
type Place = 'copy' | 'folder';

/** The part select's value for a part the template does not name. */
const OTHER = '';

/**
 * *Works for another team*, in *Start a team* (docs/TEAMS.md "Teams that
 * work for a team"): which running team leads this one, which part it is,
 * where it works — in a copy of that team's project, whose size and room
 * are shown before it is made, or in a folder you choose —, what it owns
 * there and who approves its plans. The sheet asks [prepare] for the folder
 * as it starts the team.
 */
@Component({
  selector: 'mc-start-link',
  imports: [FormsModule, TPipe],
  template: `
    <fieldset class="box">
      <legend class="field-label">{{ 'Works for another team' | t }}</legend>
      <label class="field">
        <span class="field-hint">{{ 'The team that leads it' | t }}</span>
        <select name="led-by" [ngModel]="leaderId()" (ngModelChange)="leaderId.set($event)">
          <option value="">{{ 'None: it works on its own' | t }}</option>
          @for (l of leaders(); track l.id) {
            <option [value]="l.id">{{ l.label }} — {{ l.project }}</option>
          }
        </select>
      </label>
      @if (leader(); as l) {
        <p class="field-hint">
          {{
            'The lead of {team} gives it tasks: each becomes a goal here, and what comes of it goes back to {team} for its review.'
              | t: { team: l.label }
          }}
        </p>
        @if (request(); as q) {
          <div class="field">
            <span class="field-label">{{ 'Its part' | t }}</span>
            <span class="small">{{ q.slot.title }} — {{ q.why }}</span>
          </div>
        } @else if (parts().length) {
          <label class="field">
            <span class="field-label">{{ 'Its part' | t }}</span>
            <select name="slot" [ngModel]="slotId()" (ngModelChange)="slotId.set($event)">
              @for (s of parts(); track s.id) {
                <option [value]="s.id">{{ s.title }}</option>
              }
              <option [value]="other">{{ 'Another one' | t }}</option>
            </select>
            @if (slot()?.description) {
              <span class="field-hint">{{ slot()?.description }}</span>
            }
          </label>
        }
        <div class="field" role="radiogroup" [attr.aria-label]="'Where it works' | t">
          <span class="field-label">{{ 'Where it works' | t }}</span>
          <label class="check">
            <input
              type="radio"
              name="place"
              value="copy"
              [disabled]="!auth.isDesktop()"
              [checked]="place() === 'copy'"
              (change)="place.set('copy')"
            />
            <span>{{ 'In a copy of {project}' | t: { project: l.project } }}</span>
          </label>
          <label class="check">
            <input
              type="radio"
              name="place"
              value="folder"
              [checked]="place() === 'folder'"
              (change)="place.set('folder')"
            />
            <span>{{ 'In a folder I choose: a repository of its own' | t }}</span>
          </label>
          @if (!auth.isDesktop()) {
            <span class="field-hint">{{
              'Only your {computer} can make the copy.' | t: { computer: computer() }
            }}</span>
          }
        </div>
        @if (place() === 'copy') {
          @if (made(); as path) {
            <p class="small made">
              {{ 'The copy is made: {folder}.' | t: { folder: path } }}
            </p>
          } @else {
            <div class="grid">
              <label class="field">
                <span class="field-hint">{{ 'Name of the copy' | t }}</span>
                <input
                  name="copy-name"
                  spellcheck="false"
                  autocapitalize="off"
                  [maxlength]="nameMax"
                  [ngModel]="name()"
                  (ngModelChange)="name.set($event)"
                />
              </label>
              <div class="field wide">
                <label class="field-hint" for="copy-parent">{{ 'In the folder' | t }}</label>
                <div class="path-row">
                  <input
                    id="copy-parent"
                    name="copy-parent"
                    spellcheck="false"
                    autocapitalize="off"
                    [ngModel]="parent()"
                    (ngModelChange)="parent.set($event)"
                  />
                  @if (picker.available()) {
                    <button class="btn" type="button" (click)="chooseParent()">
                      {{ 'Choose…' | t }}
                    </button>
                  }
                </div>
              </div>
            </div>
            @if (problem(); as why) {
              <p class="field-hint problem">{{ why }}</p>
            } @else if (preview(); as p) {
              <ul class="facts small">
                <li>{{ room(p) }}</li>
                @if (p.ignoredBytes) {
                  <li>
                    {{
                      'What git ignores there is not copied ({size}): its roles install their own dependencies.'
                        | t: { size: size(p.ignoredBytes) }
                    }}
                  </li>
                }
                @if (p.carriedCount) {
                  <li>
                    {{
                      'These ignored files come along (.worktreeinclude): {files}'
                        | t: { files: p.carried.join(', ') }
                    }}
                  </li>
                }
                @if (p.uncommitted) {
                  <li class="warn-line">
                    {{ 'What nobody committed there stays behind.' | t }}
                  </li>
                }
              </ul>
            }
            <p class="field-hint">
              {{
                'A git clone on this computer, without a remote: nothing is pushed from it by mistake. Mother Claude makes it as the team starts, and leaves it when the team is removed.'
                  | t
              }}
            </p>
          }
        }
        <label class="field">
          <span class="field-label">{{ 'What it owns there (one per line)' | t }}</span>
          <textarea
            name="owns"
            rows="2"
            class="mono"
            placeholder="src/pay/**"
            [ngModel]="owns()"
            (ngModelChange)="owns.set($event)"
          ></textarea>
          <span class="field-hint">{{
            'The only files its roles may change, its lead’s too. None: every file.' | t
          }}</span>
        </label>
        @if (place() === 'folder') {
          <label class="field">
            <span class="field-label">{{ 'Where it belongs in the whole application' | t }}</span>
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
              name="link-plans"
              value="lead"
              [checked]="plans() === 'lead'"
              (change)="plans.set('lead')"
            />
            <span>{{ 'The lead of {team} answers' | t: { team: l.label } }}</span>
          </label>
          <label class="check">
            <input
              type="radio"
              name="link-plans"
              value="user"
              [checked]="plans() === 'user'"
              (change)="plans.set('user')"
            />
            <span>{{ 'Ask me' | t }}</span>
          </label>
        </div>
      }
    </fieldset>
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .box {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.6rem 0.75rem;
        margin: 0;
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        min-width: 0;
      }
      .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
        gap: 0.5rem;
      }
      .wide {
        grid-column: 1 / -1;
      }
      .path-row {
        display: flex;
        gap: 0.4rem;
        align-items: center;
        min-width: 0;
      }
      .path-row input {
        flex: 1;
        min-width: 0;
      }
      .check {
        display: flex;
        gap: 0.4rem;
        align-items: baseline;
        font-size: 0.85rem;
        overflow-wrap: anywhere;
      }
      .facts {
        margin: 0;
        padding-left: 1.1rem;
        color: var(--muted);
      }
      .facts li {
        overflow-wrap: anywhere;
      }
      .made {
        margin: 0;
        overflow-wrap: anywhere;
      }
      p {
        margin: 0;
      }
      .problem {
        color: var(--danger, var(--red));
      }
      .warn-line {
        color: var(--amber);
      }
    `,
  ],
})
export class StartLinkComponent {
  private readonly api = inject(ApiService);
  protected readonly auth = inject(AuthService);
  protected readonly picker = inject(FolderPickerService);
  protected readonly computer = computerNoun;
  protected readonly nameMax = PROJECT_NAME_MAX;
  protected readonly other = OTHER;

  /** The running teams that may lead one: none that works for another. */
  readonly leaders = input<TeamView[]>([]);
  readonly preset = input<LinkPreset | null>(null);
  /** The part chosen names a template: the sheet starts from it. */
  readonly template = output<string>();

  protected readonly leaderId = linkedSignal(() => this.preset()?.team ?? '');
  readonly leader = computed(() => this.leaders().find((l) => l.id === this.leaderId()) ?? null);
  /** The request it is started from, while its team is the one chosen. */
  protected readonly request = computed(() => {
    const p = this.preset();
    return p?.request && p.team === this.leaderId() ? p.request : null;
  });
  /** The teams that team's template names and nobody started. */
  protected readonly parts = computed<TeamSlot[]>(() =>
    (this.leader()?.teamSlots ?? []).filter((s) => !s.started),
  );
  protected readonly slotId = linkedSignal(() => {
    const p = this.preset();
    const named = p?.team === this.leaderId() ? p.slot?.id : undefined;
    return named ?? this.parts()[0]?.id ?? OTHER;
  });
  protected readonly slot = computed<TeamSlot | null>(
    () => this.request()?.slot ?? this.parts().find((s) => s.id === this.slotId()) ?? null,
  );
  /** A part with a repository of its own is never a copy. */
  readonly place = linkedSignal<Place>(() =>
    this.auth.isDesktop() && !this.slot()?.mount ? 'copy' : 'folder',
  );
  protected readonly owns = linkedSignal(() => (this.slot()?.owns ?? []).join('\n'));
  /** For a repository of its own: its folder of the whole. */
  protected readonly mount = linkedSignal(() => this.slot()?.mount ?? '');
  protected readonly plans = signal<LinkPlans>('lead');
  protected readonly name = linkedSignal(() => {
    const l = this.leader();
    return l ? `${l.label}-${this.slot()?.id ?? 'team'}` : '';
  });
  protected readonly parent = linkedSignal(() => {
    const l = this.leader();
    return l ? folderAbove(l.project) : '';
  });
  /** The copy, once it was made for this team (a start refused after that
   * uses it again). */
  protected readonly made = linkedSignal<string, string>({
    source: () => `${this.leaderId()}\n${this.parent()}\n${this.name()}`,
    computation: () => '',
  });
  protected readonly preview = signal<CopyPreview | null>(null);
  protected readonly previewError = signal('');

  /** Why the copy cannot be made as it stands ('' when it can). */
  protected readonly problem = computed(() => {
    const name = this.name().trim();
    const bad = name ? projectNameProblem(name) : tr('Give the new folder a name.');
    if (bad) return bad;
    if (this.previewError()) return this.previewError();
    const p = this.preview();
    if (p?.exists) {
      return tr('{folder} exists already: give the copy another name, or choose that folder.', {
        folder: p.path,
      });
    }
    if (p && !p.fits) {
      return tr('The copy takes {size}, and {free} is free there.', {
        size: formatBytes(p.needsBytes),
        free: formatBytes(p.freeBytes ?? 0),
      });
    }
    return '';
  });

  /** Nobody leads it, or what was chosen can start. */
  readonly ready = computed(() => {
    if (!this.leader()) return true;
    if (lines(this.owns()).length > MAX_OWNS) return false;
    return this.place() === 'folder' || !!this.made() || !this.problem();
  });

  /** The team works in a copy: the sheet asks for no project. */
  readonly inCopy = computed(() => !!this.leader() && this.place() === 'copy');

  /** What the link makes of the way its goals go, for *How this team works*. */
  readonly journey = computed<JourneyLeader | null>(() => {
    const l = this.leader();
    return l && { label: l.label, plans: this.plans(), copy: this.place() === 'copy' };
  });

  private asked = 0;

  constructor() {
    // The part chosen says which template it is started from.
    effect(() => {
      const t = this.slot()?.template;
      if (t) untracked(() => this.template.emit(t));
    });
    // What the copy would hold and take, once the fields are left alone.
    effect((done) => {
      const l = this.leader();
      const body = { project: l?.project ?? '', parent: this.parent().trim() };
      const name = this.name().trim();
      const off = !l || !this.inCopy() || !!this.made() || !!projectNameProblem(name || ' ');
      this.preview.set(null);
      this.previewError.set('');
      if (off) return;
      const timer = setTimeout(() => void this.look({ ...body, name }), 300);
      done(() => clearTimeout(timer));
    });
  }

  private async look(body: { project: string; parent: string; name: string }): Promise<void> {
    const n = ++this.asked;
    try {
      const p = await this.api.previewCopy(body);
      if (n === this.asked) this.preview.set(p);
    } catch (e) {
      if (n === this.asked) this.previewError.set(describeError(e).text);
    }
  }

  protected async chooseParent(): Promise<void> {
    const picked = await this.picker.pick(this.parent());
    if (picked) this.parent.set(picked);
  }

  protected size(n: number): string {
    return formatBytes(n);
  }

  /** "1,204 files of main, 38 MB: 22 GB is free there." */
  protected room(p: CopyPreview): string {
    const facts = { n: p.files, branch: p.branch ?? '', size: formatBytes(p.needsBytes) };
    return p.freeBytes === undefined
      ? tr('{n} files of {branch}, {size}.', facts)
      : tr('{n} files of {branch}, {size}; {free} is free there.', {
          ...facts,
          free: formatBytes(p.freeBytes),
        });
  }

  /** The folder the team starts in when it works in a copy: made now, or
   * for the start before. */
  async prepare(): Promise<string> {
    const l = this.leader();
    if (this.made()) return this.made();
    const copy = await this.api.makeCopy({
      project: l?.project ?? '',
      parent: this.parent().trim(),
      name: this.name().trim(),
    });
    this.made.set(copy.path);
    return copy.path;
  }

  /** `ledBy` of the start; undefined: no team leads it. */
  link(): StartLink | undefined {
    const l = this.leader();
    if (!l) return undefined;
    const owns = lines(this.owns());
    const request = this.request()?.id;
    const slot = request === undefined ? this.slot()?.id : undefined;
    // (The part says it already, unless you changed it.)
    const mount = this.mount().trim();
    const named = this.place() === 'folder' && mount !== (this.slot()?.mount ?? '');
    return {
      team: l.id,
      plans: this.plans(),
      owns,
      ...(named ? { mount } : {}),
      ...(slot ? { slot } : {}),
      ...(request === undefined ? {} : { request }),
    };
  }
}
