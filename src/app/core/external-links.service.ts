import { DOCUMENT, DestroyRef, Injectable, inject } from '@angular/core';

import { tr } from './i18n/i18n';
import { NoticeService } from './notice.service';
import { isTauri } from './platform';

/**
 * Links that open a page of their own (`target="_blank"`), in the desktop app:
 * its window opens no second one, so such a link did nothing there. A Tauri
 * invoke (`open_link`) opens the page in the person's own browser, an OS
 * concern the server has no part in. In a browser and on a phone, links work
 * by themselves.
 */
@Injectable({ providedIn: 'root' })
export class ExternalLinksService {
  private readonly doc = inject(DOCUMENT);
  private readonly notices = inject(NoticeService);
  private readonly until = new AbortController();

  constructor() {
    inject(DestroyRef).onDestroy(() => this.until.abort());
  }

  /** From now on (the app, as it starts). */
  start(): void {
    if (!isTauri()) return;
    // Before anything in the page can keep the click to itself.
    const how = { capture: true, signal: this.until.signal };
    this.doc.addEventListener('click', (e) => this.follow(e), how);
    // (The middle button asks for a page of its own for any link.)
    this.doc.addEventListener('auxclick', (e) => this.follow(e), how);
  }

  private follow(e: MouseEvent): void {
    if (e.button > 1) return;
    const link = (e.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null;
    if (!link || link.target !== '_blank' || !/^https?:$/.test(link.protocol)) return;
    e.preventDefault();
    void this.open(link.href);
  }

  /** Open a web page in the person's browser. */
  async open(url: string): Promise<void> {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('open_link', { url });
    } catch (e) {
      this.notices.error(e, undefined, tr('Open the page'));
    }
  }
}
