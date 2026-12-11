import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  NgZone,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';

import { TPipe } from '../core/i18n/t.pipe';
import { IconComponent } from './icon.component';

/** How far (px) a pressed mouse moves before the press is a drag, not a click. */
const DRAG_SLOP = 4;

interface Size {
  w: number;
  h: number;
}

/** An element's content box: its inner size without padding or scrollbars. */
function contentBox(el: HTMLElement): Size {
  const cs = getComputedStyle(el);
  return {
    w: el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight),
    h: el.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom),
  };
}

const clamp01 = (n: number) => (Number.isFinite(n) ? Math.min(1, Math.max(0, n)) : 0.5);

/**
 * An image at full size, over the whole window: a conversation's image
 * (`mc-media-image`) opened from its thumbnail. On the native `<dialog>`
 * (`showModal()`), as `mc-sheet` is, so the browser gives it the top layer,
 * a focus trap, Escape and an inert page behind it.
 *
 * It opens fitted to the window. An image larger than the window zooms to
 * its actual size (every pixel) with **Actual size** or a click on it,
 * keeping the point clicked under the pointer, and pans by scrolling, by
 * touch or by dragging with a mouse; **Fit to screen** or a click goes
 * back. A click beside the image, Escape and **Close** emit `closed`: the
 * parent removes the viewer. `src` is the parent's (a blob: URL it revokes
 * when it goes) and `alt` is given in the language shown.
 */
@Component({
  selector: 'mc-image-viewer',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    <dialog
      #dlg
      class="viewer"
      [attr.aria-label]="alt()"
      (cancel)="onCancel($event)"
      (close)="onClose()"
    >
      <div class="bar">
        @if (natural(); as n) {
          <span class="dims">{{ '{w} × {h} px' | t: { w: n.w, h: n.h } }}</span>
        }
        <span class="grow"></span>
        @if (canZoom()) {
          <button class="btn ghost small zoom" type="button" (click)="toggle()">
            <mc-icon [name]="zoomed() ? 'minus' : 'plus'" [size]="16" />
            {{ zoomed() ? ('Fit to screen' | t) : ('Actual size' | t) }}
          </button>
        }
        <button
          class="btn ghost icon-only close"
          type="button"
          [attr.aria-label]="'Close' | t"
          (click)="closed.emit()"
        >
          <mc-icon name="x" />
        </button>
      </div>
      <div
        #stage
        class="stage"
        [class.zoomable]="canZoom()"
        [class.zoomed]="zoomed()"
        [class.dragging]="dragging()"
      >
        <img #img [src]="src()" [alt]="alt()" draggable="false" (load)="measure()" />
      </div>
    </dialog>
  `,
  styles: [
    `
      :host {
        display: contents;
      }
      .viewer {
        position: fixed;
        inset: 0;
        width: 100%;
        height: var(--vvh, 100dvh);
        max-width: none;
        max-height: none;
        margin: 0;
        padding: 0;
        border: 0;
        background: rgba(6, 7, 10, 0.94);
        color: #f4f4f6;
        color-scheme: dark;
        overflow: hidden;
      }
      .viewer[open] {
        display: flex;
        flex-direction: column;
      }
      .viewer::backdrop {
        background: transparent;
      }
      .bar {
        flex: 0 0 auto;
        display: flex;
        align-items: center;
        gap: 0.35rem;
        padding: max(0.4rem, env(safe-area-inset-top)) max(0.5rem, env(safe-area-inset-right))
          0.4rem max(0.85rem, env(safe-area-inset-left));
      }
      .dims {
        font-size: 0.8rem;
        opacity: 0.75;
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
      }
      .grow {
        flex: 1;
      }
      .bar .btn {
        color: inherit;
      }
      .bar .btn:hover:not(:disabled) {
        background: rgba(255, 255, 255, 0.12);
        border-color: transparent;
      }
      .stage {
        position: relative;
        flex: 1 1 auto;
        min-height: 0;
        display: flex;
        overflow: auto;
        overscroll-behavior: contain;
        user-select: none;
        padding: 0.5rem max(0.5rem, env(safe-area-inset-right))
          max(0.5rem, env(safe-area-inset-bottom)) max(0.5rem, env(safe-area-inset-left));
      }
      /* Auto margins centre the image, and never push a larger one out of
         reach of the scrollbars as centring by alignment would. */
      img {
        flex: none;
        margin: auto;
        max-width: 100%;
        max-height: 100%;
        -webkit-user-drag: none;
      }
      .zoomable img {
        cursor: zoom-in;
      }
      .zoomed img {
        max-width: none;
        max-height: none;
        cursor: grab;
      }
      .dragging img {
        cursor: grabbing;
      }
    `,
  ],
})
export class ImageViewerComponent {
  /** The image: the parent's URL. */
  readonly src = input.required<string>();
  /** What it shows, in the language shown. */
  readonly alt = input('');
  readonly closed = output<void>();

  private readonly dlg = viewChild.required<ElementRef<HTMLDialogElement>>('dlg');
  private readonly stage = viewChild.required<ElementRef<HTMLElement>>('stage');
  private readonly img = viewChild.required<ElementRef<HTMLImageElement>>('img');
  private readonly injector = inject(Injector);
  private readonly zone = inject(NgZone);

  /** The image's own size, once it loaded. */
  protected readonly natural = signal<Size | null>(null);
  /** The room the window gives it. */
  private readonly room = signal<Size | null>(null);
  private readonly actual = signal(false);
  protected readonly dragging = signal(false);
  /** Only an image larger than the window has more to show. */
  protected readonly canZoom = computed(() => {
    const n = this.natural();
    const r = this.room();
    return !!n && !!r && (n.w > r.w || n.h > r.h);
  });
  protected readonly zoomed = computed(() => this.actual() && this.canZoom());

  private returnFocus: HTMLElement | null = null;
  private press: { id: number; x: number; y: number; left: number; top: number } | null = null;
  /** The last press dragged: the click that ends it is no click. */
  private moved = false;
  private destroyed = false;
  private readonly cleanups: (() => void)[] = [];

  constructor() {
    afterNextRender(() => this.open());
    inject(DestroyRef).onDestroy(() => {
      this.destroyed = true;
      for (const undo of this.cleanups) undo();
      const dlg = this.dlg().nativeElement;
      if (dlg.open) dlg.close();
      this.returnFocus?.focus?.({ preventScroll: true });
    });
  }

  /** The image's size and the room for it, again (it loaded, the window changed). */
  protected measure(): void {
    const img = this.img().nativeElement;
    if (img.naturalWidth > 0) this.natural.set({ w: img.naturalWidth, h: img.naturalHeight });
    this.room.set(contentBox(this.stage().nativeElement));
  }

  protected toggle(): void {
    const stage = this.stage().nativeElement;
    const at = stage.getBoundingClientRect();
    this.zoomAt(at.left + stage.clientWidth / 2, at.top + stage.clientHeight / 2);
  }

  protected onCancel(e: Event): void {
    // Escape: the parent removes the viewer.
    e.preventDefault();
    this.closed.emit();
  }

  /** The dialog closed by itself (the browser may, on a second Escape). */
  protected onClose(): void {
    if (!this.destroyed) this.closed.emit();
  }

  private open(): void {
    const dlg = this.dlg().nativeElement;
    const stage = this.stage().nativeElement;
    this.returnFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    try {
      dlg.showModal();
    } catch {
      dlg.setAttribute('open', '');
    }
    this.measure();
    // Listened to outside Angular, so a moving pointer checks nothing; what
    // changes the view goes back in (`inside`).
    const inside = (fn: () => void) => this.zone.run(fn);
    this.zone.runOutsideAngular(() => {
      const on = <K extends keyof HTMLElementEventMap>(
        type: K,
        fn: (e: HTMLElementEventMap[K]) => void,
      ) => {
        stage.addEventListener(type, fn);
        this.cleanups.push(() => stage.removeEventListener(type, fn));
      };
      on('click', (e) => inside(() => this.onClick(e)));
      on('pointerdown', (e) => this.onPointerDown(e));
      on('pointermove', (e) => this.onPointerMove(e, inside));
      on('pointerup', (e) => this.onPointerUp(e, inside));
      on('pointercancel', (e) => this.onPointerUp(e, inside));
      if ('ResizeObserver' in window) {
        const ro = new ResizeObserver(() => inside(() => this.measure()));
        ro.observe(stage);
        this.cleanups.push(() => ro.disconnect());
      }
    });
  }

  /** On the image: zoom in or out there. Beside it: close. */
  private onClick(e: MouseEvent): void {
    if (this.moved) {
      this.moved = false;
      return;
    }
    if (e.target === this.img().nativeElement) {
      if (this.canZoom()) this.zoomAt(e.clientX, e.clientY);
    } else if (e.target === this.stage().nativeElement) {
      this.closed.emit();
    }
  }

  /** Zoom to the actual size, keeping the window's point (x, y) where it is; or back out. */
  private zoomAt(x: number, y: number): void {
    if (this.zoomed()) {
      this.actual.set(false);
      return;
    }
    const img = this.img().nativeElement;
    const stage = this.stage().nativeElement;
    const box = img.getBoundingClientRect();
    const at = stage.getBoundingClientRect();
    // The point as a fraction of the image, and its place in the stage.
    const fx = clamp01((x - box.left) / box.width);
    const fy = clamp01((y - box.top) / box.height);
    const px = x - at.left - stage.clientLeft;
    const py = y - at.top - stage.clientTop;
    this.actual.set(true);
    afterNextRender(
      () => {
        stage.scrollLeft = img.offsetLeft + fx * img.offsetWidth - px;
        stage.scrollTop = img.offsetTop + fy * img.offsetHeight - py;
      },
      { injector: this.injector },
    );
  }

  private onPointerDown(e: PointerEvent): void {
    this.moved = false;
    if (e.pointerType !== 'mouse' || e.button !== 0 || !this.zoomed()) return;
    const stage = this.stage().nativeElement;
    e.preventDefault();
    this.press = {
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      left: stage.scrollLeft,
      top: stage.scrollTop,
    };
  }

  private onPointerMove(e: PointerEvent, inside: (fn: () => void) => void): void {
    const p = this.press;
    if (!p || e.pointerId !== p.id) return;
    const dx = e.clientX - p.x;
    const dy = e.clientY - p.y;
    const stage = this.stage().nativeElement;
    if (!this.moved) {
      if (Math.abs(dx) + Math.abs(dy) < DRAG_SLOP) return;
      this.moved = true;
      inside(() => this.dragging.set(true));
      try {
        stage.setPointerCapture(e.pointerId);
      } catch {
        // A pointer the browser does not track (a synthetic event): pan anyway.
      }
    }
    stage.scrollLeft = p.left - dx;
    stage.scrollTop = p.top - dy;
  }

  private onPointerUp(e: PointerEvent, inside: (fn: () => void) => void): void {
    if (!this.press || e.pointerId !== this.press.id) return;
    this.press = null;
    if (this.dragging()) inside(() => this.dragging.set(false));
  }
}
