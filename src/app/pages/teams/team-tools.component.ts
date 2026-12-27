import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamTool } from '../../core/team-tools';
import { TeamView } from '../../core/teams';
import { ToolChoiceComponent } from './tool-choice.component';

/**
 * The tools of other apps a running team's roles use (docs/TEAMS.md "Tools of
 * other apps"): how many run without a card, and *Change…* to say which. It
 * holds at once.
 */
@Component({
  selector: 'mc-team-tools',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe, ToolChoiceComponent],
  template: `
    @if (team().outsideTools; as n) {
      <div class="line small">
        <span class="muted">{{ 'Tools of other apps' | t }}</span>
        <span>{{ '{n} of {all} run without asking you' | t: { n: n.allowed, all: n.named } }}</span>
        @if (!editing()) {
          <button
            class="link"
            type="button"
            name="change-tools"
            [disabled]="busy()"
            (click)="edit()"
          >
            {{ 'Change…' | t }}
          </button>
        }
      </div>
      @if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      }
      @if (editing()) {
        <div class="card editor">
          <p class="small muted">
            {{
              'Tick what its roles may use without asking you each time. Everything else asks at each call, and so does a call that names a place Mother Claude guards, such as Claude Code’s settings.'
                | t
            }}
          </p>
          <mc-tool-choice
            [tools]="tools()"
            [titles]="titles()"
            [may]="auth.canDangerous()"
            [unprompted]="unprompted()"
            [(allowed)]="draft"
          />
          <div class="row">
            <span class="spacer"></span>
            <button
              class="btn small"
              type="button"
              [disabled]="busy()"
              (click)="editing.set(false)"
            >
              {{ 'Cancel' | t }}
            </button>
            <button
              class="btn small primary"
              type="button"
              name="save-tools"
              [disabled]="busy()"
              (click)="save()"
            >
              {{ 'Save' | t }}
            </button>
          </div>
        </div>
      }
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.25rem 0.7rem;
        margin: 0.4rem 0 0.8rem;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        font: inherit;
        cursor: pointer;
      }
      .link:hover {
        text-decoration: underline;
      }
      .editor {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        margin-bottom: 0.8rem;
      }
      .editor p {
        margin: 0;
      }
    `,
  ],
})
export class TeamToolsComponent {
  private readonly api = inject(ApiService);
  protected readonly auth = inject(AuthService);

  readonly team = input.required<TeamView>();
  readonly changed = output<TeamView>();

  protected readonly editing = signal(false);
  protected readonly tools = signal<readonly TeamTool[]>([]);
  protected readonly draft = signal<readonly string[]>([]);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly titles = computed(() =>
    Object.fromEntries(this.team().roles.map((r) => [r.id, r.title])),
  );
  protected readonly unprompted = computed(() =>
    this.team()
      .roles.filter((r) => r.permissionMode === 'bypassPermissions')
      .map((r) => r.id),
  );

  protected edit(): Promise<void> {
    return this.act(async () => {
      const tools = await this.api.getTeamTools(this.team().id);
      this.tools.set(tools);
      this.draft.set(tools.filter((t) => t.allowed).map((t) => t.tool));
      this.editing.set(true);
    });
  }

  protected save(): Promise<void> {
    return this.act(async () => {
      this.changed.emit(await this.api.setTeamTools(this.team().id, this.draft()));
      this.editing.set(false);
    });
  }

  private async act(f: () => Promise<void>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await f();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
