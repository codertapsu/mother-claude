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

import { ApiError, ApiService } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { MachineScopes } from '../../core/machine-scope';
import { grantedByPeer } from '../../core/machines';
import { MachinesService } from '../../core/machines.service';
import { NoticeService } from '../../core/notice.service';
import { PlaceNames, SkillDone, SkillLook, SkillPlace, placeText } from '../../core/skills';
import { skillError } from '../../core/skills-text';
import { IconComponent } from '../icon.component';
import { SheetComponent } from '../sheet.component';
import { SkillLookComponent } from './skill-look.component';
import { SkillNotices } from './skill-notices';
import { SkillPlaceComponent, SkillSession } from './skill-place.component';

/** The skill a sheet shows. */
export interface SkillRef {
  place: SkillPlace;
  name: string;
  /** What its place is called ({@link placeText}). */
  names?: PlaceNames;
}

type Mode = 'look' | 'edit' | 'move' | 'computer' | 'remove';

/**
 * One skill that is there (docs/SKILLS.md): everything in it, and what can be
 * done with it — *Use it elsewhere…* (moved to a session, a project or every
 * session, or copied with *Keep it where it is too*), *Copy to another
 * computer…*, *Edit* its `SKILL.md`, *Remove*. A skill that is a link is only
 * copied, or its link removed. Each change can be undone for a week, on the
 * Skills page.
 */
@Component({
  selector: 'mc-skill-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, SheetComponent, SkillLookComponent, SkillPlaceComponent, TPipe],
  template: `
    <mc-sheet [open]="!!skill()" size="wide" [title]="skill()?.name ?? ''" (closed)="closed.emit()">
      @if (skill(); as s) {
        @if (look(); as l) {
          <p class="muted small where">{{ works() }}</p>
          @if (l.linked) {
            <p class="notice small">
              {{
                'It is a link to {folder}: change it there. From here you can copy it, or remove the link.'
                  | t: { folder: l.linked }
              }}
            </p>
          }
          @switch (mode()) {
            @case ('look') {
              @if (canChange()) {
                <div class="acts">
                  <button class="btn" type="button" (click)="open('move')">
                    <mc-icon name="move" [size]="14" /> {{ 'Use it elsewhere…' | t }}
                  </button>
                  @if (computers().length) {
                    <button class="btn" type="button" (click)="open('computer')">
                      <mc-icon name="monitor" [size]="14" />
                      {{ 'Copy to another computer…' | t }}
                    </button>
                  }
                  @if (!l.linked) {
                    <button class="btn ghost" type="button" (click)="edit(l)">
                      <mc-icon name="edit" [size]="14" /> {{ 'Edit' | t }}
                    </button>
                  }
                  <button class="btn ghost" type="button" (click)="open('remove')">
                    <mc-icon name="trash" [size]="14" /> {{ 'Remove…' | t }}
                  </button>
                </div>
              }
              <mc-skill-look [look]="l" [read]="readFile" />
            }
            @case ('move') {
              <mc-skill-place
                [legend]="'Where should it work instead?' | t"
                [session]="session()"
                [except]="s.place"
                [(place)]="to"
                (names)="toNames.set($event)"
              />
              <label class="check">
                <input
                  type="checkbox"
                  [checked]="keep() || !!l.linked"
                  [disabled]="!!l.linked"
                  (change)="keep.set($any($event.target).checked)"
                />
                <span>{{ 'Keep it where it is too' | t }}</span>
              </label>
              @if (taken()) {
                <div class="notice warn small" role="alert">
                  {{
                    'There is already a skill named {name} there. Replace it? You can undo that.'
                      | t: { name: s.name }
                  }}
                </div>
              }
              <div class="acts">
                <button
                  class="btn primary"
                  type="button"
                  [disabled]="busy() || !to()"
                  (click)="move(taken())"
                >
                  {{ moveLabel() }}
                </button>
                <button class="btn ghost" type="button" (click)="open('look')">
                  {{ 'Cancel' | t }}
                </button>
              </div>
            }
            @case ('computer') {
              <fieldset class="computers">
                <legend>{{ 'Which computer?' | t }}</legend>
                @for (c of computers(); track c.id) {
                  <label>
                    <input
                      type="radio"
                      name="skill-computer"
                      [value]="c.id"
                      [checked]="computer() === c.id"
                      (change)="computer.set(c.id)"
                    />
                    <span>{{ c.name }}</span>
                  </label>
                }
              </fieldset>
              <p class="muted small">
                {{
                  'It is copied there for every session on that computer. The one here stays as it is.'
                    | t
                }}
              </p>
              @if (taken()) {
                <div class="notice warn small" role="alert">
                  {{
                    'There is already a skill named {name} there. Replace it? You can undo that.'
                      | t: { name: nameThere() || s.name }
                  }}
                </div>
              }
              <div class="acts">
                <button
                  class="btn primary"
                  type="button"
                  [disabled]="busy() || !computer()"
                  (click)="copyOver(taken())"
                >
                  {{ busy() ? ('Copying…' | t) : taken() ? ('Replace it' | t) : ('Copy it' | t) }}
                </button>
                <button class="btn ghost" type="button" (click)="open('look')">
                  {{ 'Cancel' | t }}
                </button>
              </div>
            }
            @case ('edit') {
              <label class="field">
                <span class="field-label">SKILL.md</span>
                <textarea
                  rows="18"
                  spellcheck="false"
                  [value]="text()"
                  (input)="text.set($any($event.target).value)"
                ></textarea>
              </label>
              <div class="acts">
                <button
                  class="btn primary"
                  type="button"
                  [disabled]="busy() || !text().trim() || text() === l.text"
                  (click)="save(l)"
                >
                  {{ busy() ? ('Saving…' | t) : ('Save' | t) }}
                </button>
                <button class="btn ghost" type="button" (click)="open('look')">
                  {{ 'Cancel' | t }}
                </button>
              </div>
            }
            @case ('remove') {
              <p>
                {{
                  l.linked
                    ? ('Remove the link? The skill itself stays where it is.' | t)
                    : machine
                      ? ('Remove {name}? You can undo it for a week, on the Skills page of {computer}.'
                        | t: { name: s.name, computer: machine.name() })
                      : ('Remove {name}? You can undo it for a week.' | t: { name: s.name })
                }}
              </p>
              <div class="acts">
                <button class="btn danger" type="button" [disabled]="busy()" (click)="remove()">
                  {{ busy() ? ('Removing…' | t) : ('Remove' | t) }}
                </button>
                <button class="btn ghost" type="button" (click)="open('look')">
                  {{ 'Keep it' | t }}
                </button>
              </div>
            }
          }
        } @else if (!error()) {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        }
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
      p {
        margin: 0.25rem 0 0.6rem;
        overflow-wrap: anywhere;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin: 0.5rem 0 0.9rem;
      }
      .check {
        display: flex;
        gap: 0.5rem;
        align-items: center;
        margin: 0.6rem 0;
      }
      .computers {
        border: 0;
        margin: 0.5rem 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .computers legend {
        font-weight: 500;
        margin-bottom: 0.4rem;
        padding: 0;
      }
      .computers label {
        display: flex;
        gap: 0.5rem;
        align-items: center;
      }
      textarea {
        width: 100%;
        font-family: var(--mono);
        resize: vertical;
      }
      @media (min-width: 768px) {
        textarea {
          font-size: 0.82rem;
        }
      }
    `,
  ],
})
export class SkillSheetComponent {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);
  private readonly said = inject(SkillNotices);
  private readonly machines = inject(MachinesService);
  private readonly scopes = inject(MachineScopes);
  /** Another computer's (none: this computer's). */
  protected readonly machine = inject(MachineContext, { optional: true });

  /** The skill (null: closed). */
  readonly skill = input<SkillRef | null>(null);
  readonly canChange = input(false);
  /** Opened from a session: its own places come first. */
  readonly session = input<SkillSession | null>(null);
  readonly closed = output<void>();
  readonly changed = output<SkillDone>();

  protected readonly mode = signal<Mode>('look');
  protected readonly look = signal<SkillLook | null>(null);
  protected readonly text = signal('');
  protected readonly to = signal<SkillPlace | null>(null);
  protected readonly toNames = signal<PlaceNames>({});
  protected readonly keep = signal(false);
  protected readonly computer = signal('');
  /** The name it gets on the other computer: an old skill's may be one a new
   * skill cannot have. */
  protected readonly nameThere = signal('');
  protected readonly taken = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected readonly works = computed(() => {
    const s = this.skill();
    return s ? tr('It works {where}.', { where: placeText(s.place, s.names) }) : '';
  });
  /** The computers it can be copied to: on, and letting this one do it. */
  protected readonly computers = computed(() => {
    const peers = this.machine ? [] : (this.machines.view()?.peers ?? []);
    return peers
      .filter((p) => p.online && p.capabilities.includes('skills'))
      .filter((p) => grantedByPeer(p, 'control') && grantedByPeer(p, 'dangerous'))
      .map((p) => ({ id: p.id, name: p.name }));
  });
  protected readonly moveLabel = computed(() => {
    if (this.busy()) return tr('Moving…');
    if (this.taken()) return tr('Replace it');
    return this.keep() || this.look()?.linked ? tr('Copy it there') : tr('Move it there');
  });
  protected readonly readFile = (path: string) => {
    const s = this.skill()!;
    return this.api.getSkillFile(s.place, s.name, path);
  };

  constructor() {
    this.machines.start();
    effect(() => {
      const s = this.skill();
      untracked(() => {
        this.look.set(null);
        this.busy.set(false);
        this.open('look');
        if (s) void this.load(s);
      });
    });
    effect(() => {
      this.to();
      this.computer();
      untracked(() => this.taken.set(false));
    });
  }

  private async load(s: SkillRef): Promise<void> {
    try {
      const look = await this.api.getSkill(s.place, s.name);
      if (this.skill() === s) this.look.set(look);
    } catch (e) {
      if (this.skill() === s) this.error.set(skillError(e));
    }
  }

  protected open(mode: Mode): void {
    this.mode.set(mode);
    this.error.set('');
    this.taken.set(false);
    this.keep.set(false);
    this.to.set(null);
    this.computer.set(mode === 'computer' ? (this.computers()[0]?.id ?? '') : '');
  }

  protected edit(l: SkillLook): void {
    this.text.set(l.text);
    this.open('edit');
  }

  /** Runs a change of the skill shown; closes its sheet when it was made. What
   * it says of another one opened meanwhile is told, not shown there. */
  private async act(
    run: () => Promise<SkillDone>,
    ok: (done: SkillDone) => string,
    api = this.api,
  ): Promise<void> {
    if (this.busy()) return;
    const of = this.skill();
    const shown = () => this.skill() === of;
    this.busy.set(true);
    this.error.set('');
    try {
      const done = await run();
      this.said.tell(ok(done), done, api);
      this.changed.emit(done);
      if (shown()) this.closed.emit();
    } catch (e) {
      if (!shown()) this.notices.error(e, undefined, of?.name);
      else if (e instanceof ApiError && e.code === 'skill_exists') this.taken.set(true);
      else if (e instanceof ApiError && e.code === 'skill_changed' && of) await this.reread(of);
      else this.error.set(skillError(e));
    } finally {
      if (shown()) this.busy.set(false);
    }
  }

  /** It was changed while somebody was editing it: what they typed stays, and
   * saving again is over the other change. */
  private async reread(s: SkillRef): Promise<void> {
    await this.load(s);
    if (this.skill() === s && !this.error()) {
      this.error.set(
        tr(
          'It was changed meanwhile. What you typed is still here: Save now replaces the other change.',
        ),
      );
    }
  }

  protected move(replace: boolean): Promise<void> {
    const [s, to] = [this.skill(), this.to()];
    if (!s || !to) return Promise.resolve();
    const keep = this.keep() || !!this.look()?.linked;
    const names = this.toNames();
    return this.act(
      () => this.api.moveSkill({ from: s.place, name: s.name, to, keep, replace }),
      (done) =>
        tr('{name} works {where}.', { name: done.name, where: placeText(done.place, names) }),
    );
  }

  /** The files go over in this browser: the other computer reads and checks
   * them as it does any new skill. */
  protected copyOver(replace: boolean): Promise<void> {
    const [s, id] = [this.skill(), this.computer()];
    if (!s || !id) return Promise.resolve();
    const there = this.scopes.api(id);
    return this.act(
      async () => {
        const files = await this.api.getSkillFiles(s.place, s.name);
        const { read, skills } = await there.readSkills({ from: 'files', files, name: s.name });
        const place: SkillPlace = { level: 'everywhere' };
        const name = skills[0]?.name || s.name;
        this.nameThere.set(name);
        return there.addSkill({ read, index: 0, name, place, replace });
      },
      (done) =>
        tr('{name} is on {computer} too.', {
          name: done.name,
          computer: this.machines.nameOf(id),
        }),
      there,
    );
  }

  protected save(l: SkillLook): Promise<void> {
    const s = this.skill();
    if (!s) return Promise.resolve();
    // A text field knows one kind of line ending.
    const typed = this.text();
    const text = l.text.includes('\r\n') ? typed.replace(/\r?\n/g, '\r\n') : typed;
    return this.act(
      () => this.api.editSkill({ place: s.place, name: s.name, rev: l.rev, text }),
      (done) => tr('{name} is changed.', { name: done.name }),
    );
  }

  protected remove(): Promise<void> {
    const s = this.skill();
    if (!s) return Promise.resolve();
    return this.act(
      () => this.api.removeSkill(s.place, s.name),
      (done) => tr('{name} is removed.', { name: done.name }),
    );
  }
}
