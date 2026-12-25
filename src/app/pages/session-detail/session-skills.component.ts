import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';
import { merge } from 'rxjs';

import { DEFAULT_ACCOUNT } from '../../core/accounts';
import { AccountsService } from '../../core/accounts.service';
import { ApiError, ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { NoticeService } from '../../core/notice.service';
import { RealtimeService } from '../../core/realtime.service';
import {
  PlaceNames,
  SessionSkillsView,
  SkillGroup,
  SkillPlace,
  SkillRow,
  loadingText,
} from '../../core/skills';
import { skillText } from '../../core/skills-text';
import { IconComponent } from '../../shared/icon.component';
import { AddSkillSheetComponent } from '../../shared/skills/add-skill-sheet.component';
import { SkillSession } from '../../shared/skills/skill-place.component';
import { SkillRowsComponent } from '../../shared/skills/skill-rows.component';
import { SkillRef, SkillSheetComponent } from '../../shared/skills/skill-sheet.component';
import { SessionContext } from './session-context';

/**
 * A session's skills, on its Info tab (docs/SKILLS.md): its own, which only
 * it has and which stay with it, and — folded — the ones its project and its
 * account give it. *Add a skill…* starts with this session; a skill's sheet
 * takes it to the project or everywhere (*Use it elsewhere…*). Says when the
 * running session gets a new one, and offers to load it when that needs an
 * answer.
 */
@Component({
  selector: 'mc-session-skills',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    AddSkillSheetComponent,
    IconComponent,
    RouterLink,
    SkillRowsComponent,
    SkillSheetComponent,
    TPipe,
  ],
  template: `
    <section class="card" aria-labelledby="ss-skills">
      <div class="head">
        <h2 id="ss-skills" class="first">{{ 'Skills' | t }}</h2>
        @if (view() && canChange()) {
          <button class="btn small" type="button" (click)="adding.set(true)">
            <mc-icon name="plus" [size]="14" /> {{ 'Add a skill…' | t }}
          </button>
        }
      </div>
      @if (error()) {
        <p class="muted small">{{ error() }}</p>
      } @else if (view()) {
        @let v = view()!;
        @if (v.own.skills.length) {
          <h3>{{ 'Only this session' | t }}</h3>
          <mc-skill-rows [skills]="v.own.skills" (opened)="see(v.own, $event)" />
          @if (v.loading; as l) {
            <div class="loading" role="status">
              <span class="muted small">{{ says(l) }}</span>
              @if (canLoad() && canChange()) {
                <button class="btn small" type="button" [disabled]="busy()" (click)="loadNow()">
                  {{ busy() ? ('Loading…' | t) : ('Load now' | t) }}
                </button>
              }
            </div>
          }
        } @else if (v.can) {
          <p class="muted small">
            {{ 'None of its own yet. A skill you add here stays with this session.' | t }}
          </p>
        } @else {
          <p class="muted small">{{ words(v.why) }}</p>
        }
        @for (g of given(); track g.group.place.level) {
          <details>
            <summary>{{ g.title }}</summary>
            <mc-skill-rows [skills]="g.group.skills" (opened)="see(g.group, $event)" />
          </details>
        }
        @if (!machine) {
          <p class="more">
            <a class="btn ghost small" routerLink="/skills">
              <mc-icon name="book" [size]="14" /> {{ 'All skills…' | t }}
            </a>
          </p>
        }
      } @else {
        <p class="muted small">{{ 'Loading…' | t }}</p>
      }
    </section>

    <mc-add-skill-sheet
      [open]="adding()"
      [session]="session()"
      [first]="first()"
      (closed)="adding.set(false)"
      (added)="load()"
    />
    <mc-skill-sheet
      [skill]="open()"
      [canChange]="canChange()"
      [session]="session()"
      (closed)="open.set(null)"
      (changed)="load()"
    />
  `,
  styles: [
    `
      .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.5rem;
      }
      .head h2 {
        margin: 0;
      }
      h3 {
        margin: 0.6rem 0 0.1rem;
        font-size: 0.85rem;
        font-weight: 500;
      }
      p {
        margin: 0.5rem 0 0;
      }
      .loading {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin: 0.35rem 0;
      }
      details {
        border-top: 1px solid var(--border);
        margin-top: 0.5rem;
        padding-top: 0.5rem;
      }
      summary {
        cursor: pointer;
        font-size: 0.88rem;
      }
    `,
  ],
})
export class SessionSkillsComponent {
  protected readonly ctx = inject(SessionContext);
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);
  private readonly realtime = inject(RealtimeService);
  private readonly accounts = inject(AccountsService);
  /** Another computer's session (none: this computer's). */
  protected readonly machine = inject(MachineContext, { optional: true });

  protected readonly view = signal<SessionSkillsView | null>(null);
  protected readonly error = signal('');
  protected readonly adding = signal(false);
  protected readonly open = signal<SkillRef | null>(null);
  protected readonly busy = signal(false);
  protected readonly says = loadingText;
  protected readonly words = skillText;

  /** The session, as the sheets offer it. */
  protected readonly session = computed<SkillSession | null>(() => {
    const [v, id] = [this.view(), this.ctx.id()];
    if (!v) return null;
    const project = v.project?.place;
    const all = v.everywhere?.place;
    return {
      id,
      name: this.ctx.session()?.name ?? '',
      can: v.can,
      why: skillText(v.why),
      ...(project?.level === 'project' ? { project: project.project } : {}),
      ...(all?.level === 'everywhere' && all.account ? { account: all.account } : {}),
      ...(this.accountName() ? { accountName: this.accountName() } : {}),
    };
  });
  /** Changing skills is a dangerous action, here and on another computer. */
  protected readonly canChange = computed(
    () => this.ctx.canDangerous() && (this.machine?.mayDangerous() ?? true),
  );
  /** Its account's name, where there are several to tell apart. */
  private readonly accountName = computed(() => {
    const all = this.view()?.everywhere;
    const place = all?.place;
    const id = place?.level === 'everywhere' ? (place.account ?? DEFAULT_ACCOUNT) : DEFAULT_ACCOUNT;
    const homes = this.accounts.list().filter((a) => a.kind !== 'token');
    const several = !this.machine && homes.length > 1;
    return all?.name && (several || id !== DEFAULT_ACCOUNT) ? all.name : undefined;
  });
  protected readonly first = computed<SkillPlace | null>(() => {
    const v = this.view();
    return v?.can ? v.own.place : (v?.project?.place ?? null);
  });
  /** What its project and its account give it. */
  protected readonly given = computed(() => {
    const v = this.view();
    const out: { title: string; group: SkillGroup }[] = [];
    if (v?.project?.skills.length) {
      out.push({
        title: tr('From its project {name} ({n})', {
          name: v.project.name,
          n: v.project.skills.length,
        }),
        group: v.project,
      });
    }
    if (v?.everywhere?.skills.length) {
      out.push({
        title: tr('From everywhere ({n})', { n: v.everywhere.skills.length }),
        group: v.everywhere,
      });
    }
    return out;
  });
  /** Loading them needs a person: it was held, failed or never asked. */
  protected readonly canLoad = computed(() =>
    ['held', 'failed', 'notLoaded'].includes(this.view()?.loading?.state ?? ''),
  );

  constructor() {
    void this.accounts.ensureLoaded();
    // Read once per session, and again as its process starts or ends and as
    // its turn ends (when a new skill is loaded).
    let read = '';
    effect(() => {
      const id = this.ctx.id();
      const s = this.ctx.session();
      const key = `${id}|${!!s?.live}|${!!s?.owned}|${this.ctx.busy()}`;
      if (!id || !s || key === read) return;
      const same = read.startsWith(`${id}|`);
      read = key;
      untracked(() => {
        if (!same) this.view.set(null);
        void this.load();
      });
    });
    merge(this.realtime.skills$, this.realtime.refetch$)
      .pipe(takeUntilDestroyed(inject(DestroyRef)))
      .subscribe(() => void this.load());
  }

  protected async load(): Promise<void> {
    const id = this.ctx.id();
    if (!id) return;
    try {
      const v = await this.api.getSessionSkills(id);
      if (this.ctx.id() !== id) return;
      this.view.set(v);
      this.error.set('');
    } catch (e) {
      if (this.ctx.id() !== id || this.view()) return;
      // A Mother Claude from before skills has no such route.
      const old = this.machine && e instanceof ApiError && e.code === 'not_found';
      this.error.set(
        old
          ? tr('{name} needs a newer Mother Claude to show its skills here.', {
              name: this.machine!.name(),
            })
          : describeError(e).text,
      );
    }
  }

  protected see(g: SkillGroup, s: SkillRow): void {
    const names: PlaceNames =
      g.place.level === 'everywhere'
        ? { account: this.accountName(), computer: this.machine?.name() }
        : {};
    this.open.set({ place: g.place, name: s.name, names });
  }

  protected async loadNow(): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      // One that is held says what it costs, and the person asked for it.
      const force = this.view()?.loading?.state === 'held';
      this.view.set(await this.api.loadSessionSkills(this.ctx.id(), force));
    } catch (e) {
      this.notices.error(e, undefined, tr('Load now'));
    } finally {
      this.busy.set(false);
    }
  }
}
