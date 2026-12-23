import { Component, computed, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  DANGEROUS_MODES,
  MessageSent,
  RoleView,
  TEAM_MESSAGE_MAX,
  THREAD_ALL,
  THREAD_USER,
  TeamMessage,
  TeamTask,
  TeamView,
  messageAuthor,
  messageRecipient,
  roleTitles,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** Messages shown at first, and how many more each *Show earlier* adds. */
const FIRST = 5;
const MORE = 20;
/** A message longer than this shows its start, with *Show all*. */
const LONG_CHARS = 480;
const LONG_LINES = 7;

/**
 * The team page's thread (docs/TEAMS.md "Team messages"): what the roles
 * wrote to each other with `team_send` and what the user wrote to them,
 * newest first, and a composer to write to a role, to the lead or to every
 * role, about a task or not. A role whose session runs takes a message at
 * once; the others get it when they run, and the answer says so. A role
 * that runs without permission prompts takes one only from the desktop or
 * a device with the dangerous right. The page keeps the messages; what is
 * sent here goes to it (`sent`), as the live frames do.
 */
@Component({
  selector: 'mc-team-thread',
  imports: [FormsModule, RouterLink, TimeAgoComponent, TPipe],
  template: `
    @let t = team();
    <h2>{{ 'Thread' | t }}</h2>
    <form class="card composer stack" (ngSubmit)="send()">
      <div class="row pick">
        <label class="field">
          <span class="field-label">{{ 'To' | t }}</span>
          <select name="to" [ngModel]="target()" (ngModelChange)="to.set($event)">
            @for (r of recipients(); track r.id) {
              <option [value]="r.id">
                {{ r.lead ? ('{role} (lead)' | t: { role: r.title }) : r.title }}
              </option>
            }
            <option [value]="all">{{ 'Every role' | t }}</option>
          </select>
        </label>
        <label class="field">
          <span class="field-label">{{ 'About a task' | t }}</span>
          <select name="task" [ngModel]="task()" (ngModelChange)="task.set($event)">
            <option value="">{{ 'No task' | t }}</option>
            @for (k of openTasks(); track k.id) {
              <option [value]="'' + k.id">#{{ k.id }} {{ k.title }}</option>
            }
          </select>
        </label>
      </div>
      <textarea
        name="text"
        rows="3"
        [attr.maxlength]="max"
        [placeholder]="
          t.stopped
            ? ('The team is stopped: resume it to write to its roles.' | t)
            : ('Write a message…' | t)
        "
        [disabled]="t.stopped"
        [ngModel]="text()"
        (ngModelChange)="typed($event)"
        (keydown)="keydown($event)"
      ></textarea>
      @if (unprompted(); as u) {
        <p class="small warn-line" role="note">
          @switch (u.kind) {
            @case ('one') {
              {{
                'The {role} role runs without permission prompts: only the desktop app, or a device you granted dangerous actions, may write to it.'
                  | t: { role: u.names }
              }}
            }
            @case ('every') {
              {{
                'Every role runs without permission prompts: only the desktop app, or a device you granted dangerous actions, may write to them.'
                  | t
              }}
            }
            @default {
              {{
                'Not sent to {roles}: they run without permission prompts, and only the desktop app or a device you granted dangerous actions may write to them.'
                  | t: { roles: u.names }
              }}
            }
          }
        </p>
      }
      @if (error()) {
        <p class="notice error" role="alert">{{ error() }}</p>
      }
      @if (outcome(); as o) {
        <div class="small outcome" role="status">
          @if (o.delivered.length) {
            <div>{{ 'Delivered to {roles}.' | t: { roles: titles(o.delivered) } }}</div>
          }
          @for (w of o.waiting ?? []; track w.role) {
            <div class="later">
              {{ '{role} gets it later: {why}' | t: { role: titles([w.role]), why: w.why } }}
            </div>
          }
          @for (s of o.skipped ?? []; track s.role) {
            <div class="later">
              {{ 'Not sent to {role}: {why}' | t: { role: titles([s.role]), why: s.why } }}
            </div>
          }
        </div>
      }
      <div class="row actions">
        @if (!viewport.coarse()) {
          <span class="faint small">{{ keysHint }}</span>
        }
        <span class="spacer"></span>
        @if (length() > max * 0.9) {
          <span class="small" [class.over]="length() > max">{{ length() }}/{{ max }}</span>
        }
        <button class="btn small primary" type="submit" [disabled]="!canSend()">
          {{ busy() ? ('Sending…' | t) : ('Send' | t) }}
        </button>
      </div>
    </form>

    <ol class="messages">
      @for (m of shown(); track m.id) {
        <li class="message" [class.mine]="m.from === user" [attr.data-message]="m.id">
          <div class="row head small">
            @if (m.fromTeam; as f) {
              <a [routerLink]="['/teams', f.team]">{{ author(m) }}</a>
            } @else {
              <strong>{{ author(m) }}</strong>
            }
            @if (m.from === user && m.by) {
              <span class="faint">{{ byLine(m.by) }}</span>
            }
            @if (m.toTeam; as to) {
              <span class="muted"
                >→ <a [routerLink]="['/teams', to.team]">{{ recipient(m) }}</a></span
              >
            } @else {
              <span class="muted">→ {{ recipient(m) }}</span>
            }
            @if (m.task) {
              <button
                class="badge about-task"
                type="button"
                [title]="taskTitle(m.task)"
                (click)="openTask.emit(m.task)"
              >
                #{{ m.task }}
              </button>
            } @else if (m.goal) {
              <button class="badge about-task" type="button" (click)="openGoal.emit(m.goal)">
                {{ 'goal #{id}' | t: { id: m.goal } }}
              </button>
            }
            <span class="spacer"></span>
            <mc-time class="faint" [ms]="m.at" />
          </div>
          <p class="text" [class.clamped]="long(m) && !expanded().has(m.id)">{{ m.text }}</p>
          @if (long(m)) {
            <button class="link small" type="button" (click)="toggle(m.id)">
              {{ expanded().has(m.id) ? ('Show less' | t) : ('Show all' | t) }}
            </button>
          }
          @if (m.waiting?.length) {
            <div class="small later">
              {{ 'Waits for {roles}' | t: { roles: titles(m.waiting) } }}
            </div>
          }
        </li>
      } @empty {
        @if (loadError()) {
          <li class="notice error" role="alert">
            {{ 'The thread could not be read: {error}' | t: { error: loadError() } }}
          </li>
        } @else {
          <li class="muted small empty">
            {{
              'Nothing yet. The roles write to each other here (team_send), and you can write to any of them.'
                | t
            }}
          </li>
        }
      }
    </ol>
    @if (hidden() > 0) {
      <button class="btn small ghost" type="button" (click)="limit.set(limit() + more)">
        {{ 'Show {n} earlier' | t: { n: hidden() > more ? more : hidden() } }}
      </button>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .composer {
        gap: 0.5rem;
      }
      .pick {
        gap: 0.5rem;
        flex-wrap: wrap;
        align-items: flex-end;
      }
      .pick .field {
        flex: 1 1 11rem;
        min-width: 0;
      }
      .pick select {
        width: 100%;
        text-overflow: ellipsis;
      }
      textarea {
        width: 100%;
        resize: vertical;
      }
      .warn-line,
      .later {
        color: var(--amber);
        overflow-wrap: anywhere;
        margin: 0;
      }
      .outcome {
        display: grid;
        gap: 0.15rem;
        color: var(--muted);
        overflow-wrap: anywhere;
      }
      .actions {
        gap: 0.5rem;
      }
      .over {
        color: var(--red);
      }
      .messages {
        list-style: none;
        margin: 0.6rem 0 0;
        padding: 0;
        display: grid;
        gap: 0.4rem;
      }
      .message {
        border-left: 2px solid var(--border);
        padding: 0.15rem 0 0.15rem 0.6rem;
        min-width: 0;
      }
      .message.mine {
        border-left-color: var(--accent);
      }
      .head {
        gap: 0.35rem;
        flex-wrap: wrap;
      }
      .about-task {
        cursor: pointer;
        font-family: inherit;
        background: none;
      }
      .about-task:hover {
        border-color: var(--accent);
        color: var(--text);
      }
      .text {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        margin: 0.2rem 0 0;
        font-size: 0.92rem;
      }
      .clamped {
        display: -webkit-box;
        -webkit-box-orient: vertical;
        -webkit-line-clamp: 6;
        line-clamp: 6;
        overflow: hidden;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent);
        cursor: pointer;
      }
      .empty {
        padding: 0.3rem 0;
      }
    `,
  ],
})
export class TeamThreadComponent {
  private api = inject(ApiService);
  private auth = inject(AuthService);
  protected readonly viewport = inject(ViewportService);

  readonly team = input.required<TeamView>();
  /** The team's thread, oldest first (the page keeps it current). */
  readonly messages = input.required<TeamMessage[]>();
  /** Why the thread could not be read (the page loads it). */
  readonly loadError = input('');
  readonly tasks = input<TeamTask[]>([]);
  /** A message written here, as the thread keeps it. */
  readonly sent = output<TeamMessage>();
  /** A message's task was clicked. */
  readonly openTask = output<number>();
  readonly openGoal = output<number>();

  protected readonly user = THREAD_USER;
  protected readonly all = THREAD_ALL;
  protected readonly max = TEAM_MESSAGE_MAX;
  protected readonly more = MORE;
  protected readonly keysHint = [tr('Enter to send'), tr('Shift+Enter for a new line')].join(' · ');

  /** The roles a message may go to: every one the team runs. */
  protected readonly recipients = computed(() => this.team().roles.filter((r) => !r.noFolder));
  private readonly leadId = computed(
    () => this.recipients().find((r) => r.lead)?.id ?? this.recipients()[0]?.id ?? THREAD_ALL,
  );
  /** The choice made, if any; the lead until then. */
  protected readonly to = signal('');
  protected readonly target = computed(() => {
    const to = this.to();
    return to === THREAD_ALL || this.recipients().some((r) => r.id === to) ? to : this.leadId();
  });
  protected readonly task = signal('');
  protected readonly text = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly outcome = signal<MessageSent | null>(null);
  protected readonly limit = signal(FIRST);
  protected readonly expanded = signal<ReadonlySet<number>>(new Set());

  /** Tasks a message may be about: the ones not ended. */
  protected readonly openTasks = computed(() =>
    this.tasks()
      .filter((k) => !['done', 'failed', 'cancelled'].includes(k.status))
      .sort((a, b) => a.id - b.id),
  );
  protected readonly length = computed(() => [...this.text()].length);

  /** Roles the message would not reach because they run without permission
   * prompts and this client lacks the dangerous right: the one it is for,
   * every role, or some of them (it goes to the others). */
  protected readonly unprompted = computed(() => {
    if (this.auth.canDangerous()) return null;
    const target = this.target();
    const to =
      target === THREAD_ALL ? this.recipients() : this.recipients().filter((r) => r.id === target);
    const left = to.filter((r: RoleView) => DANGEROUS_MODES.includes(r.permissionMode));
    if (!left.length) return null;
    const kind: 'one' | 'every' | 'some' =
      target !== THREAD_ALL ? 'one' : left.length === to.length ? 'every' : 'some';
    return { kind, names: left.map((r) => r.title).join(', ') };
  });

  protected readonly canSend = computed(
    () =>
      !this.team().stopped &&
      !this.busy() &&
      !!this.text().trim() &&
      this.length() <= TEAM_MESSAGE_MAX &&
      (this.unprompted()?.kind ?? 'some') === 'some',
  );

  /** Newest first, as many as asked for. */
  protected readonly shown = computed(() => [...this.messages()].reverse().slice(0, this.limit()));
  protected readonly hidden = computed(() => Math.max(0, this.messages().length - this.limit()));

  protected author(m: TeamMessage): string {
    return messageAuthor(this.team(), m);
  }

  protected recipient(m: TeamMessage): string {
    return messageRecipient(this.team(), m);
  }

  protected titles(ids: readonly string[]): string {
    return roleTitles(this.team(), ids);
  }

  protected byLine(by: string): string {
    return by === 'desktop' ? tr('on the desktop app') : tr('on {device}', { device: by });
  }

  protected taskTitle(id: number): string {
    const k = this.tasks().find((x) => x.id === id);
    return k ? `#${k.id} ${k.title}` : tr('Task {id}', { id });
  }

  protected long(m: TeamMessage): boolean {
    return m.text.length > LONG_CHARS || m.text.split('\n').length > LONG_LINES;
  }

  protected toggle(id: number): void {
    const next = new Set(this.expanded());
    if (!next.delete(id)) next.add(id);
    this.expanded.set(next);
  }

  protected typed(text: string): void {
    this.text.set(text);
    this.outcome.set(null);
    this.error.set('');
  }

  /** Enter sends with a keyboard (Shift+Enter: a new line), ⌘/Ctrl+Enter
   * everywhere; never while an input method composes. */
  protected keydown(e: KeyboardEvent): void {
    if (e.key !== 'Enter' || e.isComposing || e.keyCode === 229) return;
    const send = e.metaKey || e.ctrlKey || (!this.viewport.coarse() && !e.shiftKey && !e.altKey);
    if (!send) return;
    e.preventDefault();
    void this.send();
  }

  protected async send(): Promise<void> {
    if (!this.canSend()) return;
    this.busy.set(true);
    this.error.set('');
    this.outcome.set(null);
    try {
      const task = this.task() ? Number(this.task()) : undefined;
      const out = await this.api.sendTeamMessage(this.team().id, {
        to: this.target(),
        text: this.text(),
        ...(task !== undefined ? { task } : {}),
      });
      this.text.set('');
      this.outcome.set(out);
      this.sent.emit(out.message);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
