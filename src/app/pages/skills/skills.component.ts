import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';
import { merge } from 'rxjs';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import { RealtimeService } from '../../core/realtime.service';
import { sessionLink } from '../../core/session-links';
import {
  SkillChange,
  SkillGroup,
  SkillPlace,
  SkillRow,
  SkillsView,
  changeText,
} from '../../core/skills';
import { skillError } from '../../core/skills-text';
import { IconComponent } from '../../shared/icon.component';
import { PageHeadComponent } from '../../shared/page-head.component';
import { AddSkillSheetComponent } from '../../shared/skills/add-skill-sheet.component';
import { SkillRowsComponent } from '../../shared/skills/skill-rows.component';
import { SkillRef, SkillSheetComponent } from '../../shared/skills/skill-sheet.component';
import { RelativeTimePipe } from '../../shared/time.pipes';

/**
 * *Skills* (docs/SKILLS.md): every skill on this computer by where it
 * applies — everywhere (each account's own), in projects, in single
 * sessions — with *Add a skill* and, for each, its sheet: everything in it,
 * *Use it elsewhere…*, *Edit*, *Remove*. The latest changes can be undone.
 * Changing needs the dangerous right; everybody else reads.
 */
@Component({
  selector: 'mc-skills',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    AddSkillSheetComponent,
    IconComponent,
    PageHeadComponent,
    RelativeTimePipe,
    RouterLink,
    SkillRowsComponent,
    SkillSheetComponent,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-page-head
        [heading]="'Skills' | t"
        [lede]="
          'A skill teaches Claude how to do something your way. Give it to one session, to a project, or to every session.'
            | t
        "
        help="skills"
      >
        @if (canChange()) {
          <button class="btn primary" type="button" (click)="adding.set(true)">
            <mc-icon name="plus" [size]="15" /> {{ 'Add a skill' | t }}
          </button>
        }
      </mc-page-head>

      @if (!canChange()) {
        <p class="notice small">
          {{
            'You can look here. Skills are changed on the computer itself, or from a device allowed to take dangerous actions.'
              | t
          }}
        </p>
      }
      @if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      } @else if (!view()) {
        <p class="muted small">{{ 'Loading…' | t }}</p>
      }
      @if (view(); as v) {
        @for (g of v.everywhere; track $index) {
          <section class="card" data-level="everywhere">
            <h2>{{ everywhere() }}</h2>
            @if (v.everywhere.length > 1) {
              <p class="muted small">{{ 'Account: {name}' | t: { name: g.name } }}</p>
            }
            @if (g.skills.length) {
              <mc-skill-rows [skills]="g.skills" (opened)="see(g, $event)" />
            } @else {
              <p class="muted small">
                {{
                  v.everywhere.length > 1
                    ? ('None yet. Every session of this account can use a skill you add here.' | t)
                    : ('None yet. Every session can use a skill you add here.' | t)
                }}
              </p>
            }
            @if (g.synced) {
              <p class="muted small synced">
                {{
                  '{n} more come from claude.ai, where you add and remove them.'
                    | t: { n: g.synced }
                }}
              </p>
            }
          </section>
        }

        <section class="card" data-level="project">
          <h2>{{ 'In a project' | t }}</h2>
          @for (g of v.projects; track g.name + $index) {
            <h3 [title]="path(g)">{{ g.name }}</h3>
            <mc-skill-rows [skills]="g.skills" (opened)="see(g, $event)" />
          } @empty {
            <p class="muted small">
              {{ 'None yet. A project’s skills work in every session in its folder.' | t }}
            </p>
          }
        </section>

        <section class="card" data-level="session">
          <h2>{{ 'In one session' | t }}</h2>
          @for (g of v.sessions; track g.name + $index) {
            <h3>
              @if (g.name) {
                <a [routerLink]="link(g)" [queryParams]="{ tab: 'info' }">{{ g.name }}</a>
                @if (g.projectName) {
                  <span class="muted small">{{ g.projectName }}</span>
                }
              } @else {
                {{ 'A session that is gone' | t }}
              }
            </h3>
            <mc-skill-rows [skills]="g.skills" (opened)="see(g, $event)" />
          } @empty {
            <p class="muted small">
              {{
                'None yet. Try a skill in one session first: open the session’s Info, or add one here.'
                  | t
              }}
            </p>
          }
        </section>

        @if (v.changes.length) {
          <section class="card changes">
            <h2>{{ 'Recent changes' | t }}</h2>
            <ul>
              @for (c of all() ? v.changes : v.changes.slice(0, shown); track c.id) {
                <li [class.undone]="c.undoneAt">
                  <span class="grow">
                    <strong>{{ c.name }}</strong>
                    <span class="muted small">{{ words(c) }} · {{ c.at | relTime }}</span>
                  </span>
                  @if (c.undoneAt) {
                    <span class="muted small">{{ 'Undone' | t }}</span>
                  } @else if (canChange()) {
                    <button
                      class="btn ghost small"
                      type="button"
                      [disabled]="!!undoing()"
                      [attr.aria-label]="'Undo: {what}' | t: { what: c.name + ', ' + words(c) }"
                      (click)="undo(c)"
                    >
                      <mc-icon name="undo" [size]="14" />
                      {{ undoing() === c.id ? ('Undoing…' | t) : ('Undo' | t) }}
                    </button>
                  }
                </li>
              }
            </ul>
            @if (!all() && v.changes.length > shown) {
              <button class="btn ghost small" type="button" (click)="all.set(true)">
                {{ 'Show all {n}' | t: { n: v.changes.length } }}
              </button>
            }
          </section>
        }
        <p class="muted small foot">
          {{ 'Some plugins bring skills of their own:' | t }}
          <a routerLink="/plugins">{{ 'Plugins' | t }}</a>
        </p>
      }

      <mc-add-skill-sheet
        [open]="adding()"
        [first]="first"
        (closed)="adding.set(false)"
        (added)="load()"
      />
      <mc-skill-sheet
        [skill]="open()"
        [canChange]="canChange()"
        (closed)="open.set(null)"
        (changed)="load()"
      />
    </div>
  `,
  styles: [
    `
      h2 {
        margin: 0 0 0.35rem;
      }
      h3 {
        margin: 0.8rem 0 0.15rem;
        font-size: 0.9rem;
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      h3 .small {
        margin-left: 0.4rem;
        font-weight: 400;
      }
      p {
        margin: 0.25rem 0 0.35rem;
      }
      .synced {
        margin-top: 0.6rem;
      }
      .foot {
        margin-top: 0.9rem;
      }
      .changes ul {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      .changes li {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        padding: 0.45rem 0;
        border-top: 1px solid var(--border);
        min-height: 2.4rem;
      }
      .changes li:first-child {
        border-top: 0;
      }
      .changes li.undone strong {
        color: var(--muted);
        text-decoration: line-through;
      }
      .grow {
        flex: 1 1 auto;
        min-width: 0;
        display: flex;
        flex-wrap: wrap;
        gap: 0.1rem 0.5rem;
        align-items: baseline;
      }
      .grow strong {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class SkillsComponent {
  private readonly api = inject(ApiService);
  private readonly auth = inject(AuthService);
  private readonly notices = inject(NoticeService);
  private readonly realtime = inject(RealtimeService);

  protected readonly view = signal<SkillsView | null>(null);
  protected readonly error = signal('');
  protected readonly adding = signal(false);
  protected readonly open = signal<SkillRef | null>(null);
  protected readonly undoing = signal<string | null>(null);
  /** The changes shown: the latest, or all of them. */
  protected readonly shown = 8;
  protected readonly all = signal(false);
  /** Changing skills is a dangerous action: a skill tells Claude what to
   * do, and may bring programs. */
  protected readonly canChange = this.auth.canDangerous;
  protected readonly first: SkillPlace = { level: 'everywhere' };
  protected readonly words = changeText;
  protected readonly everywhere = computed(() =>
    tr('Everywhere on this {computer}', { computer: computerNoun() }),
  );

  constructor() {
    void this.load();
    merge(this.realtime.skills$, this.realtime.refetch$)
      .pipe(takeUntilDestroyed(inject(DestroyRef)))
      .subscribe(() => void this.load());
  }

  protected async load(): Promise<void> {
    try {
      this.view.set(await this.api.getSkills());
      this.error.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected see(g: SkillGroup, s: SkillRow): void {
    const several = (this.view()?.everywhere.length ?? 0) > 1;
    const names =
      g.place.level === 'session'
        ? { session: g.name || g.place.session.slice(0, 8) }
        : several && g.place.level === 'everywhere'
          ? { account: g.name }
          : {};
    this.open.set({ place: g.place, name: s.name, names });
  }

  protected path(g: SkillGroup): string {
    return g.place.level === 'project' ? g.place.project : '';
  }

  protected link(g: SkillGroup): string[] {
    return sessionLink(g.place.level === 'session' ? g.place.session : '');
  }

  protected async undo(c: SkillChange): Promise<void> {
    if (this.undoing()) return;
    this.undoing.set(c.id);
    try {
      await this.api.undoSkill(c.id);
      this.notices.success(tr('Undone: {name} is as it was.', { name: c.name }));
    } catch (e) {
      this.notices.show('error', `${tr('Undo')}: ${skillError(e)}`);
    } finally {
      this.undoing.set(null);
      void this.load();
    }
  }
}
