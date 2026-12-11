import { TestBed } from '@angular/core/testing';

import { ApiService } from '../core/api.service';
import { MediaImageComponent } from './media-image.component';

describe('MediaImageComponent', () => {
  it('makes no object URL when it is destroyed before the image arrives', async () => {
    let deliver!: (b: Blob) => void;
    let signal: AbortSignal | undefined;
    TestBed.configureTestingModule({
      providers: [
        {
          provide: ApiService,
          useValue: {
            fetchMedia: (_ref: string, s?: AbortSignal) => {
              signal = s;
              return new Promise<Blob>((r) => (deliver = r));
            },
          },
        },
      ],
    });
    const create = vi.spyOn(URL, 'createObjectURL');
    const fixture = TestBed.createComponent(MediaImageComponent);
    fixture.componentRef.setInput('ref', '/api/sessions/s1/media/1/u/0');
    document.body.appendChild(fixture.nativeElement);
    fixture.detectChanges();
    // Wait for the observer to start the download.
    for (let i = 0; i < 20 && !deliver; i++) await new Promise((r) => setTimeout(r, 10));
    expect(deliver).toBeDefined();
    fixture.destroy();
    (fixture.nativeElement as HTMLElement).remove();
    expect(signal?.aborted).toBe(true);
    deliver(new Blob(['x'], { type: 'image/png' }));
    await new Promise((r) => setTimeout(r, 0));
    expect(create).not.toHaveBeenCalled();
  });

  it('opens the image at full size from its thumbnail, and closes it again', async () => {
    const c = document.createElement('canvas');
    c.width = 40;
    c.height = 30;
    const blob = await new Promise<Blob>((r, no) =>
      c.toBlob((b) => (b ? r(b) : no(new Error('no blob'))), 'image/png'),
    );
    TestBed.configureTestingModule({
      providers: [{ provide: ApiService, useValue: { fetchMedia: async () => blob } }],
    });
    const fixture = TestBed.createComponent(MediaImageComponent);
    fixture.componentRef.setInput('ref', '/api/sessions/s1/media/1/u/0');
    const el = fixture.nativeElement as HTMLElement;
    document.body.appendChild(el);
    fixture.autoDetectChanges();
    const until = async (ok: () => boolean, what: string) => {
      for (let i = 0; i < 300 && !ok(); i++) {
        await new Promise((r) => setTimeout(r, 10));
        await fixture.whenStable();
      }
      expect(ok(), what).toBe(true);
    };
    try {
      await until(() => !!el.querySelector('button.open img'), 'the thumbnail');
      const open = el.querySelector('button.open') as HTMLButtonElement;
      expect(open.getAttribute('aria-label')).toBe('View the image at full size');
      expect(el.querySelector('mc-image-viewer')).toBeNull();

      open.click();
      await until(() => !!el.querySelector('mc-image-viewer dialog[open] .dims'), 'the viewer');
      const thumb = open.querySelector('img') as HTMLImageElement;
      const full = el.querySelector('mc-image-viewer .stage img') as HTMLImageElement;
      expect(full.src).toBe(thumb.src);
      expect(full.alt).toBe('Image from the conversation');

      (el.querySelector('mc-image-viewer button[aria-label="Close"]') as HTMLButtonElement).click();
      await until(() => !el.querySelector('mc-image-viewer'), 'closed');
    } finally {
      fixture.destroy();
      el.remove();
    }
  });
});
