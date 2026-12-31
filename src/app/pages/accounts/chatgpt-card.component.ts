import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { chatGptPlan } from '../../core/chatgpt';
import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { ChatGptService } from '../../core/chatgpt.service';
import { FolderPickerService } from '../../core/folder-picker.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NowService } from '../../core/now.service';
import { planFill } from '../../core/resources';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { IconComponent } from '../../shared/icon.component';
import { PlanMeterComponent } from '../../shared/plan-meter.component';
import { relativeTime, shortPath } from '../../shared/util';
import { ChatGptFallbackComponent } from './chatgpt-fallback.component';

/**
 * ChatGPT on Accounts (docs/CHATGPT.md): whether it is on this computer,
 * turning it on, who is signed in with which plan, how much of it is left —
 * and signing in, on the desktop. There is no *Sign out*: it would sign the
 * ChatGPT app out too. Where this computer's own is not used, whose is: the
 * paired computer's that has one, with how full its plan is.
 */
@Component({
  selector: 'mc-chatgpt-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    ChatGptFallbackComponent,
    CopyButtonComponent,
    IconComponent,
    PlanMeterComponent,
    RouterLink,
    TPipe,
  ],
  template: `
    @if (shown(); as v) {
      <h2>ChatGPT</h2>
      <section class="card" aria-label="ChatGPT" [attr.data-state]="v.state">
        @if (there(); as p) {
          <div class="there">
            <p>
              {{
                'You use the ChatGPT on {name}: conversations start there, and your Claude sessions here can ask it and have it make pictures.'
                  | t: { name: p.name }
              }}
            </p>
            <p class="muted small">{{ planThere() }}</p>
            <div class="row">
              <a class="btn small" routerLink="/new" [queryParams]="{ assistant: 'chatgpt' }">
                {{ 'Talk to ChatGPT' | t }}
              </a>
            </div>
          </div>
        }
        @switch (v.state) {
          @case ('missing') {
            <p>
              {{
                (windows()
                  ? 'ChatGPT is not on this {computer}. On Windows it is found by Codex, OpenAI’s command-line program: install that and sign in to it, then you can talk to ChatGPT here and let it work with your Claude sessions.'
                  : 'ChatGPT is not on this {computer}. With its app installed and signed in, you can talk to it here and let it work with your Claude sessions.'
                ) | t: { computer: computer() }
              }}
            </p>
            <div class="row">
              @if (!windows()) {
                <a
                  class="btn small"
                  href="https://chatgpt.com/download"
                  target="_blank"
                  rel="noopener"
                >
                  <mc-icon name="external" [size]="14" /> {{ 'Get the ChatGPT app' | t }}
                </a>
              }
              <button class="btn small" type="button" [disabled]="busy()" (click)="look()">
                {{ 'Look for it again' | t }}
              </button>
            </div>
          }
          @case ('off') {
            <p>
              {{
                'Talk to ChatGPT here and let it work with your Claude sessions: for writing, pictures or a second opinion.'
                  | t
              }}
            </p>
            <p class="muted small">
              {{
                "It uses the ChatGPT app's sign-in and your ChatGPT plan, never an API key. What it reads goes to OpenAI."
                  | t
              }}
            </p>
            <div class="row">
              @if (isDesktop()) {
                <button
                  class="btn small primary"
                  type="button"
                  [disabled]="busy()"
                  (click)="turn(true)"
                >
                  {{ busy() ? ('Turning on…' | t) : ('Use ChatGPT' | t) }}
                </button>
              } @else {
                <span class="muted small">{{
                  'Turn it on in Mother Claude on the {computer}.' | t: { computer: computer() }
                }}</span>
              }
              <span class="muted small from">{{ from() }}</span>
            </div>
          }
          @case ('checking') {
            <p class="wait">
              <span class="spin" aria-hidden="true"></span> {{ 'Asking ChatGPT…' | t }}
            </p>
          }
          @case ('signedOut') {
            @if (waiting(); as s) {
              <p class="wait" role="status">
                <span class="spin" aria-hidden="true"></span>
                {{ 'Finish signing in to ChatGPT in your browser.' | t }}
              </p>
              <div class="row">
                @if (s.link) {
                  <button class="btn small" type="button" [disabled]="busy()" (click)="openAgain()">
                    <mc-icon name="external" [size]="14" /> {{ 'Open the page again' | t }}
                  </button>
                  <mc-copy-button
                    [text]="s.link"
                    [label]="'Copy link' | t"
                    [ariaLabel]="'Copy the sign-in link' | t"
                  />
                }
                <button
                  class="btn ghost small"
                  type="button"
                  [disabled]="busy()"
                  (click)="cancel()"
                >
                  {{ 'Cancel' | t }}
                </button>
              </div>
            } @else {
              <p>
                {{
                  'Nobody is signed in to ChatGPT on this {computer}.' | t: { computer: computer() }
                }}
              </p>
              @if (signInError()) {
                <p class="notice warn small" role="alert">{{ signInError() }}</p>
              }
              <div class="row">
                @if (isDesktop()) {
                  <button
                    class="btn small primary"
                    type="button"
                    [disabled]="busy()"
                    (click)="signIn()"
                  >
                    {{ busy() ? ('Starting…' | t) : ('Sign in' | t) }}
                  </button>
                  <button
                    class="btn ghost small"
                    type="button"
                    [disabled]="busy()"
                    (click)="turn(false)"
                  >
                    {{ 'Turn off' | t }}
                  </button>
                } @else {
                  <span class="muted small">{{
                    'Sign in from Mother Claude on the {computer}.' | t: { computer: computer() }
                  }}</span>
                }
              </div>
            }
          }
          @case ('ready') {
            <div class="who">
              <div class="grow">
                <strong>{{ plan() }}</strong>
                @if (v.account?.email) {
                  <span class="muted small email">{{ v.account?.email }}</span>
                }
                @if (v.account?.workspace) {
                  <span class="muted small">{{ v.account?.workspace }}</span>
                }
              </div>
              @if (isDesktop()) {
                <button
                  class="btn ghost small"
                  type="button"
                  [disabled]="busy()"
                  (click)="turn(false)"
                >
                  {{ 'Turn off' | t }}
                </button>
              }
            </div>
            @if (v.usage?.windows?.length) {
              <div class="meters">
                @for (w of v.usage?.windows; track w.key) {
                  <mc-plan-meter [window]="w" />
                }
              </div>
            }
            <p class="muted small">
              {{ 'The ChatGPT app uses the same plan, and pictures use more of it than text.' | t }}
            </p>
            @if (v.folder) {
              <div class="status">
                <span class="small folder">{{
                  'Conversations about no project work in {folder}.' | t: { folder: folder() }
                }}</span>
                @if (isDesktop() && picker.available()) {
                  <button
                    class="btn ghost small"
                    type="button"
                    [disabled]="busy()"
                    (click)="changeFolder()"
                  >
                    {{ 'Change…' | t }}
                  </button>
                }
              </div>
            }
            <mc-chatgpt-fallback />
            <div class="status">
              <span class="muted small">{{ read() }}</span>
              <button
                class="btn small"
                type="button"
                [disabled]="busy() || v.refreshing"
                (click)="look()"
              >
                <mc-icon name="refresh" [size]="14" />
                {{ v.refreshing ? ('Checking…' | t) : ('Refresh' | t) }}
              </button>
            </div>
          }
          @default {
            <p class="notice warn small" role="alert">{{ v.error }}</p>
            <div class="row">
              <button class="btn small" type="button" [disabled]="busy()" (click)="look()">
                {{ 'Look for it again' | t }}
              </button>
              @if (isDesktop() && v.enabled) {
                <button
                  class="btn ghost small"
                  type="button"
                  [disabled]="busy()"
                  (click)="turn(false)"
                >
                  {{ 'Turn off' | t }}
                </button>
              }
            </div>
          }
        }
        @if (v.state === 'ready' && v.error) {
          <p class="notice warn small" role="status">
            {{ 'Last check failed: {error}' | t: { error: v.error } }}
          </p>
        }
        @if (v.state !== 'ready' && elsewhere()) {
          <!-- Teams of this computer use a paired one's: how Claude goes on for
               them is set here. -->
          <mc-chatgpt-fallback />
        }
        @if (error()) {
          <p class="error-text small" role="alert">{{ error() }}</p>
        }
      </section>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      section {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      p {
        margin: 0;
      }
      .row,
      .status,
      .who {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.4rem 0.6rem;
      }
      .status,
      .who {
        justify-content: space-between;
      }
      .grow {
        display: flex;
        flex-direction: column;
        gap: 0.1rem;
        min-width: 0;
      }
      .email,
      .folder {
        overflow-wrap: anywhere;
      }
      .there {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        padding-bottom: 0.6rem;
        border-bottom: 1px solid var(--border);
      }
      .meters {
        display: flex;
        flex-direction: column;
        gap: 0.85rem;
      }
      .wait {
        display: flex;
        align-items: center;
        gap: 0.5rem;
      }
    `,
  ],
})
export class ChatGptCardComponent {
  private readonly chatgpt = inject(ChatGptService);
  private readonly clock = inject(NowService);
  private readonly auth = inject(AuthService);
  private readonly places = inject(ChatGptPlacesService);
  /** A paired computer's can be used from here. */
  protected readonly elsewhere = computed(() => this.places.elsewhere().length > 0);
  protected readonly picker = inject(FolderPickerService);
  protected readonly isDesktop = this.auth.isDesktop;
  /** The ChatGPT app keeps its Codex to itself there (docs/CHATGPT.md). */
  protected readonly windows = computed(() => this.auth.hostOs() === 'windows');

  protected readonly view = this.chatgpt.view;
  /** The paired computer whose ChatGPT is used from here, while this one's
   * is not. */
  protected readonly there = computed(() => {
    const best = this.places.best();
    return best?.machine ? best : null;
  });
  protected readonly planThere = computed(() => {
    const p = this.there();
    if (!p) return '';
    const plan = p.plan ? tr('ChatGPT {plan}', { plan: p.plan }) : tr('Its ChatGPT plan');
    return [plan, planFill(p.windows)].filter(Boolean).join(' · ');
  });
  protected readonly folder = computed(() => shortPath(this.view()?.folder ?? ''));
  /** Nothing where it never is: a server without a desktop. */
  protected readonly shown = computed(() => {
    const v = this.view();
    const never = v?.state === 'missing' && this.auth.hostOs() === 'linux';
    return never && !this.there() ? null : v;
  });
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly computer = computed(() => computerNoun());

  protected readonly plan = computed(() => {
    const plan = chatGptPlan(this.view()?.account?.plan);
    return plan ? tr('ChatGPT {plan}', { plan }) : tr('Signed in to ChatGPT');
  });
  protected readonly from = computed(() => {
    const v = this.view();
    if (!v?.version) return '';
    return v.place === 'app'
      ? tr('Codex {version}, from the ChatGPT app', { version: v.version })
      : tr('Codex {version}', { version: v.version });
  });
  protected readonly read = computed(() => {
    const at = this.view()?.usage?.fetchedAt;
    return at ? tr('Updated {time}', { time: relativeTime(at, this.clock.now()) }) : '';
  });
  /** The sign-in that waits for the browser. */
  protected readonly waiting = computed(() => {
    const s = this.view()?.signIn;
    return s?.state === 'waiting' ? s : null;
  });
  protected readonly signInError = computed(() => {
    const s = this.view()?.signIn;
    if (s?.state !== 'failed') return '';
    return s.error
      ? tr('Signing in did not work: {error}', { error: s.error })
      : tr('Signing in did not work.');
  });

  constructor() {
    this.places.follow();
  }

  /** Desktop: another folder for conversations about no project. */
  protected async changeFolder(): Promise<void> {
    const to = await this.picker.pick(this.view()?.folder);
    if (to) await this.run(() => this.chatgpt.setFolder(to));
  }

  protected turn(on: boolean): Promise<void> {
    return this.run(() => this.chatgpt.setEnabled(on));
  }
  protected look(): Promise<void> {
    return this.run(() => this.chatgpt.refresh());
  }
  protected signIn(): Promise<void> {
    return this.run(() => this.chatgpt.signIn());
  }
  protected openAgain(): Promise<void> {
    return this.run(() => this.chatgpt.openSignIn('default'));
  }
  protected cancel(): Promise<void> {
    return this.run(() => this.chatgpt.cancelSignIn());
  }

  private async run(what: () => Promise<void>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await what();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
