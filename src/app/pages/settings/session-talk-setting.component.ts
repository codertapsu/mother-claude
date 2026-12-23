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
import { ChatGptService } from '../../core/chatgpt.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import {
  PermissionRule,
  isSessionsEverywhere,
  ruleAction,
  scopeLabel,
} from '../../core/permission-rules';
import { PermissionRulesService } from '../../core/permission-rules.service';
import { relativeTime } from '../../shared/util';

/**
 * *Sessions working together* (docs/PERMISSIONS.md, docs/MCP.md "Sessions
 * working together"): whether sessions here read, message, ask and start
 * each other without a card. The switch is this computer's permission for
 * talking to other sessions from every session (`POST /api/permissions`;
 * off removes it), and its second line says whether sessions that run
 * without permission prompts are in it (`ungated`, dangerous). With ChatGPT
 * turned on here, a third says whether what goes between Claude and ChatGPT
 * is (`crossing`: the other one's company then sees it). Turning any of
 * them on needs the dangerous right — this computer, or a device allowed
 * dangerous actions; turning them off is anyone's who may manage data.
 * Below, the ones kept with *Allow for…* on a card (a session, a project,
 * two sessions both ways), each with *Remove*. Each computer keeps its own.
 */
@Component({
  selector: 'mc-session-talk-setting',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterLink, TPipe],
  template: `
    <div class="list">
      <label class="switch list-row">
        <input
          type="checkbox"
          data-switch="everywhere"
          [checked]="!!everywhere()"
          [disabled]="busy() || !permissions.loaded() || (!everywhere() && !canDangerous())"
          (change)="setEverywhere($any($event.target))"
        />
        <span class="switch-text">
          <span>{{ 'Let sessions talk to each other without asking' | t }}</span>
          <span class="muted small">{{
            'Every session on this {computer} may read, message and ask the others, and start new ones, without a card.'
              | t: { computer: computer() }
          }}</span>
        </span>
      </label>
      <label class="switch list-row" [class.off]="!everywhere()">
        <input
          type="checkbox"
          data-switch="ungated"
          [checked]="!!everywhere()?.ungated"
          [disabled]="busy() || !everywhere() || (!everywhere()?.ungated && !canDangerous())"
          (change)="setUngated($any($event.target))"
        />
        <span class="switch-text">
          <span>{{ 'Also sessions that run without permission prompts' | t }}</span>
          <span class="muted small">{{
            'Dangerous: what such a session is told runs with nobody approving it. Off, talking to one still asks.'
              | t
          }}</span>
        </span>
      </label>
      @if (withChatGpt()) {
        <label class="switch list-row" [class.off]="!everywhere()">
          <input
            type="checkbox"
            data-switch="crossing"
            [checked]="!!everywhere()?.crossing"
            [disabled]="busy() || !everywhere() || (!everywhere()?.crossing && !canDangerous())"
            (change)="setCrossing($any($event.target))"
          />
          <span class="switch-text">
            <span>{{ 'Also between Claude and ChatGPT' | t }}</span>
            <span class="muted small">{{
              'What Claude’s sessions say then goes to OpenAI, and what ChatGPT says goes to Anthropic. Off, each of those still asks.'
                | t
            }}</span>
          </span>
        </label>
      }
    </div>
    @if (!canDangerous()) {
      <p class="muted small note">
        {{
          'Turning these on is for the {computer}, or a device allowed to take dangerous actions (Phone & devices).'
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
      <h3 class="others-head">{{ 'Allowed with Allow for…' | t }}</h3>
      <ul class="others">
        @for (r of others(); track r.id) {
          <li class="other" [attr.data-id]="r.id">
            <span class="what">
              <span class="where">{{ where(r) }}</span>
              <span class="muted"> · {{ what(r) }}</span>
              @if (r.ungated) {
                {{ ' '
                }}<span class="badge ungated">{{
                  'Also sessions without permission prompts' | t
                }}</span>
              }
              @if (r.crossing) {
                {{ ' ' }}<span class="badge">{{ 'Claude and ChatGPT' | t }}</span>
              }
            </span>
            <span class="muted small">{{ meta(r) }}</span>
            <span class="acts">
              <button
                class="btn small ghost"
                type="button"
                [disabled]="busy()"
                [attr.aria-label]="'Remove {name}' | t: { name: where(r) }"
                (click)="remove(r)"
              >
                {{ 'Remove' | t }}
              </button>
            </span>
          </li>
        }
      </ul>
    }
    <p class="muted small more">
      {{ 'Each computer keeps its own: turn it on on your other computers too.' | t }}
      <a routerLink="/permissions">{{ 'All permissions' | t }}</a>
    </p>
  `,
  styles: [
    `
      .list-row.off {
        opacity: 0.6;
      }
      .note {
        margin: 0.5rem 0 0;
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
        flex-direction: column;
        gap: 0.15rem;
        padding: 0.55rem 0.75rem;
        border: 1px solid var(--border);
        border-radius: 0.5rem;
      }
      .what {
        overflow-wrap: anywhere;
      }
      .where {
        font-weight: 500;
      }
      .ungated {
        color: var(--amber);
        border-color: var(--amber-border);
        background: var(--amber-soft);
      }
      .acts {
        display: flex;
        gap: 0.35rem;
        margin-top: 0.2rem;
      }
      .more {
        margin: 0.75rem 0 0;
      }
    `,
  ],
})
export class SessionTalkSettingComponent {
  protected readonly permissions = inject(PermissionRulesService);
  private readonly auth = inject(AuthService);
  private readonly notices = inject(NoticeService);
  private readonly chatgpt = inject(ChatGptService);

  protected readonly computer = computerNoun;
  protected readonly canDangerous = this.auth.canDangerous;
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  /** The permission the switch stands for: every session here (the one
   * that reaches furthest, when cards made several). */
  protected readonly everywhere = computed(() => {
    const reach = (r: PermissionRule) => Number(!!r.ungated) + Number(!!r.crossing);
    const all = this.permissions.rules().filter(isSessionsEverywhere);
    return all.sort((a, b) => reach(b) - reach(a) || a.createdAt - b.createdAt)[0] ?? null;
  });
  /** ChatGPT is used here, or the permission speaks of it. */
  protected readonly withChatGpt = computed(
    () => !!this.chatgpt.view()?.enabled || !!this.everywhere()?.crossing,
  );
  /** The others for talking to sessions, kept from cards: two sessions
   * first, then sessions, then projects. */
  protected readonly others = computed(() => {
    const rank = (r: PermissionRule) =>
      r.patterns.length ? 0 : r.scope === 'session' ? 1 : r.scope === 'project' ? 2 : 3;
    return this.permissions
      .rules()
      .filter((r) => r.kind === 'sessions' && !isSessionsEverywhere(r))
      .sort((a, b) => rank(a) - rank(b) || a.createdAt - b.createdAt);
  });

  constructor() {
    inject(DestroyRef).onDestroy(this.permissions.watch());
    this.chatgpt.ensureLoaded();
  }

  /** Who talks: "From the session docs", "From shop". */
  protected where(r: PermissionRule): string {
    return scopeLabel('sessions', r.scope, {
      project: r.projectName,
      session: r.sessionName || r.session?.slice(0, 8),
    });
  }

  /** To whom: any session, or the other one of two. */
  protected what(r: PermissionRule): string {
    return ruleAction(r);
  }

  protected meta(r: PermissionRule): string {
    if (!r.uses) return tr('Not used yet');
    const time = r.usedAt ? relativeTime(r.usedAt) : '';
    if (r.uses === 1) return time ? tr('Used once, {time}', { time }) : tr('Used once');
    return time
      ? tr('Used {n} times, last {time}', { n: r.uses, time })
      : tr('Used {n} times', { n: r.uses });
  }

  /** The switch: made, or removed (the box shows what the server keeps). */
  protected async setEverywhere(input: HTMLInputElement): Promise<void> {
    const on = input.checked;
    await this.run(async () => {
      if (on) {
        await this.permissions.create({ kind: 'sessions', scope: 'computer' });
        this.notices.success(tr('Sessions talk to each other without asking now.'));
      } else {
        for (const r of this.permissions.rules().filter(isSessionsEverywhere)) {
          await this.permissions.remove(r.id);
        }
        this.notices.success(tr('Sessions ask before they talk to each other again.'));
      }
    });
    input.checked = !!this.everywhere();
  }

  /** What goes between Claude and ChatGPT in it, or not. */
  protected async setCrossing(input: HTMLInputElement): Promise<void> {
    const r = this.everywhere();
    const crossing = input.checked;
    if (!r) return;
    await this.run(async () => {
      await this.permissions.update(r.id, { crossing });
      this.notices.success(
        crossing
          ? tr('Claude and ChatGPT talk to each other without asking now.')
          : tr('What goes between Claude and ChatGPT asks again.'),
      );
    });
    input.checked = !!this.everywhere()?.crossing;
  }

  /** Sessions without permission prompts in it, or not. */
  protected async setUngated(input: HTMLInputElement): Promise<void> {
    const r = this.everywhere();
    const ungated = input.checked;
    if (!r) return;
    await this.run(async () => {
      await this.permissions.update(r.id, { ungated });
      this.notices.success(
        ungated
          ? tr('Sessions without permission prompts are included now.')
          : tr('Talking to sessions without permission prompts asks again.'),
      );
    });
    input.checked = !!this.everywhere()?.ungated;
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
