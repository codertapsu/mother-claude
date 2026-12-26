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

import { ApiService, describeError } from '../../core/api.service';
import { fileSize } from '../../core/browser';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  ConnectorCheck,
  DirectoryEntry,
  ExtensionRead,
  ExtensionRelease,
  ExtensionSettings,
  ExtensionView,
  ReadProgress,
  SettingValues,
  firstRelease,
  problemText,
  programPage,
  settingProblem,
} from '../../core/plugin-directory';
import { NoticeService } from '../../core/notice.service';
import { PluginScope } from '../../core/plugins';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { EntryAboutComponent } from './entry-about.component';
import { ExtensionSettingsComponent } from './extension-settings.component';
import { PluginPlaceComponent } from './plugin-place.component';

/** How often a read that runs is looked at, and the Claude app here while the
 * person installs the extension there. */
const PROGRESS_MS = 700;
const APP_MS = 4000;

/** What the window is for: adding one of the directory (or a newer version of
 * it), adding a file the person has, or the settings of one that is there. */
export type ExtensionTask =
  | { do: 'add'; id: string; title: string; update?: boolean }
  | { do: 'file' }
  | { do: 'settings'; name: string; title: string };

interface Done {
  /** What was done, in words. */
  text: string;
  check?: ConnectorCheck;
}

/**
 * A desktop extension (docs/PLUGINS.md "Desktop extensions"). *Add*: where
 * its files come from — the Claude app on this computer, its developers'
 * release on GitHub, a file — then what was read: what will run, what it
 * needs, its tools, its settings, and where it goes. Only *Add it* tells
 * Claude Code. Its *Settings* are the same form later.
 */
@Component({
  selector: 'mc-extension-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    EntryAboutComponent,
    ExtensionSettingsComponent,
    IconComponent,
    PluginPlaceComponent,
    SheetComponent,
    TPipe,
  ],
  template: `
    <mc-sheet [open]="!!task()" size="wide" [keeps]="true" [title]="heading()" (closed)="close()">
      @if (done(); as d) {
        <p class="notice ok small" role="status">
          {{ d.text }}
        </p>
        @switch (d.check?.status) {
          @case ('connected') {
            <p class="small">{{ 'Claude Code started it, and it answers.' | t }}</p>
          }
          @case ('failed') {
            <div class="notice warn small" role="alert">
              <span>
                {{ 'Claude Code could not start it.' | t }}
                @if (d.check?.issue; as issue) {
                  <code>{{ issue }}</code>
                }
                {{
                  (downloads()
                    ? 'The first start gets its parts from the internet and can take longer than Claude Code waits. In a session, press Reconnect on its Info tab a little later.'
                    : 'Look at its settings, and whether the app it works with is open. In a session, press Reconnect on its Info tab.'
                  ) | t
                }}
              </span>
            </div>
          }
        }
        <p class="small muted">
          {{
            'New sessions have it. Running ones get it with Reload in running sessions on this page.'
              | t
          }}
        </p>
        <div class="acts">
          <button class="btn primary" type="button" (click)="close()">{{ 'Done' | t }}</button>
        </div>
      } @else if (view(); as v) {
        @if (read()) {
          <button class="btn ghost small back" type="button" [disabled]="busy()" (click)="again()">
            <mc-icon name="back" [size]="14" /> {{ 'Another source' | t }}
          </button>
          <p class="line">
            <strong>{{ v.title }}</strong>
            <span class="muted small">{{ v.version }}</span>
            @if (v.publisher) {
              <span class="muted small">{{ 'By {name}' | t: { name: v.publisher } }}</span>
            }
          </p>
          <p class="muted small">{{ origin() }}</p>
        }
        @if (v.description) {
          <p class="small text">{{ v.description }}</p>
        }
        @if (read()?.problem; as problem) {
          <p class="notice error small" role="alert">{{ words(problem) }}</p>
        } @else {
          @if (read()?.unlike; as other) {
            <p class="notice warn small" role="alert">
              {{
                'This file does not look like {other}: it calls itself {name}.'
                  | t: { other, name: v.title }
              }}
            </p>
          }
          @if (read()?.unchecked) {
            <p class="small muted">
              {{
                'GitHub gives no checksum for this file, so nobody could compare what came with what was published.'
                  | t
              }}
            </p>
          }
          @if (read()?.replaces; as r) {
            <p class="notice small">
              {{
                'It takes the place of version {version}, which is here now. Its settings stay.'
                  | t: { version: r.version }
              }}
            </p>
          }
          <div class="runs small">
            <span class="muted">{{ 'It runs this program on this computer:' | t }}</span>
            <code>{{ v.line }}</code>
          </div>
          @if (needText(); as n) {
            <div class="small need" [class.notice]="n.bad" [class.warn]="n.bad" role="status">
              <span>
                {{ n.text }}
                @if (n.bad && programPage(v.need?.name ?? ''); as page) {
                  <a [href]="page" target="_blank" rel="noopener noreferrer">{{
                    'Get {name}' | t: { name: v.need?.label ?? '' }
                  }}</a>
                }
              </span>
              @if (n.bad) {
                <button
                  class="btn small"
                  type="button"
                  [disabled]="looking()"
                  (click)="lookAgain()"
                >
                  {{ looking() ? ('Checking…' | t) : ('Check again' | t) }}
                </button>
              }
            </div>
          }
          @if (v.tools.length) {
            <details class="small">
              <summary>{{ 'Its tools ({n})' | t: { n: v.tools.length } }}</summary>
              <ul class="tools">
                @for (t of v.tools; track $index) {
                  <li>
                    <code>{{ t.name }}</code>
                    @if (t.description) {
                      <span class="muted">{{ t.description }}</span>
                    }
                  </li>
                }
              </ul>
            </details>
          }
          <form (submit)="save($event)">
            @if (v.settings.length) {
              <h3>{{ 'Its settings' | t }}</h3>
              <mc-extension-settings
                [settings]="v.settings"
                [secrets]="secrets()"
                [tried]="tried()"
                [values]="values()"
                (valuesChange)="edited($event)"
              />
              @if (accountName()) {
                <p class="muted small">
                  {{
                    'All your Claude accounts that have it share these settings. Passwords and keys are kept for each account by itself.'
                      | t
                  }}
                </p>
              }
              @if (hasSecrets()) {
                <p class="muted small">
                  {{
                    'Claude Code keeps the passwords and keys in its own store on this computer. Mother Claude does not.'
                      | t
                  }}
                </p>
              }
            }
            @if (adds()) {
              <mc-plugin-place
                kind="extension"
                [accountName]="accountName()"
                [(scope)]="scope"
                [(project)]="project"
              />
              <p class="muted small">
                {{
                  'An extension is a program that can do on this computer what you can do. Add only ones whose developers you trust.'
                    | t
                }}
              </p>
            }
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="acts">
              <button
                class="btn primary"
                type="submit"
                [disabled]="busy() || (adds() && scope() !== 'user' && !project())"
              >
                @if (adds()) {
                  {{ busy() ? ('Adding…' | t) : ('Add it' | t) }}
                } @else if (read()) {
                  {{ busy() ? ('Updating…' | t) : ('Update it' | t) }}
                } @else {
                  {{ busy() ? ('Saving…' | t) : ('Save' | t) }}
                }
              </button>
              <button class="btn ghost" type="button" (click)="close()">
                {{ 'Cancel' | t }}
              </button>
            </div>
          </form>
        }
      } @else if (reading()) {
        <p class="small" role="status">
          {{ progress()?.unpacking ? ('Unpacking…' | t) : ('Getting its files…' | t) }}
        </p>
        @if (progress(); as p) {
          @if (p.total && !p.unpacking) {
            <progress
              [value]="p.bytes"
              [max]="p.total"
              [attr.aria-label]="'Getting its files…' | t"
            ></progress>
            <p class="small muted">{{ size(p.bytes) }} / {{ size(most(p)) }}</p>
          } @else {
            <progress [attr.aria-label]="'Unpacking…' | t"></progress>
          }
        }
        <div class="acts">
          <button class="btn ghost" type="button" (click)="cancelRead()">{{ 'Stop' | t }}</button>
        </div>
      } @else if (fileOnly()) {
        <p class="small">
          {{
            'Choose an extension’s file: it ends in .mcpb (or .dxt). It is shown first; nothing is added yet.'
              | t
          }}
        </p>
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        <div class="acts">
          <button class="btn primary" type="button" (click)="file.click()">
            <mc-icon name="file" [size]="15" /> {{ 'Choose a file…' | t }}
          </button>
        </div>
      } @else if (entry(); as e) {
        <mc-entry-about [entry]="e" />
        @if (e.extension; as x) {
          @if (x.problem) {
            <p class="notice error small" role="alert">{{ words(x.problem) }}</p>
          } @else {
            <h3>{{ 'Where its files come from' | t }}</h3>
            <p class="small muted">
              {{
                'It is made for the Claude app. Mother Claude lets Claude Code use it too, and needs its files for that.'
                  | t
              }}
            </p>
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <ul class="ways">
              @if (!updates() && x.here; as h) {
                <li>
                  <div class="grow">
                    <strong>{{ 'It is here already' | t }}</strong>
                    <span class="muted small">{{
                      'Version {version}: use the same files here too.' | t: { version: h.version }
                    }}</span>
                  </div>
                  <button
                    class="btn primary"
                    type="button"
                    [disabled]="opening()"
                    [attr.aria-label]="'Use the files that are here' | t"
                    (click)="useKept(h.name)"
                  >
                    {{ 'Use it' | t }}
                  </button>
                </li>
              }
              @if (appHasIt()) {
                <li>
                  <div class="grow">
                    <strong>{{ 'From the Claude app on this computer' | t }}</strong>
                    <span class="muted small">{{
                      'Version {version}, from Anthropic’s directory.' | t: { version: x.inApp }
                    }}</span>
                  </div>
                  <button
                    class="btn primary"
                    type="button"
                    [attr.aria-label]="'Use the one of the Claude app' | t"
                    (click)="fromApp(e.id)"
                  >
                    {{ 'Use it' | t }}
                  </button>
                </li>
              } @else if (x.appPage) {
                <li>
                  <div class="grow">
                    <strong>{{ 'Through the Claude app' | t }}</strong>
                    <span class="muted small">
                      @if (x.inApp) {
                        {{
                          'The Claude app here has version {here}. Update it there to get {version}: this window then finds it by itself.'
                            | t: { here: x.inApp, version: x.version }
                        }}
                      } @else {
                        {{
                          'Install it in the Claude app on this computer. This window then finds it by itself.'
                            | t
                        }}
                      }
                    </span>
                  </div>
                  <a class="btn" [href]="x.appPage" target="_blank" rel="noopener noreferrer">{{
                    'Open the Claude app' | t
                  }}</a>
                </li>
              }
              @if (x.onGithub) {
                <li>
                  <div class="grow">
                    <strong>{{ 'From its developers, on GitHub' | t }}</strong>
                    @if (releases(); as all) {
                      @if (release(); as r) {
                        <span class="pick">
                          <select
                            [attr.aria-label]="'Version' | t"
                            (change)="tag.set($any($event.target).value)"
                          >
                            @for (o of all; track o.tag) {
                              <option [value]="o.tag" [selected]="o.tag === r.tag">
                                {{ releaseText(o) }}
                              </option>
                            }
                          </select>
                          @if (r.files.length > 1) {
                            <select
                              [attr.aria-label]="'File' | t"
                              (change)="asset.set($any($event.target).value)"
                            >
                              @for (f of r.files; track f.name) {
                                <option [value]="f.name" [selected]="f.name === file_()?.name">
                                  {{
                                    f.other
                                      ? ('{file} (for another kind of computer)'
                                        | t: { file: f.name })
                                      : f.name
                                  }}
                                </option>
                              }
                            </select>
                          }
                        </span>
                        @if (file_()?.other) {
                          <span class="small problem">{{
                            'This file is for another kind of computer: it will hardly run here.'
                              | t
                          }}</span>
                        }
                        <span class="muted small">
                          {{
                            (r.listed
                              ? 'The version in Anthropic’s directory.'
                              : 'Not the version in Anthropic’s directory ({version}): nobody but its developers may have checked it.'
                            ) | t: { version: x.version }
                          }}
                        </span>
                      } @else {
                        <span class="muted small">{{
                          'They publish no file of it there.' | t
                        }}</span>
                      }
                    } @else if (releasesError()) {
                      <span class="small problem" role="alert">{{ releasesError() }}</span>
                    } @else {
                      <span class="muted small">{{ 'Looking at its versions…' | t }}</span>
                    }
                  </div>
                  @if (file_(); as f) {
                    <button
                      class="btn"
                      type="button"
                      [class.primary]="!appHasIt() && !f.other && (updates() || !x.here)"
                      (click)="fromGithub(e.id)"
                    >
                      {{ 'Get it ({size})' | t: { size: size(f.size) } }}
                    </button>
                  }
                </li>
              }
              <li>
                <div class="grow">
                  <strong>{{ 'From a file' | t }}</strong>
                  <span class="muted small">
                    {{ 'A .mcpb file you downloaded, for example from its developers.' | t }}
                    @if (x.repository ?? e.links.publisher; as site) {
                      <a [href]="site" target="_blank" rel="noopener noreferrer">{{
                        'Their page' | t
                      }}</a>
                    }
                  </span>
                </div>
                <button class="btn" type="button" (click)="file.click()">
                  {{ 'Choose a file…' | t }}
                </button>
              </li>
            </ul>
          }
        }
      } @else if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      } @else {
        <p class="muted small" role="status">{{ 'Loading…' | t }}</p>
      }
      <input #file hidden type="file" accept=".mcpb,.dxt,.zip" (change)="chosen(file)" />
    </mc-sheet>
  `,
  styles: [
    `
      p {
        margin: 0 0 0.6rem;
      }
      h3 {
        font-size: 1rem;
        margin: 1rem 0 0.35rem;
      }
      .back {
        margin: 0 0 0.6rem -0.5rem;
      }
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.5rem;
      }
      .text {
        white-space: pre-line;
        overflow-wrap: anywhere;
      }
      .runs {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        margin: 0 0 0.6rem;
      }
      code {
        font-family: var(--mono);
        font-size: 0.8rem;
        overflow-wrap: anywhere;
      }
      .tools {
        margin: 0.35rem 0 0.6rem;
        padding: 0 0 0 1.1rem;
      }
      .tools .muted {
        margin-left: 0.4rem;
      }
      .ways {
        list-style: none;
        margin: 0.4rem 0 0;
        padding: 0;
      }
      .ways li {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.75rem;
        padding: 0.7rem 0;
        border-top: 1px solid var(--border);
      }
      .ways strong {
        font-weight: 500;
      }
      .grow {
        flex: 1 1 auto;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .ways .btn {
        flex: 0 0 auto;
      }
      .pick {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
      }
      .pick select {
        font: inherit;
        font-size: 0.85rem;
        max-width: 100%;
      }
      .problem {
        color: var(--red);
      }
      progress {
        width: 100%;
      }
      .need {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 0.5rem;
        margin: 0 0 0.6rem;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin-top: 0.75rem;
      }
      @media (max-width: 599px) {
        .ways li {
          flex-direction: column;
          align-items: stretch;
        }
      }
    `,
  ],
})
export class ExtensionSheetComponent {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);

  readonly task = input<ExtensionTask | null>(null);
  readonly account = input('');
  /** Whose it is, when there are several Claude accounts. */
  readonly accountName = input('');
  /** A project to offer first (the page's). */
  readonly initialProject = input('');
  readonly closed = output<void>();
  /** Something changed for this account ('' : the Default). */
  readonly changed = output<string>();

  protected readonly entry = signal<DirectoryEntry | null>(null);
  protected readonly releases = signal<ExtensionRelease[] | null>(null);
  protected readonly releasesError = signal('');
  /** The release and the file of it chosen ('' : the first ones). */
  protected readonly tag = signal('');
  protected readonly asset = signal('');
  protected readonly reading = signal(false);
  /** The settings of one whose files are here are on their way. */
  protected readonly opening = signal(false);
  protected readonly progress = signal<ReadProgress | null>(null);
  protected readonly read = signal<ExtensionRead | null>(null);
  /** One whose files are here. */
  protected readonly kept = signal<ExtensionSettings | null>(null);
  protected readonly values = signal<SettingValues>({});
  protected readonly scope = signal<PluginScope>('user');
  protected readonly project = signal('');
  protected readonly tried = signal(false);
  protected readonly busy = signal(false);
  /** The program it needs is looked for once more. */
  protected readonly looking = signal(false);
  protected readonly error = signal('');
  protected readonly done = signal<Done | null>(null);

  protected readonly view = computed<ExtensionView | null>(() => this.read() ?? this.kept());
  protected readonly secrets = signal<string[]>([]);
  /** A newer version of one that is there. */
  protected readonly updates = computed(() => {
    const t = this.task();
    return t?.do === 'add' && !!t.update;
  });
  protected readonly fileOnly = computed(() => this.task()?.do === 'file');
  /** It goes somewhere it is not yet, so where is asked: always when it is
   * added from the directory (it may be on for another project), else when
   * this account does not have it. */
  protected readonly adds = computed(() => {
    const t = this.task();
    return t?.do === 'add' ? !t.update : !this.kept()?.installed;
  });
  /** The Claude app here has the version that is wanted. */
  protected readonly appHasIt = computed(() => {
    const x = this.entry()?.extension;
    return !!x?.inApp && (!this.updates() || x.inApp === x.version);
  });
  protected readonly hasSecrets = computed(() => !!this.view()?.settings.some((s) => s.secret));
  protected readonly downloads = computed(() => !!this.read()?.downloads);
  protected readonly release = computed(() => {
    const all = this.releases() ?? [];
    return all.find((r) => r.tag === this.tag()) ?? firstRelease(all);
  });
  protected readonly file_ = computed(() => {
    const files = this.release()?.files ?? [];
    return files.find((f) => f.name === this.asset()) ?? files[0];
  });
  protected readonly heading = computed(() => {
    const t = this.task();
    if (t?.do === 'settings') return tr('Settings of {name}', { name: t.title });
    if (t?.do === 'add') {
      return t.update
        ? tr('Update {name}', { name: t.title })
        : tr('Add {name}', { name: t.title });
    }
    const r = this.read();
    return r ? tr('Add {name}', { name: r.title }) : tr('Add an extension from a file');
  });
  protected readonly size = fileSize;
  protected readonly words = problemText;
  protected readonly programPage = programPage;

  private readonly timers = new Set<ReturnType<typeof setInterval>>();
  private aborter?: AbortController;
  /** Counts what the window was opened for: late answers are dropped. */
  private gen = 0;
  /** Counts its steps the same way: a source chosen, stopped, given up for
   * another one. */
  private step = 0;

  constructor() {
    effect(() => {
      const task = this.task();
      untracked(() => this.start(task));
    });
    inject(DestroyRef).onDestroy(() => {
      this.clearTimers();
      this.aborter?.abort();
    });
  }

  private clearTimers(): void {
    for (const t of this.timers) clearInterval(t);
    this.timers.clear();
  }

  private every(ms: number, run: () => void): () => void {
    const t = setInterval(run, ms);
    this.timers.add(t);
    return () => {
      clearInterval(t);
      this.timers.delete(t);
    };
  }

  private start(task: ExtensionTask | null): void {
    const gen = ++this.gen;
    this.clearTimers();
    this.aborter?.abort();
    this.entry.set(null);
    this.releases.set(null);
    this.releasesError.set('');
    this.tag.set('');
    this.asset.set('');
    this.reading.set(false);
    this.progress.set(null);
    this.forget();
    this.done.set(null);
    this.scope.set('user');
    this.project.set(this.initialProject());
    if (task?.do === 'add') void this.load(task.id, gen);
    if (task?.do === 'settings') void this.useKept(task.name);
  }

  /** Back to where nothing was read. */
  private forget(): void {
    this.step++;
    this.opening.set(false);
    this.read.set(null);
    this.kept.set(null);
    this.secrets.set([]);
    this.values.set({});
    this.tried.set(false);
    this.busy.set(false);
    this.looking.set(false);
    this.error.set('');
  }

  private async load(id: string, gen: number): Promise<void> {
    try {
      const e = await this.api.getDirectoryEntry(id);
      if (gen !== this.gen) return;
      this.entry.set(e);
      if (e.extension?.problem) return;
      if (e.extension?.onGithub) void this.loadReleases(id, gen);
      if (e.extension?.appPage && !this.appHasIt()) this.watchApp(id, gen);
    } catch (e) {
      if (gen === this.gen) this.error.set(describeError(e).text);
    }
  }

  private async loadReleases(id: string, gen: number): Promise<void> {
    try {
      const all = await this.api.getExtensionReleases(id);
      if (gen === this.gen) this.releases.set(all);
    } catch (e) {
      if (gen === this.gen) this.releasesError.set(describeError(e).text);
    }
  }

  /** The person may install it in the Claude app now: look there until it is
   * there. */
  private watchApp(id: string, gen: number): void {
    const stop = this.every(APP_MS, () => {
      if (this.view() || this.reading() || document.hidden) return;
      void this.api
        .getDirectoryEntry(id)
        .then((e) => {
          if (gen !== this.gen) return;
          this.entry.set(e);
          if (this.appHasIt()) stop();
        })
        .catch(() => undefined);
    });
  }

  protected releaseText(r: ExtensionRelease): string {
    // (Its whole name, where that says more: `Azure.Mcp.Server-3.0.3`.)
    const version = r.tag.replace(/^v/i, '') === r.version ? r.version : r.tag;
    if (r.listed) return tr('{version} (in the directory)', { version });
    if (r.prerelease) return tr('{version} (a test version)', { version });
    return version;
  }

  // ── getting its files ──

  protected fromApp(id: string): Promise<void> {
    return this.get((signal) => this.api.readExtension({ from: 'claudeApp', id }, signal));
  }

  protected fromGithub(id: string): Promise<void> {
    const [tag, file] = [this.release()?.tag, this.file_()?.name];
    if (!tag || !file) return Promise.resolve();
    return this.get((signal) => this.api.readExtension({ from: 'github', id, tag, file }, signal));
  }

  protected async chosen(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const id = this.entry()?.id;
    await this.get((signal) => this.api.readExtensionFile(file, id, signal));
  }

  private async get(run: (signal: AbortSignal) => Promise<ExtensionRead>): Promise<void> {
    if (this.reading()) return;
    const step = ++this.step;
    const aborter = (this.aborter = new AbortController());
    this.opening.set(false);
    this.error.set('');
    this.progress.set(null);
    this.reading.set(true);
    const stop = this.every(PROGRESS_MS, () => {
      void this.api
        .getExtensionProgress()
        .then((p) => {
          if (step === this.step && this.reading() && p) this.progress.set(p);
        })
        .catch(() => undefined);
    });
    try {
      const r = await run(aborter.signal);
      if (step !== this.step) return this.drop(r);
      // What was set in the version it replaces stays: without knowing it,
      // nothing goes on.
      const account = this.account() || undefined;
      const kept = r.replaces
        ? await this.api.getExtensionSettings(r.replaces.name, account)
        : null;
      if (step !== this.step) return this.drop(r);
      this.kept.set(kept);
      this.secrets.set(kept?.secrets ?? []);
      const known = new Set(r.settings.filter((s) => !s.secret).map((s) => s.key));
      const values = Object.entries(kept?.values ?? {}).filter(([k]) => known.has(k));
      this.values.set(Object.fromEntries(values));
      this.read.set(r);
    } catch (e) {
      if (step === this.step) this.error.set(describeError(e).text);
    } finally {
      stop();
      if (step === this.step) this.reading.set(false);
    }
  }

  /** What was read is not added. */
  private drop(r: ExtensionRead): void {
    void this.api.dropExtension(r.read).catch(() => undefined);
  }

  protected cancelRead(): void {
    this.step++;
    this.aborter?.abort();
    this.reading.set(false);
  }

  /** How much there is, whatever was said of it before it came. */
  protected most(p: ReadProgress): number {
    return Math.max(p.total, p.bytes);
  }

  /** One whose files are here: its settings, and *Add it* when this account
   * does not have it. */
  protected async useKept(name: string): Promise<void> {
    if (this.opening()) return;
    const step = ++this.step;
    this.opening.set(true);
    this.error.set('');
    try {
      const s = await this.api.getExtensionSettings(name, this.account() || undefined);
      if (step !== this.step) return;
      this.kept.set(s);
      this.secrets.set(s.secrets);
      this.values.set(s.values);
    } catch (e) {
      if (step === this.step) this.error.set(describeError(e).text);
    } finally {
      if (step === this.step) this.opening.set(false);
    }
  }

  /** Another source: what was read is not added. */
  protected again(): void {
    const r = this.read();
    if (r) this.drop(r);
    this.forget();
  }

  // ── what was read ──

  protected origin(): string {
    const r = this.read();
    if (!r) return '';
    const size = fileSize(r.bytes);
    switch (r.from) {
      case 'claudeApp':
        return tr('From the Claude app on this computer · {size}', { size });
      case 'github':
        return tr('From github.com/{repo} · {size}', { repo: r.repository ?? '', size });
      default:
        return tr('From your file · {size}', { size });
    }
  }

  /** The program it needs, and whether it is here. */
  protected needText(): { text: string; bad: boolean } | null {
    const n = this.view()?.need;
    const loads = this.downloads()
      ? ' ' + tr('It gets its parts from the internet when it first starts.')
      : '';
    if (!n) return loads ? { text: loads.trim(), bad: false } : null;
    const name = n.label;
    if (n.here === false) {
      return {
        text: tr('It needs {name}, which this computer does not have. Install {name} first.', {
          name,
        }),
        bad: true,
      };
    }
    if (!n.enough) {
      return {
        text: tr('It asks for {name} {wants}; this computer has {version}. It may not start.', {
          name,
          wants: n.wants ?? '',
          version: n.version ?? '',
        }),
        bad: true,
      };
    }
    if (n.here === undefined) return { text: tr('It needs {name}.', { name }) + loads, bad: false };
    const has = n.version
      ? tr('It needs {name}: this computer has {version}.', { name, version: n.version })
      : tr('It needs {name}: this computer has it.', { name });
    return { text: has + loads, bad: false };
  }

  /** The program it needs may have been installed meanwhile. */
  protected async lookAgain(): Promise<void> {
    if (this.looking()) return;
    const step = this.step;
    const [r, kept] = [this.read(), this.kept()];
    this.looking.set(true);
    try {
      if (r) {
        const now = await this.api.lookAtExtension(r.read);
        if (step === this.step) this.read.set(now);
      } else if (kept) {
        const account = this.account() || undefined;
        const now = await this.api.getExtensionSettings(kept.name, account, true);
        if (step === this.step) this.kept.set({ ...kept, need: now.need });
      }
    } catch (e) {
      if (step === this.step) this.error.set(describeError(e).text);
    } finally {
      if (step === this.step) this.looking.set(false);
    }
  }

  // ── adding and saving ──

  protected edited(values: SettingValues): void {
    this.values.set(values);
    this.error.set('');
  }

  protected async save(ev: Event): Promise<void> {
    ev.preventDefault();
    const v = this.view();
    if (!v || this.busy()) return;
    this.tried.set(true);
    const values = this.values();
    const wrong = v.settings.some(
      (s) => !!settingProblem(s, values[s.key], this.secrets().includes(s.key)),
    );
    if (wrong) return this.error.set(tr('Something above is missing or not right.'));
    const gen = this.gen;
    const name = v.title;
    const [r, kept, account] = [this.read(), this.kept(), this.account()];
    this.busy.set(true);
    this.error.set('');
    try {
      let done: Done;
      if (!r && kept && !this.adds()) {
        const check = await this.api.setExtensionSettings(kept.name, values, account || undefined);
        done = { text: tr('{name}: saved.', { name }), check };
      } else {
        // (A newer version goes where this account has it.)
        const scope = this.adds() ? this.scope() : undefined;
        const a = await this.api.addExtension({
          ...(r ? { read: r.read } : { name: kept!.name }),
          settings: values,
          ...(scope ? { scope } : {}),
          ...(scope && scope !== 'user' ? { project: this.project() } : {}),
          ...(account ? { account } : {}),
        });
        const text = scope ? tr('{name} is added.', { name }) : tr('{name} is updated.', { name });
        done = { text, check: a.check };
      }
      this.changed.emit(account);
      if (gen !== this.gen) {
        // Its window is closed: what came of it is told all the same.
        if (done.check?.status === 'failed') {
          const why = done.check.issue ?? '';
          this.notices.show(
            'warning',
            `${done.text} ${tr('Claude Code could not start it.')} ${why}`,
          );
        } else this.notices.success(done.text);
        return;
      }
      this.values.set({});
      this.done.set(done);
    } catch (e) {
      if (gen === this.gen) this.error.set(describeError(e).text);
      else this.notices.error(e, undefined, name);
    } finally {
      if (gen === this.gen) this.busy.set(false);
    }
  }

  protected close(): void {
    const r = this.read();
    if (r && !this.done() && !this.busy()) this.drop(r);
    this.closed.emit();
  }
}
