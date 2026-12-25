import { Injectable, inject } from '@angular/core';

import type { ApiService } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { NoticeService } from '../../core/notice.service';
import { SkillDone, loadingText } from '../../core/skills';
import { skillError } from '../../core/skills-text';

/**
 * What a change to a skill did, said with *Undo* (docs/SKILLS.md): the one
 * place to take back a change made on another computer, whose Skills page is
 * there.
 */
@Injectable({ providedIn: 'root' })
export class SkillNotices {
  private readonly notices = inject(NoticeService);

  /** `api` is the computer's the change was made on. */
  tell(text: string, done: SkillDone, api: ApiService): void {
    // (How the session's others stand says nothing of one that is gone.)
    const news = done.what === 'removed' ? null : done.loading;
    const said = news ? `${text} ${loadingText(news)}` : text;
    this.notices.success(said, {
      action: { label: tr('Undo'), run: () => void this.undo(done, api) },
    });
  }

  private async undo(done: SkillDone, api: ApiService): Promise<void> {
    try {
      await api.undoSkill(done.change);
      this.notices.success(tr('Undone: {name} is as it was.', { name: done.name }));
    } catch (e) {
      this.notices.show('error', `${tr('Undo')}: ${skillError(e)}`);
    }
  }
}
