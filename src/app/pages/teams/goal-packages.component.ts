import { Component, computed, inject, input, signal } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { formatBytes } from '../../core/data-jobs';
import { desktopOs, revealLabel } from '../../core/delete-data';
import { FileSaverService } from '../../core/file-saver.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { isTauri } from '../../core/platform';
import { fileName, packageOutdated } from '../../core/team-checks';
import {
  GoalPackage,
  PackageFile,
  TeamGoal,
  TeamView,
  checkName,
  shortCommit,
} from '../../core/teams';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/**
 * What the checks on a goal's whole change made, such as an installer
 * (docs/TEAMS.md "Packages"): each check's newest, on which computer and of
 * which commit it was made, and every file with its size and SHA-256. The
 * desktop shows one in Finder or File Explorer; any other device saves it.
 * Mother Claude never opens or runs one, and the card says so.
 */
@Component({
  selector: 'mc-goal-packages',
  imports: [CopyButtonComponent, IconComponent, TPipe, TimeAgoComponent],
  template: `
    <div class="field-label">{{ 'Packages' | t }}</div>
    <p class="small muted intro">
      {{
        'What the checks made of the whole change. Mother Claude never opens or runs them: compare the SHA-256 when you pass one on.'
          | t
      }}
    </p>
    @for (p of packages(); track p.check) {
      <div class="pkg" [attr.data-check]="p.check">
        <div class="top">
          <strong>{{ name(p) }}</strong>
          <span class="small muted">
            {{ where(p) }} · <mc-time [ms]="p.at" />
            @if (p.commit) {
              · <span class="mono">{{ 'at {commit}' | t: { commit: short(p.commit) } }}</span>
            }
          </span>
        </div>
        @if (outdated(p)) {
          <p class="small warn-line">
            {{
              'Made of an earlier version: once the checks pass on the change as it is now, new ones take their place.'
                | t
            }}
          </p>
        }
        @if (p.files.length) {
          <ul>
            @for (f of p.files; track f.path; let i = $index) {
              <li [attr.data-file]="f.path">
                <div class="file">
                  <mc-icon name="download" [size]="14" />
                  <span class="fname" [title]="f.path">{{ fileName(f.path) }}</span>
                  <span class="small muted">{{ size(f.size) }}</span>
                  <span class="spacer"></span>
                  @if (auth.isDesktop()) {
                    <button
                      class="btn small"
                      type="button"
                      [disabled]="!!busy()"
                      (click)="reveal(p, i + 1)"
                    >
                      {{ revealText }}
                    </button>
                  }
                  @if (saves) {
                    <button
                      class="btn small"
                      type="button"
                      [disabled]="!!busy()"
                      (click)="save(p, f, i + 1)"
                    >
                      {{ busy() === key(p, i + 1) ? ('Saving…' | t) : ('Save' | t) }}
                    </button>
                  }
                </div>
                <div class="hash small">
                  <span class="faint">SHA-256</span>
                  <span class="mono" [title]="f.sha256">{{ f.sha256.slice(0, 16) }}…</span>
                  <mc-copy-button [text]="f.sha256" />
                </div>
              </li>
            }
          </ul>
        }
        @if (p.note) {
          <p class="small muted note">{{ p.note }}</p>
        }
      </div>
    }
    @if (error()) {
      <p class="notice error small" role="alert">{{ error() }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      p {
        margin: 0;
      }
      .pkg {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.55rem 0.7rem;
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .top {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.15rem 0.6rem;
      }
      ul {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .file {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.3rem 0.5rem;
      }
      .fname {
        font-weight: 600;
        font-size: 0.9rem;
        overflow-wrap: anywhere;
      }
      .spacer {
        flex: 1;
      }
      .hash {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.2rem 0.45rem;
        margin-top: 0.15rem;
      }
      .hash .mono {
        overflow-wrap: anywhere;
        font-size: 0.72rem;
        color: var(--muted);
      }
      .warn-line {
        color: var(--amber);
      }
      .note {
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class GoalPackagesComponent {
  private api = inject(ApiService);
  private saver = inject(FileSaverService);
  protected readonly auth = inject(AuthService);

  readonly team = input.required<TeamView>();
  readonly goal = input.required<TeamGoal>();

  protected readonly packages = computed(() => this.goal().packages ?? []);
  /** The file being fetched or shown now (`key`). */
  protected readonly busy = signal('');
  protected readonly error = signal('');
  /** "Show in Finder" and the like, in the language shown. */
  protected readonly revealText = revealLabel(desktopOs(navigator.userAgent));
  /** The desktop app's own window saves no download: it shows the file. */
  protected readonly saves = !isTauri();
  protected readonly fileName = fileName;

  protected name(p: GoalPackage): string {
    return p.title?.trim() || checkName(this.team().integration, p.check);
  }

  /** "Made on DESKTOP-PC", "Made on this Mac". */
  protected where(p: GoalPackage): string {
    return p.machine
      ? tr('Made on {name}', { name: p.machineName ?? '' })
      : tr('Made on this {computer}', { computer: computerNoun() });
  }

  protected outdated(p: GoalPackage): boolean {
    return packageOutdated(this.goal(), p);
  }

  protected short(commit: string): string {
    return shortCommit(commit);
  }

  protected size(n: number): string {
    return formatBytes(n);
  }

  protected key(p: GoalPackage, n: number): string {
    return `${p.check}/${n}`;
  }

  protected reveal(p: GoalPackage, n: number): Promise<void> {
    return this.act(p, n, () =>
      this.api.revealGoalPackage(this.team().id, this.goal().id, p.check, n),
    );
  }

  protected save(p: GoalPackage, f: PackageFile, n: number): Promise<void> {
    return this.act(p, n, async () => {
      const blob = await this.api.fetchGoalPackage(this.team().id, this.goal().id, p.check, n);
      this.saver.download(fileName(f.path), blob);
    });
  }

  private async act(p: GoalPackage, n: number, f: () => Promise<unknown>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(this.key(p, n));
    this.error.set('');
    try {
      await f();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set('');
    }
  }
}
