import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { choiceLabel } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { HOME_FOLDER, REQUEST_REASON_MAX, RoleRequest, TeamView } from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/**
 * A role the lead asks for (docs/TEAMS.md "A role the lead asks for"): the
 * role as it would join the team — what it is for, where it works, what it
 * may change, its model and its instructions — and why the lead wants it.
 * Granted, it joins the team as any role added to it would; declined, it
 * does not. Either way the lead hears it, with the reason given here.
 */
@Component({
  selector: 'mc-role-request-sheet',
  imports: [FormsModule, SheetComponent, TimeAgoComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [title]="'The lead asks for a role' | t" (closed)="closed.emit()">
      @if (request(); as q) {
        <div class="stack">
          <div class="row head">
            <strong class="name">{{ q.role.title }}</strong>
            <span class="mono small muted">{{ q.role.id }}</span>
            @if (q.role.kind) {
              <span class="badge">{{ 'kind {kind}' | t: { kind: q.role.kind } }}</span>
            }
            <span class="spacer"></span>
            <mc-time class="muted small" [ms]="q.createdAt" />
          </div>
          <section>
            <h4 class="field-label">{{ 'Why the team needs it' | t }}</h4>
            <p class="text">{{ q.why }}</p>
          </section>
          @if (q.role.description) {
            <section>
              <h4 class="field-label">{{ 'What it is for' | t }}</h4>
              <p class="text">{{ q.role.description }}</p>
            </section>
          }
          <ul class="facts small">
            <li>{{ where() }}</li>
            <li>{{ changes() }}</li>
            @if (others(); as o) {
              <li>{{ 'It may also use {folders}.' | t: { folders: o } }}</li>
            }
            <li>{{ runs() }}</li>
            @if (q.role.classes?.length) {
              <li>
                {{
                  'It usually takes {classes} tasks.' | t: { classes: q.role.classes!.join(', ') }
                }}
              </li>
            }
          </ul>
          @if (q.role.charter) {
            <details class="charter">
              <summary class="small">{{ 'Its instructions' | t }}</summary>
              <pre class="text small">{{ q.role.charter }}</pre>
            </details>
          }
          <label class="field">
            <span class="field-label">{{ 'What you tell the lead (optional)' | t }}</span>
            <textarea
              name="request-reason"
              rows="2"
              [attr.maxlength]="reasonMax"
              [ngModel]="reason()"
              (ngModelChange)="reason.set($event)"
            ></textarea>
            <span class="field-hint">{{
              'The lead hears your answer at once, or at its next start.' | t
            }}</span>
          </label>
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="row">
            <span class="spacer"></span>
            <button
              class="btn"
              type="button"
              name="decline"
              [disabled]="busy()"
              (click)="answer(false)"
            >
              {{ 'Decline' | t }}
            </button>
            <button
              class="btn primary"
              type="button"
              name="grant"
              [disabled]="busy()"
              (click)="answer(true)"
            >
              {{ busy() ? ('Adding…' | t) : ('Add the role' | t) }}
            </button>
          </div>
        </div>
      } @else {
        <p class="muted">{{ 'This request is no longer open: it was answered.' | t }}</p>
        <div class="row">
          <span class="spacer"></span>
          <button class="btn" type="button" (click)="closed.emit()">{{ 'Close' | t }}</button>
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .head {
        gap: 0.5rem;
        flex-wrap: wrap;
      }
      .name {
        overflow-wrap: anywhere;
      }
      h4 {
        margin: 0 0 0.2rem;
      }
      .text {
        margin: 0;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .facts {
        margin: 0;
        padding-left: 1.1rem;
        display: grid;
        gap: 0.15rem;
        color: var(--muted);
      }
      .charter pre {
        background: var(--panel-2, var(--panel));
        padding: 0.5rem;
        border-radius: 0.4rem;
        max-height: 18rem;
        overflow: auto;
      }
    `,
  ],
})
export class RoleRequestSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  /** The request; null once it is answered (here or elsewhere). */
  readonly request = input<RoleRequest | null>(null);
  readonly closed = output<void>();
  /** Answered: the team as it is now. */
  readonly answered = output<TeamView>();

  protected readonly reason = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly reasonMax = REQUEST_REASON_MAX;

  /** A folder of the team by its id, by its title. */
  private folderTitle(id: string | undefined): string {
    if (!id || id === HOME_FOLDER) return tr('the home folder');
    return this.team().folders?.find((f) => f.id === id)?.title ?? id;
  }

  protected readonly where = computed(() => {
    const r = this.request()?.role;
    if (!r) return '';
    const folder = this.folderTitle(r.folder);
    return r.worktree
      ? tr('It works in {folder}, in a worktree of its own.', { folder })
      : tr('It works in {folder}.', { folder });
  });

  protected readonly changes = computed(() => {
    const r = this.request()?.role;
    if (!r) return '';
    if (r.readOnly) return tr('It reads and reports: it changes no file.');
    return tr('It may change {paths}.', { paths: (r.paths ?? []).join(', ') });
  });

  protected readonly others = computed(() => {
    const ids = this.request()?.role.addFolders ?? [];
    return ids.map((id) => this.folderTitle(id)).join(', ');
  });

  protected readonly runs = computed(() => {
    const r = this.request()?.role;
    if (!r) return '';
    const mode = r.permissionMode || 'default';
    // (What the lead names is a default: only you choose a role's model.)
    return r.model
      ? tr(
          'Your model rules choose what it runs with; where they say nothing, {model}. It works in the {mode} permission mode, on this computer.',
          { model: choiceLabel({ model: r.model, effort: r.effort }), mode },
        )
      : tr(
          'Your model rules choose what it runs with. It works in the {mode} permission mode, on this computer.',
          { mode },
        );
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.error.set('');
        this.reason.set('');
      }
    });
  }

  protected async answer(allow: boolean): Promise<void> {
    const q = this.request();
    if (!q || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const reason = this.reason().trim();
      const view = await this.api.answerRoleRequest(this.team().id, q.id, {
        allow,
        ...(reason ? { reason } : {}),
      });
      this.answered.emit(view);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
