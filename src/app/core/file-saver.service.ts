import { Injectable } from '@angular/core';

import { isTauri } from './platform';
import type { MediaAddress } from './teams';

/** Where a file went: a place the person chose (the desktop), the
 * browser's downloads, or nowhere (they cancelled the dialog). */
export type SavedFile =
  { kind: 'saved'; path: string } | { kind: 'downloaded' } | { kind: 'cancelled' };

/**
 * Saving a file the person asked for (a template exported, docs/TEAMS.md
 * "A template to and from a file"; a text, a picture or a film a team
 * delivered, "A goal's results"): in the desktop app through the system's Save dialog
 * — the `save_file` invoke, an OS concern as the folder picker is, since the
 * window's own downloads go nowhere on macOS — and elsewhere as the
 * browser's download.
 */
@Injectable({ providedIn: 'root' })
export class FileSaverService {
  save(name: string, text: string, type = 'application/json'): Promise<SavedFile> {
    return this.put(name, { text }, () => new Blob([text], { type }));
  }

  /** A picture, its bytes in base64. */
  savePicture(name: string, data: string, mime: string): Promise<SavedFile> {
    return this.put(name, { data }, () => pictureBlob(data, mime));
  }

  /** A film or another file of any size, from its address: the desktop copies
   * it to the place the person chooses, a browser downloads it. */
  async saveMedia(name: string, at: MediaAddress): Promise<SavedFile> {
    if (isTauri()) {
      const { invoke } = await import('@tauri-apps/api/core');
      const path = await invoke<string | null>('save_media', { url: at.url });
      return path ? { kind: 'saved', path } : { kind: 'cancelled' };
    }
    this.follow(name, `${at.src}&save=1`);
    return { kind: 'downloaded' };
  }

  private async put(
    name: string,
    content: { text: string } | { data: string },
    blob: () => Blob,
  ): Promise<SavedFile> {
    if (isTauri()) {
      const { invoke } = await import('@tauri-apps/api/core');
      const path = await invoke<string | null>('save_file', { name, ...content });
      return path ? { kind: 'saved', path } : { kind: 'cancelled' };
    }
    this.download(name, blob());
    return { kind: 'downloaded' };
  }

  /** `blob` as the browser's download called `name` (never in the desktop
   * app's window, which saves none on macOS). */
  download(name: string, blob: Blob): void {
    const url = URL.createObjectURL(blob);
    this.follow(name, url);
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }

  /** Have the browser save what is at `href` as `name`. */
  private follow(name: string, href: string): void {
    const a = document.createElement('a');
    a.href = href;
    a.download = name;
    a.rel = 'noopener';
    document.body.appendChild(a);
    a.click();
    a.remove();
  }
}

/** A picture's bytes (`data`, in base64) as a blob. */
export function pictureBlob(data: string, mime: string): Blob {
  const raw = atob(data);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return new Blob([bytes], { type: mime });
}
