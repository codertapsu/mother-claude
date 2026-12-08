import { Injectable } from '@angular/core';

import { isTauri } from './platform';

/**
 * The system's folder picker, in the desktop app only: a Tauri invoke
 * (`pick_folder`), an OS concern the server has no part in. Elsewhere — a
 * phone, a browser — there is none and folders are typed.
 */
@Injectable({ providedIn: 'root' })
export class FolderPickerService {
  /** Whether a picker can be opened here. */
  available(): boolean {
    return isTauri();
  }

  /** The folder the person chose, opening at `start` when that is one;
   * null when they cancel or there is no picker. */
  async pick(start?: string): Promise<string | null> {
    if (!this.available()) return null;
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      return (await invoke<string | null>('pick_folder', { start: start?.trim() || null })) ?? null;
    } catch {
      return null;
    }
  }
}
