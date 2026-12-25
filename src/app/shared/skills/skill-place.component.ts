import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  WritableSignal,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  untracked,
} from '@angular/core';

import { DEFAULT_ACCOUNT } from '../../core/accounts';
import { AccountsService } from '../../core/accounts.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { PlaceNames, SkillPlace, lastPart, samePlace } from '../../core/skills';
import { SkillLists } from './skill-lists';

/** The session a sheet was opened from. */
export interface SkillSession {
  id: string;
  name: string;
  /** Its project's folder, where its skills are read from. */
  project?: string;
  /** Its account (a directory account's sessions read that one's skills),
   * and its name where there are several. */
  account?: string;
  accountName?: string;
  /** It can have skills of its own. */
  can: boolean;
  /** Else why not. */
  why?: string;
}

type Level = SkillPlace['level'];

/**
 * Where a skill applies (docs/SKILLS.md): one session, a project or every
 * session on the computer. Opened from a session, the first two are that
 * session and its project; elsewhere they are chosen from a list.
 */
@Component({
  selector: 'mc-skill-place',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    <fieldset class="places">
      <legend>{{ legend() }}</legend>
      @for (o of options(); track o.level) {
        <label class="place" [class.off]="o.off">
          <input
            type="radio"
            name="skill-place"
            [value]="o.level"
            [checked]="level() === o.level"
            [disabled]="!!o.off"
            (change)="pick(o.level)"
          />
          <span>
            <strong>{{ o.label }}</strong>
            <span class="muted small">{{ o.off || o.hint }}</span>
          </span>
        </label>
      }
    </fieldset>
    @if (level() === 'session' && !session()) {
      <label class="field">
        <span class="field-label">{{ 'Session' | t }}</span>
        <select (change)="choose(sessionId, $any($event.target).value)">
          <option value="" [selected]="!sessionId()">{{ 'Choose a session…' | t }}</option>
          @for (s of lists.sessions(); track s.id) {
            <option [value]="s.id" [selected]="s.id === sessionId()">
              {{ s.name }} — {{ s.projectName }}
            </option>
          }
        </select>
        <span class="field-hint">{{
          'Sessions running in a terminal or an editor are not listed: nothing can be added to one of them alone.'
            | t
        }}</span>
      </label>
    }
    @if (level() === 'project' && !session()?.project) {
      <label class="field">
        <span class="field-label">{{ 'Project' | t }}</span>
        <select (change)="choose(project, $any($event.target).value)">
          <option value="" [selected]="!project()">{{ 'Choose a project…' | t }}</option>
          @for (p of lists.projects(); track p) {
            <option [value]="p" [selected]="p === project()">{{ last(p) }} — {{ p }}</option>
          }
        </select>
      </label>
    }
    @if (level() === 'everywhere' && !session() && homes().length > 1) {
      <label class="field">
        <span class="field-label">{{ 'Claude account' | t }}</span>
        <select (change)="choose(account, $any($event.target).value)">
          @for (a of homes(); track a.id) {
            <option [value]="a.id" [selected]="a.id === account()">{{ a.name }}</option>
          }
        </select>
        <span class="field-hint">{{ 'Each account keeps its own skills.' | t }}</span>
      </label>
    }
    @if (lists.error() && level() !== 'everywhere' && !session()) {
      <p class="notice error small" role="alert">{{ lists.error() }}</p>
    }
  `,
  styles: [
    `
      .places {
        border: 0;
        margin: 0.75rem 0 0.5rem;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      legend {
        font-weight: 500;
        margin-bottom: 0.4rem;
        padding: 0;
      }
      .place {
        display: flex;
        gap: 0.5rem;
        align-items: flex-start;
      }
      .place span {
        display: flex;
        flex-direction: column;
        min-width: 0;
      }
      .place strong {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      .place.off strong {
        color: var(--muted);
      }
      .field {
        margin: 0.5rem 0;
      }
      select {
        max-width: 100%;
      }
    `,
  ],
})
export class SkillPlaceComponent implements OnInit {
  protected readonly lists = inject(SkillLists);
  private readonly accounts = inject(AccountsService);
  private readonly machine = inject(MachineContext, { optional: true });

  /** The question asked. */
  readonly legend = input(tr('Where should it work?'));
  /** The session this was opened from. */
  readonly session = input<SkillSession | null>(null);
  /** Where the skill is already: not offered. */
  readonly except = input<SkillPlace | null>(null);
  /** The place chosen; null until one is. */
  readonly place = model<SkillPlace | null>(null);
  /** What it is called, where that is not plain ({@link placeText}). */
  readonly names = output<PlaceNames>();

  protected readonly level = signal<Level | null>(null);
  protected readonly sessionId = signal('');
  protected readonly project = signal('');
  protected readonly account = signal(DEFAULT_ACCOUNT);
  protected readonly last = lastPart;

  /** The accounts with skills of their own (a token account uses the
   * Default's). */
  protected readonly homes = computed(() =>
    this.accounts.list().filter((a) => a.id === DEFAULT_ACCOUNT || a.kind !== 'token'),
  );
  protected readonly options = computed(() => {
    const from = this.session();
    const except = this.except();
    const computer = this.machine
      ? tr('Everywhere on {name}', { name: this.machine.name() })
      : tr('Everywhere on this {computer}', { computer: computerNoun() });
    const there = (p: SkillPlace) =>
      !!except && samePlace(except, p) ? tr('It is there already.') : '';
    const all: { level: Level; label: string; hint: string; off: string }[] = [
      {
        level: 'session',
        label: from ? tr('Only this session') : tr('Only one session'),
        hint: tr('It keeps the skill when you continue or restart it here.'),
        off: from
          ? from.can
            ? there({ level: 'session', session: from.id })
            : (from.why ?? '')
          : '',
      },
      {
        level: 'project',
        label: from?.project
          ? tr('This project: {name}', { name: lastPart(from.project) })
          : tr('A project'),
        hint: tr(
          'Every session in its folder. It is saved there, in .claude/skills: commit it to share it.',
        ),
        off: from?.project ? there({ level: 'project', project: from.project }) : '',
      },
      {
        level: 'everywhere',
        label: computer,
        hint: from?.accountName
          ? tr('Every session of the account {name}, also in a terminal or an editor.', {
              name: from.accountName,
            })
          : tr('Every session, also the ones in a terminal or an editor.'),
        off:
          from || this.homes().length < 2
            ? there({ level: 'everywhere', account: from?.account })
            : '',
      },
    ];
    return all.filter((o) => o.level !== 'project' || !from || from.project);
  });

  constructor() {
    void this.accounts.ensureLoaded();
    // They were read again: what was chosen may be gone, or have its name
    // only now.
    effect(() => {
      const [sessions, projects] = [this.lists.sessions(), this.lists.projects()];
      this.homes();
      untracked(() => {
        if (!this.level() || this.session()) return;
        if (this.lists.known()) {
          if (!sessions.some((s) => s.id === this.sessionId())) this.sessionId.set('');
          if (!projects.includes(this.project())) this.project.set('');
        }
        this.commit();
      });
    });
  }

  /** Opened with a place already meant (a sheet makes this anew each time it
   * opens). */
  ngOnInit(): void {
    const at = this.place();
    if (!at) return;
    if (at.level === 'session') this.sessionId.set(at.session);
    if (at.level === 'project') this.project.set(at.project);
    if (at.level === 'everywhere') this.account.set(at.account ?? DEFAULT_ACCOUNT);
    this.pick(at.level);
  }

  private chosen(): SkillPlace | null {
    const from = this.session();
    switch (this.level()) {
      case 'session': {
        const session = from?.id ?? this.sessionId();
        return session ? { level: 'session', session } : null;
      }
      case 'project': {
        const project = from?.project ?? this.project();
        return project ? { level: 'project', project } : null;
      }
      case 'everywhere': {
        const account = from ? from.account : this.account();
        return account ? { level: 'everywhere', account } : { level: 'everywhere' };
      }
      default:
        return null;
    }
  }

  /** The place is another one, or is called otherwise. */
  private commit(): void {
    const to = this.chosen();
    const now = this.place();
    // (The same one stays the same: a new object says it changed.)
    if (!(to && now && samePlace(to, now))) this.place.set(to);
    const from = this.session();
    const session = this.lists.sessions().find((s) => s.id === this.sessionId());
    const account = from
      ? from.accountName
      : this.homes().length > 1
        ? this.homes().find((a) => a.id === this.account())?.name
        : undefined;
    this.names.emit({
      ...(!from && session ? { session: session.name } : {}),
      ...(account ? { account } : {}),
      ...(this.machine ? { computer: this.machine.name() } : {}),
    });
  }

  protected pick(level: Level): void {
    this.level.set(level);
    this.commit();
    if (level !== 'everywhere' && !this.session()) void this.lists.load();
  }

  /** One was chosen from a list. */
  protected choose(from: WritableSignal<string>, value: string): void {
    from.set(value);
    this.commit();
  }
}
