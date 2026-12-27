import { Component, DestroyRef, computed, effect, inject, input, signal } from '@angular/core';

import { ApiService, NoLongerWanted, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { formatBytes } from '../../core/data-jobs';
import { desktopOs, revealLabel } from '../../core/delete-data';
import { FileSaverService, pictureBlob } from '../../core/file-saver.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { fileName } from '../../core/team-checks';
import { DeliverableView, MediaAddress } from '../../core/teams';
import { copiesPictures, copyPicture, copyText } from '../../shared/clipboard';
import { CodeCopyDirective } from '../../shared/code-copy.directive';
import { IconComponent } from '../../shared/icon.component';
import { renderMarkdown } from '../../shared/markdown';

/** The largest file held whole for a player that could not read it in parts. */
const WHOLE_MAX = 200 * 1024 * 1024;
/** From this age on, an address a player cannot read any more may have ended:
 * a film paused that long goes on with a new one. */
const ADDRESS_OLD = 30 * 60 * 1000;
/** A player that played on for this long (seconds) can read what it has. */
const GOT_ON = 5;

/** Whether `a` and `b`, read one after the other, are the same file: as large,
 * and with the same hash as far as both are known. */
function sameFile(a: DeliverableView, b: DeliverableView): boolean {
  const [was, is] = [a.sha256 ?? a.blob, b.sha256 ?? b.blob];
  return a.size === b.size && (!was || !is || was === is);
}

/**
 * One file a finished task delivered, as Mother Claude shows it (`GET
 * /api/teams/{id}/tasks/{task}/deliverables/{n}`): the object its check
 * recorded, else the file as it is now in its folder (saying when it
 * changed since). Markdown rendered as session pages render it (escaped
 * first, no image loaded), other text as it is, an image from its bytes; a
 * film or a recording plays from an address of its own, in parts, so that
 * one can jump in it. Anything else, a web page too, is only named, with why
 * it is not shown, and nothing in it runs. What the server refuses (a
 * secret's name, gone since) is said in its words.
 *
 * A text is copied as it was written, a picture as a picture (to paste where
 * it goes), and any of them saved as a file; the desktop also shows it in
 * Finder or File Explorer.
 */
@Component({
  selector: 'mc-deliverable-view',
  imports: [CodeCopyDirective, IconComponent, TPipe],
  template: `
    @if (error()) {
      <p class="notice error" role="alert">{{ error() }}</p>
      <button class="btn small" type="button" name="read-again" (click)="readAgain()">
        {{ 'Try again' | t }}
      </button>
    } @else if (file(); as f) {
      <div class="view" [attr.data-kind]="f.kind">
        <p class="small faint src">
          {{
            f.from === 'commit'
              ? ('As its task’s work left it, in the commit Mother Claude recorded' | t)
              : ('As it is now in its folder' | t)
          }}
          · {{ size(f.size) }}
        </p>
        @if (f.changedSince) {
          <p class="notice warn changed">
            {{ 'It changed since Mother Claude checked it when the task finished.' | t }}
          </p>
        }
        @if (f.kind === 'image') {
          <img class="image" [src]="imageSrc()" [alt]="f.path" />
        } @else if (f.kind === 'video' || f.kind === 'audio') {
          @if (playing(); as src) {
            @if (f.kind === 'video') {
              <video
                class="film"
                controls
                playsinline
                preload="metadata"
                [src]="src"
                [attr.aria-label]="f.path"
                (loadedmetadata)="ready($event)"
                (timeupdate)="plays($event)"
                (error)="unplayed(f, $event)"
              ></video>
            } @else {
              <audio
                class="sound"
                controls
                preload="metadata"
                [src]="src"
                [attr.aria-label]="f.path"
                (loadedmetadata)="ready($event)"
                (timeupdate)="plays($event)"
                (error)="unplayed(f, $event)"
              ></audio>
            }
          } @else if (cannot()) {
            <p class="notice warn">{{ cannot() }}</p>
            <button class="btn small" type="button" name="again" (click)="playAgain()">
              {{ 'Try again' | t }}
            </button>
          } @else if (wanted()) {
            <p class="small muted" role="status">{{ onItsWay() }}</p>
          } @else {
            <div class="away small">
              <span>{{
                'It is on {computer}: bring it here to play it.'
                  | t: { computer: f.elsewhere ?? '' }
              }}</span>
              <button class="btn small" type="button" name="bring" (click)="play()">
                {{ 'Bring it here' | t }}
              </button>
            </div>
          }
        } @else if (f.kind === 'file') {
          <p class="small">{{ f.why }}</p>
        } @else if (f.format === 'markdown') {
          <div class="md doc" mcCodeCopy [innerHTML]="html()"></div>
        } @else {
          <pre class="plain">{{ f.text }}</pre>
        }
      </div>
    } @else {
      <p class="small muted">{{ 'Reading…' | t }}</p>
    }
    @if (file() || (error() && auth.isDesktop())) {
      <div class="acts">
        @if (file(); as f) {
          @if (f.kind === 'text' || (f.kind === 'image' && pictures)) {
            <button class="btn small" type="button" [disabled]="busy()" (click)="copy(f)">
              <mc-icon [name]="copied() ? 'check' : 'copy'" [size]="14" />
              {{
                copied()
                  ? ('Copied' | t)
                  : f.kind === 'text'
                    ? ('Copy text' | t)
                    : ('Copy picture' | t)
              }}
            </button>
          }
          <button class="btn small" type="button" [disabled]="busy()" (click)="save(f)">
            <mc-icon name="download" [size]="14" /> {{ 'Save as…' | t }}
          </button>
        }
        @if (auth.isDesktop()) {
          <button class="btn small" type="button" [disabled]="busy()" (click)="reveal()">
            {{ revealText }}
          </button>
        }
        @if (said(); as s) {
          <span class="small" [class.bad]="s.bad" role="status">{{ s.text }}</span>
        } @else if (come() !== null && !wanted()) {
          <span class="small muted" role="status">{{ onItsWay() }}</span>
        }
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: block;
        margin-top: 0.35rem;
      }
      .view {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .src,
      .changed {
        margin: 0;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.35rem 0.45rem;
        margin-top: 0.45rem;
        overflow-wrap: anywhere;
      }
      .bad {
        color: var(--red);
      }
      .doc {
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel);
        overflow-wrap: anywhere;
        max-height: 60vh;
        overflow: auto;
      }
      .plain {
        margin: 0;
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--code-bg);
        font-family: var(--mono);
        font-size: 0.8rem;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        max-height: 60vh;
        overflow: auto;
      }
      .film {
        display: block;
        width: 100%;
        max-height: 70vh;
        border-radius: var(--radius-sm);
        background: #000;
      }
      .sound {
        display: block;
        width: 100%;
      }
      .away {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.4rem 0.7rem;
      }
      .image {
        display: block;
        max-width: 100%;
        max-height: 60vh;
        object-fit: contain;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel-2);
      }
    `,
  ],
})
export class DeliverableViewComponent {
  private api = inject(ApiService);
  private saver = inject(FileSaverService);
  protected readonly auth = inject(AuthService);

  /** The team's id. */
  readonly team = input.required<string>();
  readonly task = input.required<number>();
  /** Its number in the task's list (1 first). */
  readonly n = input.required<number>();
  /** Read again when this changes (the task changed). */
  readonly version = input<string | number>('');

  protected readonly file = signal<DeliverableView | null>(null);
  protected readonly error = signal('');
  /** Something is being copied, saved or shown now. */
  protected readonly busy = signal(false);
  protected readonly copied = signal(false);
  /** What came of the last press, when there is something to say. */
  protected readonly said = signal<{ text: string; bad?: boolean } | null>(null);
  protected readonly pictures = copiesPictures();
  /** "Show in Finder" and the like, in the language shown. */
  protected readonly revealText = revealLabel(desktopOs(navigator.userAgent));
  protected readonly html = computed(() => {
    const f = this.file();
    return f?.kind === 'text' && f.format === 'markdown' ? renderMarkdown(f.text ?? '') : '';
  });
  /** An image's bytes as the address `img` shows: only a type the server
   * told by its first bytes. */
  protected readonly imageSrc = computed(() => {
    const f = this.file();
    return f?.kind === 'image' && /^image\/(png|jpeg|gif|webp)$/.test(f.mime) && f.data
      ? `data:${f.mime};base64,${f.data}`
      : '';
  });

  /** What the player plays: the file's address, or the whole of it once that
   * could not be played. */
  protected readonly playing = signal('');
  /** Its player is to have it: at once, but for one that another computer
   * has, which the person asks for. */
  protected readonly wanted = signal(false);
  /** Why it cannot be played here. */
  protected readonly cannot = signal('');
  /** How much of it has come, when another computer has it (0 to 1). */
  protected readonly come = signal<number | null>(null);
  protected readonly onItsWay = computed(() => {
    const share = this.come();
    return share === null
      ? tr('Reading…')
      : tr('On its way from the other computer: {percent} %', {
          percent: Math.floor(share * 100),
        });
  });
  private address: MediaAddress | null = null;
  /** When it was given: one ends an hour after its last use. */
  private given = 0;
  /** A whole file held for the player. */
  private held = '';
  /** How often the player could not read what it had, without getting on. */
  private tries = 0;
  /** Where the film is, for a player that goes on with another address; where
   * that one began; and whether it was playing. */
  private at = 0;
  private from = 0;
  private goesOn = false;
  /** Another number once something else is shown, or nothing any more. */
  private turn = 0;

  constructor() {
    effect(() => {
      void this.load(this.team(), this.task(), this.n(), this.version());
    });
    inject(DestroyRef).onDestroy(() => {
      this.reading = '';
      this.forget();
    });
  }

  private reading = '';
  private of = '';

  private async load(team: string, task: number, n: number, version: string | number) {
    const key = `${team}|${task}|${n}|${version}`;
    if (this.reading === key) return;
    this.reading = key;
    // While its task changes, a file goes on being shown, played and saved,
    // unless it is another one by then.
    const of = `${team}|${task}|${n}`;
    const was = this.of === of ? this.file() : null;
    this.of = of;
    if (!was) this.clear();
    try {
      const f = await this.api.getTaskDeliverable(team, task, n);
      if (this.reading !== key) return;
      const same = !!was && sameFile(was, f);
      if (!same) this.clear();
      this.file.set(f);
      const plays = f.kind === 'video' || f.kind === 'audio';
      if (plays && !f.elsewhere && !this.wanted()) await this.play();
    } catch (e) {
      // (What plays, or is being saved, says itself when it cannot go on.)
      if (this.reading !== key || (was && (this.wanted() || this.busy()))) return;
      this.clear();
      this.error.set(describeError(e).text);
    }
  }

  protected readAgain(): void {
    this.reading = this.of = '';
    void this.load(this.team(), this.task(), this.n(), this.version());
  }

  protected playAgain(): Promise<void> {
    this.cannot.set('');
    this.tries = 0;
    return this.play();
  }

  /** Gives the player its address. */
  protected async play(): Promise<void> {
    const turn = this.turn;
    this.wanted.set(true);
    try {
      await this.fresh();
      if (this.turn === turn) this.playing.set(this.address?.src ?? '');
    } catch (e) {
      if (this.turn === turn) this.cannot.set(describeError(e).text);
    }
  }

  /** A new address the file is played or saved from, once it is here: asked
   * for as long as this shows the file. */
  private async fresh(): Promise<MediaAddress> {
    const [team, task, n, turn] = [this.team(), this.task(), this.n(), this.turn];
    const wanted = () => this.turn === turn;
    const told = (share: number) => wanted() && this.come.set(share);
    try {
      const at = await this.api.openTaskDeliverable(team, task, n, { told, wanted });
      if (wanted()) [this.address, this.given] = [at, Date.now()];
      return at;
    } finally {
      if (wanted()) this.come.set(null);
    }
  }

  /** The player has the file: it goes on where the one before it was. */
  protected ready(e: Event): void {
    const player = e.target as HTMLMediaElement;
    if (this.at > player.currentTime) player.currentTime = this.at;
    this.from = this.at;
    if (this.goesOn) void player.play().catch(() => undefined);
    this.goesOn = false;
  }

  protected plays(e: Event): void {
    this.at = (e.target as HTMLMediaElement).currentTime;
    // What fails once it got on is another failure.
    if (this.at > this.from + GOT_ON) this.tries = 0;
  }

  /** The player could not read it: its address ended meanwhile (a new one,
   * and it goes on where it was), or something between it and Mother Claude
   * keeps it from the file (all of it then, when it is not too large). */
  protected async unplayed(f: DeliverableView, e: Event): Promise<void> {
    const turn = this.turn;
    const player = e.target as HTMLMediaElement;
    this.at = player.currentTime || this.at;
    this.goesOn = !player.paused;
    if (Date.now() - this.given > ADDRESS_OLD) this.tries = 0;
    const tried = this.tries++;
    this.playing.set('');
    try {
      if (tried === 0) {
        const { src } = await this.fresh();
        if (this.turn === turn) this.playing.set(src);
        return;
      }
      if (tried === 1 && f.size <= WHOLE_MAX && this.address) {
        const whole = await this.api.fetchMediaFile(this.address);
        if (this.turn !== turn) return;
        this.drop();
        this.held = URL.createObjectURL(new Blob([whole], { type: f.mime }));
        this.playing.set(this.held);
        return;
      }
    } catch (err) {
      // (It could not be reached just now: that is not the player's fault.)
      if (this.turn === turn) this.cannot.set(describeError(err).text);
      return;
    }
    if (this.turn === turn) {
      this.cannot.set(tr('It cannot be played here: save it, and open it in a player.'));
    }
  }

  private drop(): void {
    if (this.held) URL.revokeObjectURL(this.held);
    this.held = '';
  }

  /** Nothing is shown, until it is read. */
  private clear(): void {
    this.file.set(null);
    this.error.set('');
    this.said.set(null);
    this.copied.set(false);
    this.forget();
  }

  /** Nothing is played any more. */
  private forget(): void {
    this.turn++;
    this.drop();
    this.address = null;
    [this.tries, this.at, this.from, this.goesOn] = [0, 0, 0, false];
    this.playing.set('');
    this.wanted.set(false);
    this.cannot.set('');
    this.come.set(null);
  }

  protected size(n: number): string {
    return formatBytes(n);
  }

  protected copy(f: DeliverableView): Promise<void> {
    return this.act(async () => {
      const done =
        f.kind === 'text' ? copyText(f.text ?? '') : copyPicture(pictureBlob(f.data ?? '', f.mime));
      if (!(await done)) throw new Error(tr('It could not be copied: save it instead.'));
      this.copied.set(true);
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.copied.set(false), 1500);
    });
  }

  protected save(f: DeliverableView): Promise<void> {
    return this.act(async () => {
      const name = fileName(f.path);
      const went =
        f.kind === 'text'
          ? await this.saver.save(name, f.text ?? '', 'text/plain;charset=utf-8')
          : f.kind === 'image'
            ? await this.saver.savePicture(name, f.data ?? '', f.mime)
            : // (A new address: the one a player has may have ended.)
              await this.saver.saveMedia(name, await this.fresh());
      if (went.kind === 'saved') {
        this.said.set({ text: tr('Saved to {path}.', { path: went.path }) });
      }
    });
  }

  protected reveal(): Promise<void> {
    return this.act(() => this.api.revealTaskDeliverable(this.team(), this.task(), this.n()));
  }

  private timer?: ReturnType<typeof setTimeout>;

  private async act(f: () => Promise<unknown>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.said.set(null);
    try {
      await f();
    } catch (e) {
      const text =
        e instanceof NoLongerWanted
          ? tr('The file changed meanwhile: save it again.')
          : describeError(e).text;
      this.said.set({ text, bad: true });
    } finally {
      this.busy.set(false);
    }
  }
}
