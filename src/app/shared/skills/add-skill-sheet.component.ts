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

import { ApiError, ApiService, describeError } from '../../core/api.service';
import { fileSize } from '../../core/browser';
import { plural } from '../../core/data-jobs';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  SkillDone,
  SkillLook,
  SkillOffer,
  SkillPlace,
  SkillRead,
  SkillSentFile,
  SkillSource,
  skillNameFrom,
  skillNameProblem,
} from '../../core/skills';
import { IconComponent } from '../icon.component';
import { blobToBase64 } from '../images';
import { SheetComponent } from '../sheet.component';
import { SkillLookComponent } from './skill-look.component';
import { SkillPlaceComponent, SkillSession } from './skill-place.component';

type From = 'files' | 'github' | 'written';

/** What a request may carry (the server takes 16 MB of JSON). */
const SEND_MAX = 11 * 1024 * 1024;
const FILES_MAX = 2000;
/** From this many skills on, the list has a search. */
const SEARCH_FROM = 8;

/** Files a person chose, as they are sent. The top folder's name comes with
 * each path (`webkitRelativePath`), so the skill keeps it. */
async function sentFiles(files: File[]): Promise<SkillSentFile[]> {
  return Promise.all(
    files.map(async (f) => ({
      path: f.webkitRelativePath || f.name,
      data: await blobToBase64(f),
    })),
  );
}

/** What a skill never needs: not worth sending. */
function litter(path: string): boolean {
  return /(^|\/)(\.git|\.hg|\.svn|node_modules|__pycache__|__MACOSX|\.venv)\//.test(path);
}

/**
 * *Add a skill* (docs/SKILLS.md): from a folder or a file on the device the
 * person is at, from GitHub, or written here. It is read first and shown
 * whole — what it is for, what it could do, every file — then added where
 * they choose: one session, a project or everywhere. A folder or a
 * repository with several offers each; one after the other can be added.
 */
@Component({
  selector: 'mc-add-skill-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, SheetComponent, SkillLookComponent, SkillPlaceComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" size="wide" [title]="title()" (closed)="closed.emit()">
      @if (open()) {
        @if (look(); as l) {
          @if (read()!.skills.length > 1) {
            <button class="btn ghost small back" type="button" (click)="toList()">
              <mc-icon name="back" [size]="14" /> {{ 'All {n} skills' | t: { n: count() } }}
            </button>
          }
          <mc-skill-look [look]="l" [read]="readFile" />
          @if (!l.problem) {
            <label class="field name">
              <span class="field-label">{{ 'Name' | t }}</span>
              <input
                type="text"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                [value]="name()"
                (input)="named($any($event.target))"
              />
              <span class="field-hint">{{
                nameProblem() || ('You call it with {command}.' | t: { command: command() })
              }}</span>
            </label>
            <mc-skill-place [session]="session()" [(place)]="place" />
            @if (taken()) {
              <div class="notice warn small" role="alert">
                {{
                  'There is already a skill named {name} there. Replace it? You can undo that.'
                    | t: { name: name() }
                }}
              </div>
            }
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="acts">
              <button
                class="btn primary"
                type="button"
                [disabled]="busy() || !!nameProblem() || !place()"
                (click)="add(taken())"
              >
                {{ busy() ? ('Adding…' | t) : taken() ? ('Replace it' | t) : ('Add it' | t) }}
              </button>
              <button class="btn ghost" type="button" (click)="closed.emit()">
                {{ 'Cancel' | t }}
              </button>
            </div>
          }
        } @else if (read(); as r) {
          <button class="btn ghost small back" type="button" (click)="toStart()">
            <mc-icon name="back" [size]="14" /> {{ 'Another source' | t }}
          </button>
          @if (r.skills.length >= searchFrom) {
            <input
              class="search"
              type="search"
              [attr.aria-label]="'Search these skills' | t"
              [placeholder]="'Search these skills' | t"
              [value]="query()"
              (input)="query.set($any($event.target).value)"
            />
          }
          <ul class="found">
            @for (s of matching(); track s.index) {
              <li>
                <button type="button" [disabled]="busy()" (click)="see(s)">
                  <span class="line">
                    <strong>{{ s.name || s.at || ('Without a name' | t) }}</strong>
                    @if (done().includes(s.index)) {
                      <span class="badge ok">{{ 'Added' | t }}</span>
                    }
                    <span class="muted small">{{ files(s.files) }} · {{ size(s.bytes) }}</span>
                  </span>
                  <span class="muted small desc">{{ s.problem || s.description }}</span>
                </button>
              </li>
            } @empty {
              <li class="muted small">{{ 'No skill matches.' | t }}</li>
            }
          </ul>
          @if (r.more) {
            <p class="muted small">
              {{
                '{n} more are not shown. Give the link to one folder to see them.'
                  | t: { n: r.more }
              }}
            </p>
          }
          @if (error()) {
            <p class="notice error small" role="alert">{{ error() }}</p>
          }
          @if (done().length) {
            <div class="acts">
              <button class="btn primary" type="button" (click)="closed.emit()">
                {{ 'Done' | t }}
              </button>
            </div>
          }
        } @else {
          <div class="segmented" role="group" [attr.aria-label]="'Where it comes from' | t">
            @for (o of sources; track o.from) {
              <button type="button" [attr.aria-pressed]="from() === o.from" (click)="start(o.from)">
                {{ o.label | t }}
              </button>
            }
          </div>
          @switch (from()) {
            @case ('files') {
              <p class="small">
                {{
                  'A skill is a folder with a file named SKILL.md in it. A .zip or .skill file works too.'
                    | t
                }}
              </p>
              <div class="acts">
                <button
                  class="btn primary"
                  type="button"
                  [disabled]="busy()"
                  (click)="folder.click()"
                >
                  <mc-icon name="folder" [size]="15" /> {{ 'Choose a folder…' | t }}
                </button>
                <button class="btn" type="button" [disabled]="busy()" (click)="file.click()">
                  <mc-icon name="file" [size]="15" /> {{ 'Choose a file…' | t }}
                </button>
              </div>
              <input
                #folder
                hidden
                type="file"
                webkitdirectory
                multiple
                data-of="folder"
                (change)="chosen(folder)"
              />
              <input
                #file
                hidden
                type="file"
                accept=".zip,.skill,.md"
                data-of="file"
                (change)="chosen(file)"
              />
            }
            @case ('github') {
              <form (submit)="readLink($event)">
                <label class="field">
                  <span class="field-label">{{ 'GitHub address' | t }}</span>
                  <input
                    type="text"
                    name="link"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    placeholder="https://github.com/anthropics/skills"
                    [value]="link()"
                    (input)="link.set($any($event.target).value)"
                  />
                  <span class="field-hint">{{
                    'A public repository or a folder in one. owner/repo and a line like “npx skills add …” work too.'
                      | t
                  }}</span>
                </label>
                <div class="acts">
                  <button class="btn primary" type="submit" [disabled]="busy() || !link().trim()">
                    {{ busy() ? ('Reading…' | t) : ('Look at it' | t) }}
                  </button>
                </div>
              </form>
            }
            @case ('written') {
              <form (submit)="write($event)">
                <label class="field">
                  <span class="field-label">{{ 'Name' | t }}</span>
                  <input
                    type="text"
                    name="name"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    placeholder="release-notes"
                    [value]="name()"
                    (input)="named($any($event.target))"
                  />
                </label>
                <label class="field">
                  <span class="field-label">{{ 'What it is for, and when to use it' | t }}</span>
                  <textarea
                    name="description"
                    rows="2"
                    [placeholder]="
                      'Writes release notes from the commits since the last tag. Use it when I ask for release notes.'
                        | t
                    "
                    [value]="description()"
                    (input)="description.set($any($event.target).value)"
                  ></textarea>
                  <span class="field-hint">{{
                    'Claude reads this to know when the skill fits.' | t
                  }}</span>
                </label>
                <label class="field">
                  <span class="field-label">{{ 'What Claude should do' | t }}</span>
                  <textarea
                    name="instructions"
                    rows="8"
                    [value]="instructions()"
                    (input)="instructions.set($any($event.target).value)"
                  ></textarea>
                </label>
                <div class="acts">
                  <button
                    class="btn primary"
                    type="submit"
                    [disabled]="
                      busy() || !!nameProblem() || !description().trim() || !instructions().trim()
                    "
                  >
                    {{ 'Next' | t }}
                  </button>
                </div>
              </form>
            }
          }
          @if (busy()) {
            <p class="muted small" role="status">{{ 'Reading…' | t }}</p>
          }
          @if (error()) {
            <p class="notice error small" role="alert">{{ error() }}</p>
          }
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
      p {
        margin: 0.75rem 0 0.5rem;
      }
      .segmented {
        margin-top: 0.25rem;
      }
      .field {
        margin: 0.75rem 0;
      }
      .field input,
      .field textarea {
        width: 100%;
        font: inherit;
      }
      .field textarea {
        resize: vertical;
      }
      .name input,
      input[name='link'],
      input[name='name'] {
        font-family: var(--mono);
        font-size: 0.9rem;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin: 0.75rem 0 0.25rem;
      }
      .back {
        margin: 0 0 0.6rem;
      }
      .search {
        width: 100%;
        font: inherit;
        margin-bottom: 0.4rem;
      }
      .found {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      .found li {
        border-top: 1px solid var(--border);
      }
      .found li:first-child {
        border-top: 0;
      }
      .found li.muted {
        padding: 0.6rem 0;
      }
      .found button {
        appearance: none;
        width: 100%;
        border: 0;
        background: transparent;
        color: inherit;
        font: inherit;
        text-align: left;
        padding: 0.6rem 0.4rem;
        border-radius: 0.4rem;
        cursor: pointer;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
        min-width: 0;
      }
      .found button:hover:not(:disabled) {
        background: var(--panel-2);
      }
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.5rem;
      }
      .line strong {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      .desc {
        display: -webkit-box;
        -webkit-line-clamp: 2;
        -webkit-box-orient: vertical;
        overflow: hidden;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class AddSkillSheetComponent {
  private readonly api = inject(ApiService);

  readonly open = input(false);
  /** Opened from a session: its own places come first. */
  readonly session = input<SkillSession | null>(null);
  /** The place offered first. */
  readonly first = input<SkillPlace | null>(null);
  readonly closed = output<void>();
  readonly added = output<SkillDone>();

  protected readonly sources: { from: From; label: string }[] = [
    { from: 'files', label: 'Folder or file' },
    { from: 'github', label: 'GitHub' },
    { from: 'written', label: 'Write it' },
  ];
  protected readonly searchFrom = SEARCH_FROM;
  protected readonly size = fileSize;
  protected readonly files = (n: number) => plural(n, 'file');

  protected readonly from = signal<From>('files');
  protected readonly link = signal('');
  protected readonly description = signal('');
  protected readonly instructions = signal('');
  protected readonly read = signal<SkillRead | null>(null);
  protected readonly query = signal('');
  protected readonly look = signal<SkillLook | null>(null);
  private readonly index = signal(0);
  protected readonly name = signal('');
  protected readonly place = signal<SkillPlace | null>(null);
  /** Another one has its name there: replaced only when asked. */
  protected readonly taken = signal(false);
  /** The skills of this read that were added. */
  protected readonly done = signal<number[]>([]);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected readonly title = computed(() => {
    const l = this.look();
    return l ? l.name || tr('Add a skill') : tr('Add a skill');
  });
  protected readonly count = computed(() => this.read()?.skills.length ?? 0);
  protected readonly nameProblem = computed(() => skillNameProblem(this.name()));
  protected readonly command = computed(() =>
    this.place()?.level === 'session' ? `/session:${this.name()}` : `/${this.name()}`,
  );
  protected readonly matching = computed<SkillOffer[]>(() => {
    const words = this.query().toLowerCase().split(/\s+/).filter(Boolean);
    return (this.read()?.skills ?? []).filter((s) =>
      words.every((w) => `${s.name} ${s.at} ${s.description}`.toLowerCase().includes(w)),
    );
  });
  /** One of its files, as `mc-skill-look` asks for it. */
  protected readonly readFile = (path: string) =>
    this.api.getReadSkillFile(this.read()?.read ?? '', this.index(), path);

  constructor() {
    // Each opening starts anew.
    effect(() => {
      if (!this.open()) return;
      untracked(() => {
        this.start('files');
        this.link.set('');
        this.name.set('');
        this.description.set('');
        this.instructions.set('');
      });
    });
    // A name or a place that changed may be free.
    effect(() => {
      this.name();
      this.place();
      untracked(() => this.taken.set(false));
    });
  }

  protected start(from: From): void {
    this.from.set(from);
    this.toStart();
  }

  protected toStart(): void {
    this.read.set(null);
    this.look.set(null);
    this.query.set('');
    this.done.set([]);
    this.error.set('');
    this.place.set(this.first());
  }

  protected toList(): void {
    this.look.set(null);
    this.error.set('');
  }

  /** The name as it is typed, in the letters a name can have: a space
   * becomes a hyphen. */
  protected named(field: HTMLInputElement): void {
    this.name.set(skillNameFrom(field.value));
    field.value = this.name();
  }

  protected async chosen(input: HTMLInputElement): Promise<void> {
    const files = [...(input.files ?? [])];
    // The same one can be chosen again.
    input.value = '';
    if (!files.length) return;
    const only = files.length === 1 ? files[0] : null;
    const wanted = files.filter((f) => !litter(f.webkitRelativePath || f.name));
    const bytes = wanted.reduce((n, f) => n + f.size, 0);
    if (bytes > SEND_MAX || wanted.length > FILES_MAX) {
      this.error.set(
        tr('That is too much for skills. Choose the folder of one skill: it has a file SKILL.md.'),
      );
      return;
    }
    await this.readFrom(async () =>
      only && /\.(zip|skill)$/i.test(only.name)
        ? { from: 'zip', name: only.name, data: await blobToBase64(only) }
        : { from: 'files', files: await sentFiles(wanted) },
    );
  }

  protected async readLink(e: Event): Promise<void> {
    e.preventDefault();
    const link = this.link().trim();
    if (link) await this.readFrom(async () => ({ from: 'github', link }));
  }

  protected async write(e: Event): Promise<void> {
    e.preventDefault();
    await this.readFrom(async () => ({
      from: 'written',
      name: this.name().replace(/-+$/, ''),
      description: this.description(),
      instructions: this.instructions(),
    }));
  }

  private async readFrom(source: () => Promise<SkillSource>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const read = await this.api.readSkills(await source());
      this.read.set(read);
      this.done.set([]);
      if (read.skills.length === 1) await this.show(read.skills[0]);
    } catch (e) {
      this.read.set(null);
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected async see(s: SkillOffer): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.show(s);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  private async show(s: SkillOffer): Promise<void> {
    const look = await this.api.getReadSkill(this.read()!.read, s.index);
    this.index.set(s.index);
    this.name.set(s.name);
    this.look.set(look);
  }

  protected async add(replace: boolean): Promise<void> {
    const [read, place] = [this.read(), this.place()];
    if (!read || !place || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const done = await this.api.addSkill({
        read: read.read,
        index: this.index(),
        name: this.name().replace(/-+$/, ''),
        place,
        ...(replace ? { replace } : {}),
      });
      this.done.update((d) => [...d, this.index()]);
      this.added.emit(done);
      if (read.skills.length > 1) this.toList();
      else this.closed.emit();
    } catch (e) {
      if (e instanceof ApiError && e.code === 'skill_exists') this.taken.set(true);
      else this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
