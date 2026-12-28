import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import {
  PermissionRule,
  isUnaskedEverywhere,
  neverRisk,
  scopeLabel,
} from '../../core/permission-rules';
import { PermissionRulesService } from '../../core/permission-rules.service';

/**
 * *Bypass permissions* (docs/PERMISSIONS.md "Never ask"): whether sessions here
 * that run without permission prompts are asked what Claude Code itself still
 * asks there. The switch is this computer's permission for it (`POST
 * /api/permissions {kind: 'unasked'}`; off removes it). Turning it on needs the
 * dangerous right — this computer, or a device allowed dangerous actions —;
 * turning it off is anyone's who may manage data. Below, the sessions and
 * projects it was chosen for on a card, each with *Remove*. A team has its own
 * choice, on its page; each computer keeps its own.
 */
@Component({
  selector: 'mc-never-ask-setting',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterLink, TPipe],
  template: `
    <div class="list">
      <label class="switch list-row">
        <input
          type="checkbox"
          data-switch="never-ask"
          [checked]="!!everywhere()"
          [disabled]="busy() || !permissions.loaded() || (!everywhere() && !canDangerous())"
          (change)="set($any($event.target))"
        />
        <span class="switch-text">
          <span>{{ 'Never ask sessions in Bypass permissions' | t }}</span>
          <span class="muted small">{{
            'Claude Code still asks them before a few risky commands, such as one that deletes a folder it can’t name for sure. On, Mother Claude allows those at once, in every session on this {computer} that runs in Bypass permissions.'
              | t: { computer: computer() }
          }}</span>
        </span>
      </label>
    </div>
    <p class="small note" [class.muted]="!everywhere()" [class.risk]="!!everywhere()">
      {{ risk() }}
    </p>
    <p class="muted small note">
      {{
        'Always asked all the same: what touches Mother Claude’s own data, and what you told Claude Code to ask about in its settings.'
          | t
      }}
    </p>
    @if (!canDangerous()) {
      <p class="muted small note">
        {{
          'Turning this on is for the {computer}, or a device allowed to take dangerous actions (Phone & devices).'
            | t: { computer: computer() }
        }}
      </p>
    }
    @if (permissions.paused()) {
      <p class="notice warn small note">
        {{ 'Paused: Ask for everything is on in Permissions, so every session asks.' | t }}
      </p>
    }
    @if (error() || permissions.error(); as e) {
      <p class="error-text small note" role="alert">{{ e }}</p>
    }
    @if (others().length) {
      <h3 class="others-head">{{ 'Never asked, chosen on a card' | t }}</h3>
      <ul class="others">
        @for (r of others(); track r.id) {
          <li class="other" [attr.data-id]="r.id">
            <span class="where">{{ where(r) }}</span>
            <button
              class="btn small ghost"
              type="button"
              [disabled]="busy()"
              [attr.aria-label]="'Remove {name}' | t: { name: where(r) }"
              (click)="remove(r)"
            >
              {{ 'Remove' | t }}
            </button>
          </li>
        }
      </ul>
    }
    <p class="muted small more">
      {{
        'A session in a terminal or an editor is covered once Mother Claude’s plugin is installed (Sessions started elsewhere). A team has its own choice, on its page. Each computer keeps its own.'
          | t
      }}
      <a routerLink="/permissions">{{ 'All permissions' | t }}</a>
    </p>
  `,
  styles: [
    `
      .note {
        margin: 0.5rem 0 0;
      }
      .risk {
        color: var(--amber);
      }
      .others-head {
        margin: 1rem 0 0.4rem;
        font-size: 0.95rem;
      }
      .others {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .other {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.5rem;
        padding: 0.4rem 0.75rem;
        border: 1px solid var(--border);
        border-radius: 0.5rem;
      }
      .where {
        font-weight: 500;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .more {
        margin: 0.75rem 0 0;
      }
    `,
  ],
})
export class NeverAskSettingComponent {
  protected readonly permissions = inject(PermissionRulesService);
  private readonly auth = inject(AuthService);
  private readonly notices = inject(NoticeService);

  protected readonly computer = computerNoun;
  protected readonly canDangerous = this.auth.canDangerous;
  protected readonly risk = computed(neverRisk);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  /** The permission the switch stands for. */
  protected readonly everywhere = computed(
    () => this.permissions.rules().find(isUnaskedEverywhere) ?? null,
  );
  /** The sessions and projects it was chosen for, projects first. */
  protected readonly others = computed(() =>
    this.permissions
      .rules()
      .filter((r) => r.kind === 'unasked' && !isUnaskedEverywhere(r))
      .sort(
        (a, b) =>
          Number(a.scope === 'session') - Number(b.scope === 'session') ||
          a.createdAt - b.createdAt,
      ),
  );

  constructor() {
    inject(DestroyRef).onDestroy(this.permissions.watch());
  }

  protected where(r: PermissionRule): string {
    return scopeLabel('unasked', r.scope, {
      project: r.projectName,
      session: r.sessionName || r.session?.slice(0, 8),
    });
  }

  /** The switch: made, or removed (the box shows what the server keeps). */
  protected async set(input: HTMLInputElement): Promise<void> {
    const on = input.checked;
    await this.run(async () => {
      if (on) {
        await this.permissions.create({ kind: 'unasked', scope: 'computer' });
        this.notices.success(tr('Sessions in Bypass permissions are never asked now.'));
      } else {
        for (const r of this.permissions.rules().filter(isUnaskedEverywhere)) {
          await this.permissions.remove(r.id);
        }
        this.notices.success(tr('Sessions in Bypass permissions ask again.'));
      }
    });
    input.checked = !!this.everywhere();
  }

  protected async remove(r: PermissionRule): Promise<void> {
    await this.run(async () => {
      await this.permissions.remove(r.id);
      this.notices.success(tr('Permission removed'));
    });
  }

  private async run(fn: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      await fn();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
