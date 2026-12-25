import { Injectable, inject, signal } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { isChatGpt } from '../../core/chatgpt';
import { SessionSummary } from '../../core/models';

/** Sessions offered to choose from. */
const SESSIONS = 200;

/**
 * The projects and the sessions a skill can be added to (docs/SKILLS.md),
 * kept between two choices: what was chosen before is shown at once while
 * they are read again. This computer's: on a session's page its own places
 * are offered instead.
 */
@Injectable({ providedIn: 'root' })
export class SkillLists {
  private readonly api = inject(ApiService);

  /** The projects' folders, each where its sessions read their skills from:
   * a folder within a repository is that repository. */
  readonly projects = signal<string[]>([]);
  readonly sessions = signal<SessionSummary[]>([]);
  /** They were read at least once. */
  readonly known = signal(false);
  /** Why they could not be read. */
  readonly error = signal('');
  private asking: Promise<void> | null = null;

  /** Read them (again). */
  load(): Promise<void> {
    this.asking ??= this.ask().finally(() => (this.asking = null));
    return this.asking;
  }

  private async ask(): Promise<void> {
    this.error.set('');
    try {
      const [skills, all] = await Promise.all([
        this.api.getSkills(),
        this.api.listSessions({ scope: 'all', limit: SESSIONS }),
      ]);
      const mayHave = (s: SessionSummary) => !isChatGpt(s) && !s.livesOn && (s.owned || !s.live);
      this.projects.set(skills.folders);
      this.sessions.set((all.sessions ?? []).filter(mayHave));
      this.known.set(true);
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }
}
