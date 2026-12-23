import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  inject,
  input,
  signal,
} from '@angular/core';

import { ApiService } from '../core/api.service';
import { tr } from '../core/i18n/i18n';
import { TPipe } from '../core/i18n/t.pipe';
import { NoticeService } from '../core/notice.service';
import { IconComponent } from './icon.component';
import { ImageViewerComponent } from './image-viewer.component';

/**
 * An image from a transcript (`UiEvent.image.ref`). Media needs the bearer
 * token, so it's fetched with auth when scrolled into view and shown from a
 * blob: URL (revoked on destroy). The thumbnail opens the image at full size
 * (`mc-image-viewer`, from the same blob: URL). `alt` is shown in the
 * language shown. One ChatGPT made (`saveable`) can be saved into the
 * conversation's project.
 */
@Component({
  selector: 'mc-media-image',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, ImageViewerComponent, TPipe],
  template: `
    @if (src(); as s) {
      <button
        class="open"
        type="button"
        aria-haspopup="dialog"
        [attr.aria-label]="'View the image at full size' | t"
        [title]="'View the image at full size' | t"
        (click)="viewing.set(true)"
      >
        <img [src]="s" [alt]="alt() | t" loading="lazy" />
      </button>
      @if (viewing()) {
        <mc-image-viewer [src]="s" [alt]="alt() | t" (closed)="viewing.set(false)" />
      }
      @if (saveable()) {
        <p class="save">
          @if (saved(); as file) {
            <span class="muted small" role="status">
              <mc-icon name="check" [size]="14" />
              {{ 'Saved in the project: {file}' | t: { file } }}
            </span>
          } @else {
            <button class="btn small" type="button" [disabled]="saving()" (click)="save()">
              <mc-icon name="download" [size]="14" />
              {{ saving() ? ('Saving…' | t) : ('Save to the project' | t) }}
            </button>
          }
        </p>
      }
    } @else if (failed()) {
      <span class="muted small">{{ 'Image unavailable' | t }}</span>
    } @else {
      <span class="ph" aria-hidden="true"></span>
    }
  `,
  styles: [
    `
      :host {
        display: inline-block;
        max-width: 100%;
      }
      .open {
        display: block;
        max-width: 100%;
        padding: 0;
        border: 0;
        border-radius: var(--radius-sm);
        background: none;
        cursor: zoom-in;
      }
      img {
        display: block;
        max-width: min(100%, 22rem);
        max-height: 18rem;
        border-radius: var(--radius-sm);
        border: 1px solid var(--border);
      }
      .open:hover img {
        border-color: var(--accent);
      }
      .save {
        margin: 0.35rem 0 0;
      }
      .save span {
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        overflow-wrap: anywhere;
      }
      .ph {
        display: block;
        width: 8rem;
        height: 5rem;
        border-radius: var(--radius-sm);
        background: var(--panel-2);
      }
    `,
  ],
})
export class MediaImageComponent {
  private api = inject(ApiService);
  private notices = inject(NoticeService);
  readonly ref = input.required<string>();
  readonly alt = input('Image from the conversation');
  /** A picture ChatGPT made (docs/CHATGPT.md): offer *Save to the project*. */
  readonly saveable = input(false);
  protected readonly src = signal<string | null>(null);
  protected readonly failed = signal(false);
  /** The image is open at full size. */
  protected readonly viewing = signal(false);
  protected readonly saving = signal(false);
  /** Where it was saved, in the project. */
  protected readonly saved = signal('');
  private url: string | null = null;
  private destroyed = false;
  private readonly abort = new AbortController();

  constructor() {
    const host = inject(ElementRef<HTMLElement>).nativeElement as HTMLElement;
    const load = () => void this.load();
    let io: IntersectionObserver | null = null;
    if ('IntersectionObserver' in window) {
      io = new IntersectionObserver((entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          io?.disconnect();
          load();
        }
      });
      io.observe(host);
    } else {
      queueMicrotask(load);
    }
    inject(DestroyRef).onDestroy(() => {
      this.destroyed = true;
      io?.disconnect();
      this.abort.abort();
      if (this.url) URL.revokeObjectURL(this.url);
    });
  }

  /** Put it into the conversation's project, under a name nothing has. */
  protected async save(): Promise<void> {
    if (this.saving()) return;
    this.saving.set(true);
    try {
      this.saved.set((await this.api.savePicture(this.ref())).file);
    } catch (e) {
      this.notices.error(e, undefined, tr('Could not save the picture'));
    } finally {
      this.saving.set(false);
    }
  }

  private async load(): Promise<void> {
    try {
      const blob = await this.api.fetchMedia(this.ref(), this.abort.signal);
      // Gone while it downloaded: a URL made now would never be revoked.
      if (this.destroyed) return;
      this.url = URL.createObjectURL(blob);
      this.src.set(this.url);
    } catch {
      if (!this.destroyed) this.failed.set(true);
    }
  }
}
