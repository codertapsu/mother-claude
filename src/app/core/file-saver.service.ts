import { Injectable } from '@angular/core';

import { isTauri } from './platform';

/** Where a file went: a place the person chose (the desktop), the
 * browser's downloads, or nowhere (they cancelled the dialog). */
export type SavedFile =
  { kind: 'saved'; path: string } | { kind: 'downloaded' } | { kind: 'cancelled' };

/**
 * Saving a file the person asked for (a template exported, docs/TEAMS.md
 * "A template to and from a file"): in the desktop app through the system's
 * Save dialog — the `save_file` invoke, an OS concern as the folder picker
 * is, since the window's own downloads go nowhere on macOS — and elsewhere
 * as the browser's download.
 */
@Injectable({ providedIn: 'root' })
export class FileSaverService {
  async save(name: string, text: string, type = 'application/json'): Promise<SavedFile> {
    if (isTauri()) {
      const { invoke } = await import('@tauri-apps/api/core');
      const path = await invoke<string | null>('save_file', { name, text });
      return path ? { kind: 'saved', path } : { kind: 'cancelled' };
    }
    this.download(name, new Blob([text], { type }));
    return { kind: 'downloaded' };
  }

  /** `blob` as the browser's download called `name` (never in the desktop
   * app's window, which saves none on macOS). */
  download(name: string, blob: Blob): void {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.rel = 'noopener';
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }
}
