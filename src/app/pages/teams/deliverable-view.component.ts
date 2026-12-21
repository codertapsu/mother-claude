import { Component, computed, effect, inject, input, signal } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { formatBytes } from '../../core/data-jobs';
import { TPipe } from '../../core/i18n/t.pipe';
import { DeliverableView } from '../../core/teams';
import { CodeCopyDirective } from '../../shared/code-copy.directive';
import { renderMarkdown } from '../../shared/markdown';

/**
 * One file a finished task delivered, as Mother Claude shows it (`GET
 * /api/teams/{id}/tasks/{task}/deliverables/{n}`): the object its check
 * recorded, else the file as it is now in its folder (saying when it
 * changed since). Markdown rendered as session pages render it (escaped
 * first, no image loaded), other text as it is, an image from its bytes;
 * never a web page, and nothing in it runs. What the server refuses (too
 * large, a secret's name, gone since) is said in its words.
 */
@Component({
  selector: 'mc-deliverable-view',
  imports: [CodeCopyDirective, TPipe],
  template: `
    @if (error()) {
      <p class="notice error" role="alert">{{ error() }}</p>
    } @else if (file(); as f) {
      <div class="view" [attr.data-kind]="f.kind">
        <p class="small faint src">
          {{
            f.from === 'commit'
              ? ('As its task’s work left it, in the commit Mother Claude recorded' | t)
              : ('As it is now in its folder' | t)
          }}
          · {{ size(f.size) }}
        </p>
        @if (f.changedSince) {
          <p class="notice warn changed">
            {{ 'It changed since Mother Claude checked it when the task finished.' | t }}
          </p>
        }
        @if (f.kind === 'image') {
          <img class="image" [src]="imageSrc()" [alt]="f.path" />
        } @else if (f.format === 'markdown') {
          <div class="md doc" mcCodeCopy [innerHTML]="html()"></div>
        } @else {
          <pre class="plain">{{ f.text }}</pre>
        }
      </div>
    } @else {
      <p class="small muted">{{ 'Reading…' | t }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: block;
        margin-top: 0.35rem;
      }
      .view {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .src,
      .changed {
        margin: 0;
      }
      .doc {
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel);
        overflow-wrap: anywhere;
        max-height: 60vh;
        overflow: auto;
      }
      .plain {
        margin: 0;
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--code-bg);
        font-family: var(--mono);
        font-size: 0.8rem;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        max-height: 60vh;
        overflow: auto;
      }
      .image {
        display: block;
        max-width: 100%;
        max-height: 60vh;
        object-fit: contain;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel-2);
      }
    `,
  ],
})
export class DeliverableViewComponent {
  private api = inject(ApiService);

  /** The team's id. */
  readonly team = input.required<string>();
  readonly task = input.required<number>();
  /** Its number in the task's list (1 first). */
  readonly n = input.required<number>();
  /** Read again when this changes (the task changed). */
  readonly version = input<string | number>('');

  protected readonly file = signal<DeliverableView | null>(null);
  protected readonly error = signal('');
  protected readonly html = computed(() => {
    const f = this.file();
    return f?.kind === 'text' && f.format === 'markdown' ? renderMarkdown(f.text ?? '') : '';
  });
  /** An image's bytes as the address `img` shows: only a type the server
   * told by its first bytes. */
  protected readonly imageSrc = computed(() => {
    const f = this.file();
    return f?.kind === 'image' && /^image\/(png|jpeg|gif|webp)$/.test(f.mime) && f.data
      ? `data:${f.mime};base64,${f.data}`
      : '';
  });

  constructor() {
    effect(() => {
      void this.load(this.team(), this.task(), this.n(), this.version());
    });
  }

  private reading = '';

  private async load(team: string, task: number, n: number, version: string | number) {
    const key = `${team}|${task}|${n}|${version}`;
    if (this.reading === key) return;
    this.reading = key;
    this.file.set(null);
    this.error.set('');
    try {
      const f = await this.api.getTaskDeliverable(team, task, n);
      if (this.reading === key) this.file.set(f);
    } catch (e) {
      if (this.reading === key) this.error.set(describeError(e).text);
    }
  }

  protected size(n: number): string {
    return formatBytes(n);
  }
}
