import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { ApiError, ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import {
  Connector,
  ConnectorRef,
  ConnectorSignIn,
  DirectoryEntry,
  sameConnector,
} from '../../core/plugin-directory';
import { Offer, PluginScope } from '../../core/plugins';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { SheetComponent } from '../../shared/sheet.component';
import { EntryAboutComponent } from './entry-about.component';
import { PluginPlaceComponent } from './plugin-place.component';

/** How often a sign-in that runs is looked at. */
const LOOK_MS = 1000;

/**
 * A connector (docs/PLUGINS.md "Connectors"): *Add* — which address, what
 * the service asks for, where it goes — then its sign-in; or, for one that is
 * there, the sign-in alone. Claude Code opens the service's page in the
 * browser and keeps the sign-in; this window waits for it. Closed meanwhile,
 * it goes on, and opening it again shows how it stands.
 */
@Component({
  selector: 'mc-connector-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [CopyButtonComponent, EntryAboutComponent, PluginPlaceComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [keeps]="true" [title]="heading()" (closed)="closed.emit()">
      @if (there(); as c) {
        @switch (signing()?.state) {
          @case ('done') {
            <p class="notice ok small" role="status">
              {{ 'You are signed in: {name} is ready.' | t: { name: title() } }}
            </p>
            <div class="acts">
              <button class="btn primary" type="button" (click)="closed.emit()">
                {{ 'Done' | t }}
              </button>
            </div>
          }
          @case ('starting') {
            <p class="small" role="status">{{ 'Asking the service for its page…' | t }}</p>
            <div class="acts">
              <button class="btn ghost" type="button" (click)="stop()">{{ 'Stop' | t }}</button>
            </div>
          }
          @case ('waiting') {
            <p class="small" role="status">
              {{ 'Sign in on the page that opened in your browser, then come back here.' | t }}
            </p>
            @if (signing()?.link; as link) {
              <p class="small muted copy">
                {{ 'No page opened? Copy its address into your browser.' | t }}
                <mc-copy-button [text]="link" [label]="'Copy the address' | t" />
              </p>
            }
            <div class="acts">
              <button class="btn ghost" type="button" (click)="stop()">{{ 'Stop' | t }}</button>
            </div>
          }
          @default {
            @if (justAdded()) {
              <p class="notice ok small" role="status">
                {{ '{name} is added.' | t: { name: title() } }}
              </p>
            }
            <p class="small">
              {{
                'It works once you have signed in. Claude Code opens the service’s page in your browser and keeps the sign-in on this computer.'
                  | t
              }}
            </p>
            @if (signing()?.state === 'failed') {
              <p class="notice error small" role="alert">
                {{ signing()?.error || ('The sign-in did not work.' | t) }}
              </p>
            }
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="acts">
              <button class="btn primary" type="button" [disabled]="busy()" (click)="signInTo(c)">
                {{ signing() ? ('Try again' | t) : ('Sign in' | t) }}
              </button>
              @if (other()) {
                <button class="btn" type="button" [disabled]="busy()" (click)="endOther(c)">
                  {{ 'End the other sign-in' | t }}
                </button>
              }
              <button class="btn ghost" type="button" (click)="closed.emit()">
                {{ 'Later' | t }}
              </button>
            </div>
          }
        }
      } @else if (entry(); as e) {
        <mc-entry-about [entry]="e" />
        @if (e.connector; as c) {
          @if (!c.worksHere) {
            <div class="notice small">
              {{
                'Anthropic’s directory lists it for the Claude apps, not for Claude Code. Connect it on claude.ai instead: Claude Code uses the connectors of your Claude account by itself.'
                  | t
              }}
            </div>
            <div class="acts">
              <a class="btn primary" [href]="e.page" target="_blank" rel="noopener noreferrer">{{
                'Open it on claude.ai' | t
              }}</a>
              <button class="btn ghost" type="button" (click)="closed.emit()">
                {{ 'Close' | t }}
              </button>
            </div>
          } @else {
            <form (submit)="add($event, e)">
              @if (c.choices.length) {
                <label class="field">
                  <span class="field-label">{{ 'Which one is yours?' | t }}</span>
                  <select name="choice" (change)="url.set($any($event.target).value)">
                    <option value="">{{ 'Choose…' | t }}</option>
                    @for (o of c.choices; track o.url) {
                      <option [value]="o.url" [selected]="o.url === url()">
                        {{ o.description ? o.label + ' — ' + o.description : o.label }}
                      </option>
                    }
                  </select>
                </label>
              }
              @for (f of c.fields; track f.key) {
                <label class="field">
                  <span class="field-label">{{ f.title }}</span>
                  <input
                    type="text"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    [attr.name]="f.key"
                    [placeholder]="f.placeholder ?? ''"
                    [value]="fields()[f.key] ?? ''"
                    (input)="setField(f.key, $any($event.target).value)"
                  />
                  @if (f.description) {
                    <span class="field-hint">{{ f.description }}</span>
                  }
                </label>
              }
              @if (c.asksForAddress) {
                <label class="field">
                  <span class="field-label">{{ 'Its address in your account' | t }}</span>
                  <input
                    type="url"
                    name="url"
                    autocomplete="off"
                    spellcheck="false"
                    placeholder="https://"
                    [value]="url()"
                    (input)="url.set($any($event.target).value)"
                  />
                  @if (c.addressHelp; as help) {
                    <a class="small" [href]="help" target="_blank" rel="noopener noreferrer">{{
                      'Where to find it' | t
                    }}</a>
                  }
                </label>
              }
              @if (c.client; as client) {
                <label class="field">
                  <span class="field-label">
                    {{ 'OAuth client ID' | t }}
                    @if (!client.required) {
                      <span class="muted">({{ 'optional' | t }})</span>
                    }
                  </span>
                  <input
                    type="text"
                    name="client"
                    autocomplete="off"
                    spellcheck="false"
                    [value]="clientId()"
                    (input)="clientId.set($any($event.target).value)"
                  />
                  <span class="field-hint">{{
                    'This service signs in with an OAuth client that you or your organization made there.'
                      | t
                  }}</span>
                  @if (client.help; as help) {
                    <a class="small" [href]="help" target="_blank" rel="noopener noreferrer">{{
                      'How to make one' | t
                    }}</a>
                  }
                </label>
                @if (client.secret) {
                  <label class="field">
                    <span class="field-label">
                      {{ 'OAuth client secret' | t }}
                      @if (!client.secretRequired) {
                        <span class="muted">({{ 'optional' | t }})</span>
                      }
                    </span>
                    <input
                      type="password"
                      name="secret"
                      autocomplete="off"
                      [value]="clientSecret()"
                      (input)="clientSecret.set($any($event.target).value)"
                    />
                  </label>
                }
              }
              <mc-plugin-place
                kind="connector"
                [accountName]="accountName()"
                [(scope)]="scope"
                [(project)]="project"
              />
              <p class="muted small">
                {{
                  'A connector is a service on the internet: what Claude sends it leaves this computer. Add only services you trust.'
                    | t
                }}
              </p>
              @if (error()) {
                <p class="notice error small" role="alert">{{ error() }}</p>
              }
              <div class="acts">
                <button class="btn primary" type="submit" [disabled]="busy() || !ready(e)">
                  {{ busy() ? ('Adding…' | t) : ('Add it' | t) }}
                </button>
                <button class="btn ghost" type="button" (click)="closed.emit()">
                  {{ 'Cancel' | t }}
                </button>
              </div>
            </form>
          }
        }
      } @else if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      } @else {
        <p class="muted small" role="status">{{ 'Loading…' | t }}</p>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .field {
        margin: 0.6rem 0;
      }
      .field input,
      .field select {
        width: 100%;
        font: inherit;
      }
      .copy {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.4rem;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin-top: 0.75rem;
      }
    `,
  ],
})
export class ConnectorSheetComponent {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);

  /** The connector to add … */
  readonly offer = input<Offer | null>(null);
  /** … or one that is there, to sign in to. */
  readonly connector = input<Connector | null>(null);
  readonly account = input('');
  /** Whose it is, when there are several Claude accounts. */
  readonly accountName = input('');
  /** A project to offer first (the page's). */
  readonly initialProject = input('');
  readonly closed = output<void>();
  /** One was added: where. */
  readonly added = output<{ name: string; project: string }>();
  /** Something changed for this account ('' : the Default). */
  readonly changed = output<string>();

  protected readonly entry = signal<DirectoryEntry | null>(null);
  /** The one that was added, or that is there. */
  protected readonly there = signal<ConnectorRef | null>(null);
  protected readonly justAdded = signal(false);
  protected readonly signing = signal<ConnectorSignIn | null>(null);
  /** Another connector's sign-in is still open. */
  protected readonly other = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected readonly url = signal('');
  protected readonly fields = signal<Record<string, string>>({});
  protected readonly clientId = signal('');
  protected readonly clientSecret = signal('');
  protected readonly scope = signal<PluginScope>('user');
  protected readonly project = signal('');

  protected readonly open = computed(() => !!this.offer() || !!this.connector());
  protected readonly title = computed(() => {
    const c = this.connector();
    return c ? c.title || c.name : (this.offer()?.name ?? '');
  });
  protected readonly heading = computed(() =>
    this.there()
      ? tr('Sign in to {name}', { name: this.title() })
      : tr('Add {name}', { name: this.title() }),
  );

  private timer?: ReturnType<typeof setInterval>;
  /** Counts what the window was opened for: late answers are dropped. */
  private gen = 0;

  constructor() {
    effect(() => {
      const [offer, there] = [this.offer(), this.connector()];
      untracked(() => this.start(offer, there));
    });
    inject(DestroyRef).onDestroy(() => clearInterval(this.timer));
  }

  private start(offer: Offer | null, there: Connector | null): void {
    const gen = ++this.gen;
    clearInterval(this.timer);
    for (const s of [this.url, this.clientId, this.clientSecret, this.error]) s.set('');
    this.fields.set({});
    this.scope.set('user');
    this.project.set(this.initialProject());
    this.entry.set(null);
    this.justAdded.set(false);
    this.signing.set(null);
    this.other.set(false);
    this.busy.set(false);
    this.there.set(
      there
        ? {
            name: there.name,
            scope: there.scope,
            ...(there.project ? { project: there.project } : {}),
            ...(this.account() ? { account: this.account() } : {}),
          }
        : null,
    );
    const ref = this.there();
    if (ref) void this.resume(ref, gen);
    else if (offer) void this.load(offer.id, gen);
  }

  private async load(id: string, gen: number): Promise<void> {
    try {
      const e = await this.api.getDirectoryEntry(id);
      if (gen === this.gen) this.entry.set(e);
    } catch (e) {
      if (gen === this.gen) this.error.set(describeError(e).text);
    }
  }

  /** A sign-in to it may still run. */
  private async resume(ref: ConnectorRef, gen: number): Promise<void> {
    const s = await this.api.getConnectorSignIn().catch(() => null);
    if (gen !== this.gen || !s || !sameConnector(s, ref)) return;
    if (s.state === 'starting' || s.state === 'waiting') this.watch(s, gen);
  }

  protected setField(key: string, value: string): void {
    this.fields.update((f) => ({ ...f, [key]: value }));
  }

  /** Everything the service needs is given. */
  protected ready(e: DirectoryEntry): boolean {
    const c = e.connector;
    if (!c || (this.scope() !== 'user' && !this.project())) return false;
    if ((c.choices.length || c.asksForAddress) && !this.url().trim()) return false;
    if (c.fields.some((f) => !this.fields()[f.key]?.trim())) return false;
    const client = c.client;
    if (client?.required && !this.clientId().trim()) return false;
    return !client?.secretRequired || !!this.clientSecret().trim();
  }

  protected async add(ev: Event, e: DirectoryEntry): Promise<void> {
    ev.preventDefault();
    if (this.busy() || !this.ready(e)) return;
    const gen = this.gen;
    const scope = this.scope();
    const where: Omit<ConnectorRef, 'name'> = {
      scope,
      ...(scope !== 'user' ? { project: this.project() } : {}),
      ...(this.account() ? { account: this.account() } : {}),
    };
    const [url, clientId, clientSecret] = [this.url(), this.clientId(), this.clientSecret()].map(
      (v) => v.trim(),
    );
    this.busy.set(true);
    this.error.set('');
    try {
      const r = await this.api.addConnector({
        id: e.id,
        ...where,
        ...(url ? { url } : {}),
        ...(e.connector?.fields.length ? { fields: this.fields() } : {}),
        ...(clientId ? { clientId } : {}),
        ...(clientSecret ? { clientSecret } : {}),
      });
      this.changed.emit(where.account ?? '');
      this.added.emit({ name: e.name, project: where.project ?? '' });
      if (gen !== this.gen) return;
      this.clientSecret.set('');
      if (!r.signsIn) return this.closed.emit();
      this.justAdded.set(true);
      this.there.set({ name: r.name, ...where });
    } catch (err) {
      if (gen === this.gen) this.error.set(describeError(err).text);
      else this.notices.error(err, undefined, tr('Add {name}', { name: e.name }));
    } finally {
      if (gen === this.gen) this.busy.set(false);
    }
  }

  protected async signInTo(c: ConnectorRef): Promise<void> {
    if (this.busy()) return;
    const gen = this.gen;
    this.busy.set(true);
    this.error.set('');
    this.other.set(false);
    try {
      const s = await this.api.startConnectorSignIn(c);
      if (gen === this.gen) this.watch(s, gen);
    } catch (e) {
      if (gen !== this.gen) return;
      this.other.set(e instanceof ApiError && e.code === 'sign_in_running');
      this.error.set(describeError(e).text);
    } finally {
      if (gen === this.gen) this.busy.set(false);
    }
  }

  /** End another connector's sign-in, then start this one's. */
  protected async endOther(c: ConnectorRef): Promise<void> {
    await this.api.stopConnectorSignIn().catch(() => undefined);
    await this.signInTo(c);
  }

  private watch(s: ConnectorSignIn, gen: number): void {
    clearInterval(this.timer);
    this.signing.set(s);
    this.timer = setInterval(() => void this.look(s.run, gen), LOOK_MS);
  }

  private async look(run: string, gen: number): Promise<void> {
    const s = await this.api.getConnectorSignIn().catch(() => null);
    if (gen !== this.gen || s?.run !== run || this.signing()?.run !== run) return;
    this.signing.set(s);
    if (s.state === 'starting' || s.state === 'waiting') return;
    clearInterval(this.timer);
    if (s.state === 'done') this.changed.emit(s.account ?? '');
  }

  protected async stop(): Promise<void> {
    clearInterval(this.timer);
    this.signing.set(null);
    await this.api.stopConnectorSignIn().catch(() => undefined);
  }
}
