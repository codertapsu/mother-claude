import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { DEFAULT_ACCOUNT } from '../../core/accounts';
import { AccountsService } from '../../core/accounts.service';
import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { ProjectInfo } from '../../core/models';
import { NoticeService } from '../../core/notice.service';
import { Connector } from '../../core/plugin-directory';
import {
  CatalogView,
  InstalledPlugin,
  Marketplace,
  Offer,
  OfferKind,
  PluginScope,
  PluginsView,
  ReloadAllResult,
  offerKindText,
  scopeText,
} from '../../core/plugins';
import { IconComponent, IconName } from '../../shared/icon.component';
import { PageHeadComponent } from '../../shared/page-head.component';
import { ConnectorRowsComponent } from './connector-rows.component';
import { ConnectorSheetComponent } from './connector-sheet.component';
import { ExtensionSheetComponent, ExtensionTask } from './extension-sheet.component';
import { PluginInstallSheetComponent } from './install-sheet.component';

/** How long typing waits before the catalog is searched. */
const SEARCH_DEBOUNCE_MS = 300;

/** How long after a search the directory did not make it into, the next is. */
const READING_MS = 2500;

/** What the search can be narrowed to (English, translated where shown). */
const KINDS: { kind: OfferKind | ''; label: string }[] = [
  { kind: '', label: 'All' },
  { kind: 'plugin', label: 'Plugins' },
  { kind: 'connector', label: 'Connectors' },
  { kind: 'extension', label: 'Desktop extensions' },
];

const KIND_ICONS: Record<OfferKind, IconName> = {
  plugin: 'puzzle',
  connector: 'cloud',
  extension: 'monitor',
};

/** What a reload of every running session did, in words. */
export function reloadAllText(r: ReloadAllResult): string {
  const parts: string[] = [];
  if (r.reloaded) parts.push(tr('{n} reloaded', { n: r.reloaded }));
  if (r.busy) parts.push(tr('{n} working (reload them once they finish)', { n: r.busy }));
  if (r.held) {
    parts.push(
      tr('{n} left as they are: their next message would re-read the whole conversation', {
        n: r.held,
      }),
    );
  }
  if (r.failed) parts.push(tr('{n} could not reload', { n: r.failed }));
  return parts.length
    ? parts.join(' · ')
    : tr(
        'No session Mother Claude runs needed it: others load plugins when they start, or with /reload-plugins.',
      );
}

/**
 * *Plugins* (docs/PLUGINS.md): Claude Code's plugins — what is installed
 * and where it is on (everywhere, a project for everyone, a project only
 * for you; a project's own read with *Show a project*), turned on or off,
 * updated or removed; everything that can be added, searched at once: the
 * marketplaces' plugins (`mc-plugin-install-sheet`: where, and a
 * marketplace's command shown first), and from Anthropic's directory the
 * connectors (`mc-connector-sheet`) and the desktop extensions
 * (`mc-extension-sheet`); the marketplaces, added (GitHub owner/repo, a git
 * URL or a folder) or removed. Every change is made by Claude Code on this
 * computer, from the desktop; a phone sees the same, read only. After a
 * change, the sessions Mother Claude runs can read their plugins again at
 * once. Mother Claude's own plugin is shown with a link to its place.
 */
@Component({
  selector: 'mc-plugins',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    ConnectorRowsComponent,
    ConnectorSheetComponent,
    ExtensionSheetComponent,
    IconComponent,
    PageHeadComponent,
    PluginInstallSheetComponent,
    RouterLink,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-page-head
        [heading]="'Plugins' | t"
        [lede]="
          'Add abilities to Claude Code: plugins, connectors to services on the internet, and desktop extensions. For every session, or for one project.'
            | t
        "
        help="plugins"
      />

      <section class="card intro">
        <p class="small">
          <mc-icon name="info" [size]="14" />
          {{
            'Claude Code loads plugins when a session starts. After a change here, the sessions Mother Claude runs can load it at once; a session started elsewhere loads it with /reload-plugins.'
              | t
          }}
        </p>
        <p class="small muted">
          {{
            'A plugin can run commands on this computer (its hooks and MCP servers). Install plugins only from marketplaces you trust.'
              | t
          }}
        </p>
        @if (!canChange()) {
          <p class="notice small">
            {{
              'You can look here; plugins are installed and changed in Mother Claude on the computer itself.'
                | t
            }}
          </p>
        }
      </section>

      @if (homes().length > 1) {
        <label class="field account">
          <span>{{ 'Claude account' | t }}</span>
          <select [value]="account()" (change)="pickAccount($any($event.target).value)">
            @for (a of homes(); track a.id) {
              <option [value]="a.id">{{ a.name }}</option>
            }
          </select>
        </label>
      }

      @if (changed()) {
        <div class="notice small changed" role="status">
          @if (held(); as n) {
            <span>{{
              'Running sessions left as they are: {n}. To load the change, Claude re-reads the whole conversation there with the next message, which costs more.'
                | t: { n }
            }}</span>
          } @else {
            <span>{{
              'Running sessions load this change when they read their plugins again.' | t
            }}</span>
          }
          @if (canChange()) {
            <button
              class="btn small"
              type="button"
              [disabled]="busy() === 'reload'"
              (click)="reloadAll(!!held())"
            >
              {{
                busy() === 'reload'
                  ? ('Reloading…' | t)
                  : held()
                    ? ('Reload them anyway' | t)
                    : ('Reload in running sessions' | t)
              }}
            </button>
          }
        </div>
      }

      <!-- Installed -->
      <section class="card" aria-labelledby="pl-installed">
        <div class="head">
          <h2 id="pl-installed">{{ 'Installed' | t }}</h2>
          <label class="field inline">
            <span class="muted small">{{ 'Show a project' | t }}</span>
            <select [value]="project()" (change)="pickProject($any($event.target).value)">
              <option value="">{{ 'Everywhere only' | t }}</option>
              @for (pr of projects(); track pr.path) {
                <option [value]="pr.path">{{ pr.name }}</option>
              }
            </select>
          </label>
        </div>
        @if (loadError()) {
          <p class="notice error small" role="alert">{{ loadError() }}</p>
        } @else if (!view()) {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        } @else {
          <ul class="list">
            @for (p of view()!.installed; track key(p)) {
              <li class="plugin" [attr.data-id]="p.id" [attr.data-scope]="p.scope">
                <mc-icon [name]="p.extension ? 'monitor' : 'puzzle'" [size]="16" />
                <div class="grow">
                  <div class="line">
                    <strong>{{ title(p) }}</strong>
                    @if (p.extension?.version || p.version; as version) {
                      <span class="muted small">{{ version }}</span>
                    }
                    <span class="chip">{{ scope(p.scope) }}</span>
                    @if (p.project) {
                      <span class="muted small" [title]="p.project">{{
                        'in {project}' | t: { project: folderName(p.project) }
                      }}</span>
                    }
                    @if (p.enabledKnown && !p.enabled) {
                      <span class="chip off">{{ 'Off' | t }}</span>
                    }
                  </div>
                  @if (p.extension; as x) {
                    <span class="muted small">
                      {{ 'Desktop extension' | t }}
                      @if (x.publisher) {
                        · {{ 'By {name}' | t: { name: x.publisher } }}
                      }
                    </span>
                    @if (x.newer && x.entry) {
                      <span class="small">{{
                        'Version {version} is out.' | t: { version: x.newer }
                      }}</span>
                    }
                  } @else if (p.marketplace) {
                    <span class="muted small">{{
                      'From {marketplace}' | t: { marketplace: p.marketplace }
                    }}</span>
                  }
                  @if (p.mcpServers.length && !p.extension) {
                    <span class="muted small">
                      {{ 'MCP servers: {names}' | t: { names: serverNames(p) } }}
                    </span>
                  }
                  @for (n of p.notes; track $index) {
                    <span class="muted small">{{ n }}</span>
                  }
                  @if (p.ours) {
                    <a class="small" routerLink="/elsewhere">{{
                      "Mother Claude's own: turned on and off in Sessions started elsewhere." | t
                    }}</a>
                  } @else if (!p.changeable) {
                    <span class="muted small">{{
                      'Changed where it comes from, not here.' | t
                    }}</span>
                  }
                </div>
                @if (canChange() && p.changeable && !p.ours) {
                  <div class="acts">
                    @if (confirming() === key(p)) {
                      <button
                        class="btn danger small"
                        type="button"
                        [disabled]="!!busy()"
                        (click)="uninstall(p)"
                      >
                        {{ busy() === key(p) ? ('Removing…' | t) : ('Remove' | t) }}
                      </button>
                      <button class="btn ghost small" type="button" (click)="confirming.set(null)">
                        {{ 'Keep it' | t }}
                      </button>
                    } @else {
                      @if (p.enabledKnown) {
                        <button
                          class="btn ghost small"
                          type="button"
                          [disabled]="!!busy()"
                          [attr.aria-label]="
                            (p.enabled ? 'Turn {name} off' : 'Turn {name} on')
                              | t: { name: title(p) }
                          "
                          (click)="setEnabled(p, !p.enabled)"
                        >
                          {{ p.enabled ? ('Turn off' | t) : ('Turn on' | t) }}
                        </button>
                      } @else if (p.project) {
                        <button
                          class="btn ghost small"
                          type="button"
                          [title]="'Whether it is on shows with its project' | t"
                          (click)="pickProject(p.project)"
                        >
                          {{ 'Show {project}' | t: { project: folderName(p.project) } }}
                        </button>
                      }
                      @if (p.extension; as x) {
                        <button
                          class="btn ghost small"
                          type="button"
                          [disabled]="!!busy()"
                          [attr.aria-label]="'Settings of {name}' | t: { name: x.title }"
                          (click)="extension.set({ do: 'settings', name: p.name, title: x.title })"
                        >
                          {{ 'Settings…' | t }}
                        </button>
                        @if (x.newer && x.entry; as entry) {
                          <button
                            class="btn ghost small"
                            type="button"
                            [disabled]="!!busy()"
                            [attr.aria-label]="'Update {name}' | t: { name: x.title }"
                            (click)="
                              extension.set({
                                do: 'add',
                                id: entry,
                                title: x.title,
                                update: true,
                              })
                            "
                          >
                            {{ 'Update…' | t }}
                          </button>
                        }
                      } @else {
                        <button
                          class="btn ghost small"
                          type="button"
                          [disabled]="!!busy()"
                          (click)="update(p)"
                        >
                          {{ busy() === 'update:' + key(p) ? ('Updating…' | t) : ('Update' | t) }}
                        </button>
                      }
                      <button
                        class="btn ghost small"
                        type="button"
                        [disabled]="!!busy()"
                        [attr.aria-label]="'Remove {name}' | t: { name: title(p) }"
                        (click)="confirming.set(key(p))"
                      >
                        {{ 'Remove…' | t }}
                      </button>
                    }
                  </div>
                }
              </li>
            } @empty {
              <li class="muted small">{{ 'No plugins installed yet. Find one below.' | t }}</li>
            }
          </ul>
          @if (view()!.connectors.length) {
            <h3>{{ 'Connectors' | t }}</h3>
            <mc-connector-rows
              [connectors]="view()!.connectors"
              [canChange]="canChange()"
              [account]="accountParam()"
              (signIn)="signingIn.set($event)"
              (changed)="somethingChanged($event)"
            />
          }
        }
      </section>

      <!-- Find -->
      <section class="card" aria-labelledby="pl-find">
        <h2 id="pl-find">{{ 'Find a plugin' | t }}</h2>
        <p class="muted small">
          {{
            'Everything in Anthropic’s directory and in your marketplaces: plugins, connectors (services on the internet) and desktop extensions (programs made for the Claude app).'
              | t
          }}
        </p>
        <input
          class="search"
          type="search"
          [attr.aria-label]="'Search everything you can add' | t"
          [placeholder]="'Search by name or what it does' | t"
          [value]="query()"
          (input)="search($any($event.target).value)"
        />
        @if (catalogError()) {
          <p class="notice error small" role="alert">{{ catalogError() }}</p>
        } @else if (!catalog()) {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        } @else {
          <div class="segmented kinds" role="group" [attr.aria-label]="'Show' | t">
            @for (k of kinds; track k.kind) {
              <button
                type="button"
                [attr.aria-pressed]="kind() === k.kind"
                (click)="pickKind(k.kind)"
              >
                {{ k.label | t }} <span class="muted">{{ count(k.kind) }}</span>
              </button>
            }
          </div>
          @if (catalog()!.directory === 'reading') {
            <p class="muted small" role="status">
              {{ 'Reading Anthropic’s directory: connectors and extensions follow…' | t }}
            </p>
          }
          @if (catalog()!.directory === 'unreachable') {
            <p class="notice small away">
              <span>{{
                'Anthropic’s directory could not be reached: connectors and desktop extensions may be missing here.'
                  | t
              }}</span>
              <button
                class="btn small"
                type="button"
                [disabled]="trying()"
                (click)="tryDirectory()"
              >
                {{ trying() ? ('Trying…' | t) : ('Try again' | t) }}
              </button>
            </p>
          }
          <ul class="list">
            @for (a of catalog()!.plugins; track a.kind + a.id) {
              <li class="offer" [attr.data-id]="a.id" [attr.data-kind]="a.kind">
                <mc-icon [name]="icons[a.kind]" [size]="16" />
                <div class="grow">
                  <div class="line">
                    <strong>{{ a.name }}</strong>
                    @if (a.kind === 'plugin') {
                      <span class="muted small">{{ a.marketplace }}</span>
                    } @else {
                      <span class="chip">{{ kindText(a.kind) }}</span>
                      @if (!a.worksHere) {
                        <span class="chip off">{{
                          (a.kind === 'extension' ? 'Not for this system' : 'Through claude.ai') | t
                        }}</span>
                      }
                      @if (a.publisher && a.publisher !== a.name) {
                        <span class="muted small">{{
                          'By {name}' | t: { name: a.publisher }
                        }}</span>
                      }
                    }
                    @if (a.installCount) {
                      <span class="muted small">{{
                        '{n} installs' | t: { n: a.installCount }
                      }}</span>
                    }
                  </div>
                  @if (a.description) {
                    <span class="small desc">{{ a.description }}</span>
                  }
                </div>
                @if (installedIds().has(a.id)) {
                  <span class="chip">{{
                    a.kind === 'plugin' ? ('Installed' | t) : ('Added' | t)
                  }}</span>
                } @else if (canChange()) {
                  <button
                    class="btn small"
                    type="button"
                    [attr.aria-label]="
                      (a.kind === 'plugin' ? 'Install {name}' : 'Add {name}') | t: { name: a.name }
                    "
                    (click)="take(a)"
                  >
                    {{ a.kind === 'plugin' ? ('Install…||a plugin' | t) : ('Add…' | t) }}
                  </button>
                }
              </li>
            } @empty {
              <li class="muted small">{{ 'Nothing matches.' | t }}</li>
            }
          </ul>
          @if (catalog()!.total > catalog()!.plugins.length) {
            <p class="muted small">
              {{
                'Showing {shown} of {total}: search to narrow it down.'
                  | t: { shown: catalog()!.plugins.length, total: catalog()!.total }
              }}
            </p>
          }
          @if (canChange()) {
            <p class="small file">
              {{ 'You have an extension’s file (.mcpb)?' | t }}
              <button class="btn ghost small" type="button" (click)="extension.set({ do: 'file' })">
                {{ 'Add it from the file…' | t }}
              </button>
            </p>
          }
        }
      </section>

      <!-- Marketplaces -->
      <section class="card" aria-labelledby="pl-markets">
        <h2 id="pl-markets">{{ 'Marketplaces' | t }}</h2>
        <p class="muted small">{{ 'Where plugins come from.' | t }}</p>
        @if (view(); as v) {
          <ul class="list">
            @for (m of v.marketplaces; track m.name) {
              <li class="market" [attr.data-name]="m.name">
                <mc-icon name="layers" [size]="16" />
                <div class="grow">
                  <strong>{{ m.name }}</strong>
                  @if (m.location) {
                    <span class="muted small loc">{{ m.location }}</span>
                  }
                </div>
                @if (canChange() && !m.ours) {
                  @if (confirming() === 'm:' + m.name) {
                    <button
                      class="btn danger small"
                      type="button"
                      [disabled]="!!busy()"
                      (click)="removeMarket(m)"
                    >
                      {{ 'Remove' | t }}
                    </button>
                    <button class="btn ghost small" type="button" (click)="confirming.set(null)">
                      {{ 'Keep it' | t }}
                    </button>
                  } @else {
                    <button
                      class="btn ghost small"
                      type="button"
                      [disabled]="!!busy()"
                      [attr.aria-label]="'Remove {name}' | t: { name: m.name }"
                      (click)="confirming.set('m:' + m.name)"
                    >
                      {{ 'Remove…' | t }}
                    </button>
                  }
                }
              </li>
            } @empty {
              <li class="muted small">{{ 'No marketplaces.' | t }}</li>
            }
          </ul>
        }
        @if (canChange()) {
          <form class="add" (submit)="addMarket($event)">
            <label class="field">
              <span>{{ 'Add a marketplace' | t }}</span>
              <input
                type="text"
                name="source"
                autocomplete="off"
                spellcheck="false"
                [placeholder]="'owner/repo, https://… or a folder' | t"
                [value]="source()"
                (input)="source.set($any($event.target).value)"
              />
            </label>
            <p class="muted small">
              {{
                'A GitHub repository (owner/repo), a git address (https://…), or the full path of a folder on this computer.'
                  | t
              }}
            </p>
            <button class="btn small" type="submit" [disabled]="!source().trim() || !!busy()">
              {{ busy() === 'market' ? ('Adding…' | t) : ('Add' | t) }}
            </button>
          </form>
        }
      </section>

      <mc-plugin-install-sheet
        [plugin]="installing()"
        [account]="accountParam()"
        [accountName]="accountName()"
        [initialProject]="project()"
        (closed)="installing.set(null)"
        (installed)="installed($event)"
      />
      <mc-connector-sheet
        [offer]="connecting()"
        [connector]="signingIn()"
        [account]="accountParam()"
        [accountName]="accountName()"
        [initialProject]="project()"
        (added)="addedConnector($event)"
        (closed)="closeConnector()"
        (changed)="somethingChanged($event)"
      />
      <mc-extension-sheet
        [task]="extension()"
        [account]="accountParam()"
        [accountName]="accountName()"
        [initialProject]="project()"
        (closed)="extension.set(null)"
        (changed)="somethingChanged($event)"
      />
    </div>
  `,
  styleUrl: './rows.scss',
  styles: [
    `
      .intro p {
        margin: 0 0 0.4rem;
      }
      .intro mc-icon {
        vertical-align: -2px;
        color: var(--accent-text);
      }
      .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: 0.5rem;
      }
      h2 {
        margin: 0 0 0.4rem;
      }
      h3 {
        font-size: 1rem;
        margin: 1rem 0 0;
      }
      .kinds {
        flex-wrap: wrap;
        margin: 0.6rem 0 0;
      }
      .away {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 0.5rem;
        margin: 0.6rem 0 0;
      }
      .file {
        margin: 0.6rem 0 0;
      }
      .field {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .field.inline {
        flex-direction: row;
        align-items: center;
        gap: 0.4rem;
      }
      .account {
        margin: 0 0 0.75rem;
      }
      .changed {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin: 0 0 0.75rem;
      }
      .desc,
      .loc {
        overflow-wrap: anywhere;
      }
      .search {
        width: 100%;
        font: inherit;
      }
      .add {
        margin-top: 0.75rem;
      }
      .add input {
        font: inherit;
        font-family: var(--mono);
        font-size: 0.85rem;
      }
      .add p {
        margin: 0.3rem 0 0.5rem;
      }
    `,
  ],
})
export class PluginsComponent {
  private readonly api = inject(ApiService);
  private readonly auth = inject(AuthService);
  private readonly accounts = inject(AccountsService);
  private readonly notices = inject(NoticeService);

  protected readonly view = signal<PluginsView | null>(null);
  protected readonly loadError = signal('');
  protected readonly catalog = signal<CatalogView | null>(null);
  protected readonly catalogError = signal('');
  protected readonly projects = signal<ProjectInfo[]>([]);
  /** The project whose own plugins show ('' : none). */
  protected readonly project = signal('');
  protected readonly account = signal(DEFAULT_ACCOUNT);
  protected readonly query = signal('');
  protected readonly source = signal('');
  /** What runs now: a plugin's key, `update:<key>`, `market`, `reload`. */
  protected readonly busy = signal<string | null>(null);
  protected readonly confirming = signal<string | null>(null);
  protected readonly installing = signal<Offer | null>(null);
  /** The connector being added, or signed in to. */
  protected readonly connecting = signal<Offer | null>(null);
  protected readonly signingIn = signal<Connector | null>(null);
  /** What the extension window is open for. */
  protected readonly extension = signal<ExtensionTask | null>(null);
  /** What the search is narrowed to ('' : nothing). */
  protected readonly kind = signal<OfferKind | ''>('');
  /** The accounts something changed for, so that their running sessions may
   * read their plugins again: how many of them a reload left as they are, for
   * what it would cost. */
  private readonly changes = signal<Record<string, number>>({});
  protected readonly changed = computed(() => this.account() in this.changes());
  protected readonly held = computed(() => this.changes()[this.account()] ?? 0);

  /** Changes run on this computer, from its own window. */
  protected readonly canChange = this.auth.isDesktop;
  /** The accounts with plugins of their own (a token account uses the
   * Default's). */
  protected readonly homes = computed(() =>
    this.accounts.list().filter((a) => a.id === DEFAULT_ACCOUNT || a.kind !== 'token'),
  );
  /** The account sent to the server ('' for the Default). */
  protected readonly accountParam = computed(() =>
    this.account() === DEFAULT_ACCOUNT ? '' : this.account(),
  );
  /** The account's name, when there are several to tell apart. */
  protected readonly accountName = computed(() => {
    const homes = this.homes();
    return homes.length > 1 ? (homes.find((a) => a.id === this.account())?.name ?? '') : '';
  });
  /** What this account has already: plugins by their id, the directory's by
   * theirs. A connector or an extension of one project may still be added
   * everywhere, or to another. */
  protected readonly installedIds = computed(() => {
    const v = this.view();
    const ids = new Set<string | undefined>((v?.installed ?? []).map((p) => p.id));
    for (const p of v?.installed ?? []) if (p.scope === 'user') ids.add(p.extension?.entry);
    for (const c of v?.connectors ?? []) if (c.scope === 'user') ids.add(c.entry);
    return ids;
  });
  protected readonly scope = scopeText;
  protected readonly kindText = offerKindText;
  protected readonly kinds = KINDS;
  protected readonly icons = KIND_ICONS;

  protected readonly trying = signal(false);
  private searchTimer?: ReturnType<typeof setTimeout>;
  private searchGen = 0;
  /** Counts the lists asked for: a late one is dropped. */
  private loadGen = 0;
  /** The list was read when the directory was not: names were missing. */
  private loadedBefore = true;

  constructor() {
    void this.accounts.ensureLoaded();
    void this.load();
    void this.runSearch('');
    void this.loadProjects();
    inject(DestroyRef).onDestroy(() => {
      this.searchGen++;
      this.loadGen++;
      clearTimeout(this.searchTimer);
    });
  }

  protected key(p: InstalledPlugin): string {
    return `${p.id}|${p.scope}|${p.project ?? ''}`;
  }

  /** Its name for people: an extension's own title. */
  protected title(p: InstalledPlugin): string {
    return p.extension?.title ?? p.name;
  }

  protected serverNames(p: InstalledPlugin): string {
    return p.mcpServers.map((s) => (s.host ? `${s.name} (${s.host})` : s.name)).join(', ');
  }

  private async loadProjects(): Promise<void> {
    try {
      this.projects.set((await this.api.getProjects()).projects ?? []);
    } catch {
      this.projects.set([]);
    }
  }

  protected async load(): Promise<void> {
    const gen = ++this.loadGen;
    try {
      const view = await this.api.getPlugins({
        account: this.accountParam() || undefined,
        project: this.project() || undefined,
      });
      if (gen !== this.loadGen) return;
      this.view.set(view);
      this.loadError.set('');
    } catch (e) {
      if (gen === this.loadGen) this.loadError.set(describeError(e).text);
    }
  }

  protected pickAccount(id: string): void {
    this.account.set(id || DEFAULT_ACCOUNT);
    this.view.set(null);
    void this.load();
    void this.runSearch(this.query());
  }

  protected pickProject(path: string): void {
    this.project.set(path);
    void this.load();
  }

  protected search(q: string): void {
    this.query.set(q);
    clearTimeout(this.searchTimer);
    this.searchTimer = setTimeout(() => void this.runSearch(q), SEARCH_DEBOUNCE_MS);
  }

  private async runSearch(q: string, again = false): Promise<void> {
    const gen = ++this.searchGen;
    try {
      const c = await this.api.searchPlugins(q, {
        account: this.accountParam() || undefined,
        kind: this.kind() || undefined,
        again,
      });
      if (gen !== this.searchGen) return;
      this.catalog.set(c);
      this.catalogError.set('');
      // Now that the directory is known, the list has its names too.
      if (c.directory === 'read' && this.loadedBefore) {
        this.loadedBefore = false;
        void this.load();
      }
      // The directory is still being read: the same search again has it.
      if (c.directory === 'reading') {
        clearTimeout(this.searchTimer);
        this.searchTimer = setTimeout(() => void this.runSearch(this.query()), READING_MS);
      }
    } catch (e) {
      if (gen !== this.searchGen) return;
      this.catalogError.set(describeError(e).text);
    }
  }

  protected pickKind(kind: OfferKind | ''): void {
    this.kind.set(kind);
    this.searchAgain();
  }

  protected searchAgain(): void {
    clearTimeout(this.searchTimer);
    void this.runSearch(this.query());
  }

  /** Ask for the directory once more, now. */
  protected async tryDirectory(): Promise<void> {
    if (this.trying()) return;
    this.trying.set(true);
    await this.runSearch(this.query(), true);
    this.trying.set(false);
  }

  /** How many match of a kind. */
  protected count(kind: OfferKind | ''): number {
    const n = this.catalog()?.kinds;
    if (!n) return 0;
    return kind ? n[kind] : n.plugin + n.connector + n.extension;
  }

  /** Open the window that adds it. */
  protected take(a: Offer): void {
    if (a.kind === 'plugin') this.installing.set(a);
    else if (a.kind === 'connector') this.connecting.set(a);
    else this.extension.set({ do: 'add', id: a.id, title: a.name });
  }

  protected closeConnector(): void {
    this.connecting.set(null);
    this.signingIn.set(null);
  }

  /** Something was added, changed or removed for `account` ('' : the
   * Default). */
  protected somethingChanged(account: string): void {
    this.changes.update((c) => ({ ...c, [account || DEFAULT_ACCOUNT]: 0 }));
    void this.load();
  }

  /** One of a project shows with that project: it is chosen. */
  protected addedConnector(e: { name: string; project: string }): void {
    this.notices.success(tr('{name} is added.', { name: e.name }));
    if (e.project && e.project !== this.project()) this.pickProject(e.project);
  }

  /** The scope and project a change of `p` names: a project's own plugin
   * changes in its project's folder. */
  private where(p: InstalledPlugin): { scope: PluginScope; project?: string; account?: string } {
    const scope = (p.scope === 'project' || p.scope === 'local' ? p.scope : 'user') as PluginScope;
    const project = p.project || this.project();
    return {
      scope,
      ...(scope !== 'user' && project ? { project } : {}),
      ...(this.accountParam() ? { account: this.accountParam() } : {}),
    };
  }

  /** A folder's last name ("site" for /Users/me/dev/site). */
  protected folderName(path: string): string {
    return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  }

  /** Runs a change; `true` when it was made. */
  private async act(
    key: string,
    run: () => Promise<unknown>,
    ok: string,
    what: string,
  ): Promise<boolean> {
    if (this.busy()) return false;
    const account = this.account();
    this.busy.set(key);
    try {
      await run();
      this.confirming.set(null);
      this.changes.update((c) => ({ ...c, [account]: 0 }));
      this.notices.success(ok);
      await this.load();
      return true;
    } catch (e) {
      this.notices.error(e, undefined, what);
      return false;
    } finally {
      this.busy.set(null);
    }
  }

  protected setEnabled(p: InstalledPlugin, enabled: boolean): Promise<boolean> {
    return this.act(
      this.key(p),
      () => this.api.setPluginEnabled({ plugin: p.id, enabled, ...this.where(p) }),
      tr(enabled ? '{name} is on.' : '{name} is off.', { name: this.title(p) }),
      this.title(p),
    );
  }

  protected update(p: InstalledPlugin): Promise<boolean> {
    return this.act(
      `update:${this.key(p)}`,
      () => this.api.updatePlugin({ plugin: p.id, ...this.where(p) }),
      tr('{name} is up to date.', { name: p.name }),
      tr('Update {name}', { name: p.name }),
    );
  }

  protected uninstall(p: InstalledPlugin): Promise<boolean> {
    return this.act(
      this.key(p),
      () => this.api.uninstallPlugin({ plugin: p.id, ...this.where(p) }),
      tr('{name} is removed.', { name: this.title(p) }),
      tr('Remove {name}', { name: this.title(p) }),
    );
  }

  protected async removeMarket(m: Marketplace): Promise<void> {
    const gone = await this.act(
      `m:${m.name}`,
      () => this.api.removeMarketplace(m.name, this.accountParam() || undefined),
      tr('{name} is removed.', { name: m.name }),
      tr('Remove {name}', { name: m.name }),
    );
    // Its plugins are no longer to be had.
    if (gone) this.searchAgain();
  }

  protected async addMarket(e: Event): Promise<void> {
    e.preventDefault();
    const source = this.source().trim();
    if (!source) return;
    const added = await this.act(
      'market',
      () => this.api.addMarketplace(source, this.accountParam() || undefined),
      tr('The marketplace is added: its plugins show under Find a plugin.'),
      tr('Add a marketplace'),
    );
    if (added) {
      this.source.set('');
      void this.runSearch(this.query());
    }
  }

  protected installed(e: { plugin: Offer; scope: PluginScope; account: string }): void {
    // (Its window may be open for another one by now.)
    if (this.installing() === e.plugin) this.installing.set(null);
    this.notices.success(
      tr('{name} is installed ({where}).', { name: e.plugin.name, where: scopeText(e.scope) }),
    );
    this.somethingChanged(e.account);
  }

  /** `force`: also the ones that then re-read their whole conversation. */
  protected async reloadAll(force: boolean): Promise<void> {
    if (this.busy()) return;
    const account = this.account();
    this.busy.set('reload');
    try {
      const only = this.homes().length > 1 ? account : undefined;
      const r = await this.api.reloadPluginsEverywhere(only, force);
      this.notices.success(reloadAllText(r));
      const others = Object.entries(this.changes()).filter(([a]) => a !== account);
      const left: [string, number][] = r.held ? [[account, r.held]] : [];
      this.changes.set(Object.fromEntries([...others, ...left]));
    } catch (e) {
      this.notices.error(e, undefined, tr('Reload in running sessions'));
    } finally {
      this.busy.set(null);
    }
  }
}
