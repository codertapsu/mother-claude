import { ComponentFixture, TestBed } from '@angular/core/testing';

import { ImageViewerComponent } from './image-viewer.component';

/** A PNG of the given size, drawn on a canvas. */
function png(w: number, h: number): string {
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const g = c.getContext('2d') as CanvasRenderingContext2D;
  g.fillStyle = '#3a6';
  g.fillRect(0, 0, w, h);
  return c.toDataURL('image/png');
}

describe('ImageViewerComponent', () => {
  let fixture: ComponentFixture<ImageViewerComponent> | undefined;
  let closed = 0;

  afterEach(() => {
    fixture?.destroy();
    (fixture?.nativeElement as HTMLElement | undefined)?.remove();
    fixture = undefined;
  });

  /** Wait (up to 3 s) until `ok`: the image loads, the view settles. */
  const until = async (ok: () => boolean, what: string) => {
    for (let i = 0; i < 300 && !ok(); i++) {
      await new Promise((r) => setTimeout(r, 10));
      await fixture?.whenStable();
    }
    expect(ok(), what).toBe(true);
  };

  const render = async (src: string) => {
    const f = TestBed.createComponent(ImageViewerComponent);
    fixture = f;
    f.componentRef.setInput('src', src);
    f.componentRef.setInput('alt', 'A screenshot');
    closed = 0;
    f.componentInstance.closed.subscribe(() => closed++);
    document.body.appendChild(f.nativeElement);
    f.autoDetectChanges();
    const el = f.nativeElement as HTMLElement;
    await until(() => !!el.querySelector('dialog[open] .dims'), 'opened and measured');
    return {
      el,
      dialog: el.querySelector('dialog') as HTMLDialogElement,
      stage: el.querySelector('.stage') as HTMLElement,
      img: el.querySelector('.stage img') as HTMLImageElement,
    };
  };

  const text = (el: Element | null) => (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const width = (img: HTMLImageElement) => Math.round(img.getBoundingClientRect().width);
  const zoomButton = (el: HTMLElement) =>
    el.querySelector('button.zoom') as HTMLButtonElement | null;
  const clickAt = (target: Element, x: number, y: number) =>
    target.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: x, clientY: y }));
  const pointer = (target: Element, type: string, x: number, y: number) =>
    target.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        pointerId: 7,
        pointerType: 'mouse',
        button: 0,
        clientX: x,
        clientY: y,
      }),
    );

  it('opens over the window, with the image and its own size', async () => {
    const { el, dialog, img } = await render(png(3000, 2000));
    expect(dialog.open).toBe(true);
    expect(dialog.getAttribute('aria-label')).toBe('A screenshot');
    expect(img.alt).toBe('A screenshot');
    expect(text(el.querySelector('.dims'))).toBe('3000 × 2000 px');
  });

  it('fits a large image to the window, and shows every pixel at Actual size', async () => {
    const { el, img } = await render(png(3000, 2000));
    expect(width(img)).toBeLessThan(3000);
    expect(text(zoomButton(el))).toBe('Actual size');

    zoomButton(el)?.click();
    await until(() => width(img) === 3000, 'actual size');
    expect(text(zoomButton(el))).toBe('Fit to screen');

    zoomButton(el)?.click();
    await until(() => width(img) < 3000, 'fitted again');
    expect(text(zoomButton(el))).toBe('Actual size');
    expect(closed).toBe(0);
  });

  it('zooms in where the image is clicked, and out with another click', async () => {
    const { img } = await render(png(3000, 2000));
    const box = img.getBoundingClientRect();
    // Whole pixels: a MouseEvent keeps its coordinates as integers.
    const x = Math.round(box.left + box.width * 0.75);
    const y = Math.round(box.top + box.height * 0.5);
    const fx = (x - box.left) / box.width;
    const fy = (y - box.top) / box.height;
    clickAt(img, x, y);
    await until(() => width(img) === 3000, 'zoomed in');
    // The point clicked (about three quarters across, half way down) is
    // still under the pointer.
    const at = img.getBoundingClientRect();
    expect(Math.abs(at.left + fx * 3000 - x)).toBeLessThanOrEqual(1);
    expect(Math.abs(at.top + fy * 2000 - y)).toBeLessThanOrEqual(1);

    clickAt(img, x, y);
    await until(() => width(img) < 3000, 'zoomed out');
    expect(closed).toBe(0);
  });

  it('pans a zoomed image when a mouse drags it, and the drag is no click', async () => {
    const { el, stage, img } = await render(png(3000, 2000));
    zoomButton(el)?.click();
    await until(() => width(img) === 3000, 'actual size');
    const left = stage.scrollLeft;
    const top = stage.scrollTop;

    pointer(img, 'pointerdown', 300, 300);
    pointer(img, 'pointermove', 250, 280);
    pointer(img, 'pointerup', 250, 280);
    clickAt(img, 250, 280); // the click a browser sends after the drag
    await fixture?.whenStable();

    expect(stage.scrollLeft).toBe(left + 50);
    expect(stage.scrollTop).toBe(top + 20);
    expect(width(img)).toBe(3000);
    expect(closed).toBe(0);
  });

  it('shows a small image as it is, with nothing to zoom', async () => {
    const { el, img } = await render(png(20, 10));
    expect(text(el.querySelector('.dims'))).toBe('20 × 10 px');
    expect(zoomButton(el)).toBeNull();
    expect(width(img)).toBe(20);
    const box = img.getBoundingClientRect();
    clickAt(img, box.left + 5, box.top + 5);
    await fixture?.whenStable();
    expect(width(img)).toBe(20);
    expect(closed).toBe(0);
  });

  it('closes on a click beside the image', async () => {
    const { stage } = await render(png(20, 10));
    clickAt(stage, 5, 5);
    expect(closed).toBe(1);
  });

  it('closes on Escape, leaving the dialog for its parent to remove', async () => {
    const { dialog } = await render(png(20, 10));
    const esc = new Event('cancel', { cancelable: true });
    dialog.dispatchEvent(esc);
    expect(esc.defaultPrevented).toBe(true);
    expect(closed).toBe(1);
    expect(dialog.open).toBe(true);
  });

  it('closes with its Close button', async () => {
    const { el } = await render(png(20, 10));
    (el.querySelector('button[aria-label="Close"]') as HTMLButtonElement).click();
    expect(closed).toBe(1);
  });

  it('gives the focus back when it goes', async () => {
    const before = document.createElement('button');
    document.body.appendChild(before);
    before.focus();
    const { dialog } = await render(png(20, 10));
    expect(dialog.contains(document.activeElement)).toBe(true);
    fixture?.destroy();
    expect(dialog.open).toBe(false);
    expect(document.activeElement).toBe(before);
    before.remove();
  });
});
