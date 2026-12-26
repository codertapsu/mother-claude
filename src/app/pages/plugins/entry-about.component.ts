import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { DirectoryEntry } from '../../core/plugin-directory';
import { renderMarkdown } from '../../shared/markdown';

/** What Anthropic's directory says of a connector or an extension: what it
 * is for, who makes it, its pages and its tools. */
@Component({
  selector: 'mc-entry-about',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @let e = entry();
    @if (e.publisher) {
      <p class="muted small by">{{ 'By {name}' | t: { name: e.publisher } }}</p>
    }
    <div class="md small text" [innerHTML]="text()"></div>
    <p class="small links">
      @for (l of links(); track l.url) {
        <a [href]="l.url" target="_blank" rel="noopener noreferrer">{{ l.label | t }}</a>
      }
    </p>
    @if (e.tools.length) {
      <details class="small">
        <summary>{{ 'Its tools ({n})' | t: { n: e.tools.length } }}</summary>
        <p class="tools">{{ e.tools.join(', ') }}</p>
      </details>
    }
  `,
  styles: [
    `
      :host {
        display: block;
        margin-bottom: 0.75rem;
      }
      p {
        margin: 0 0 0.5rem;
      }
      .text {
        margin: 0 0 0.5rem;
        overflow-wrap: anywhere;
      }
      .links {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem 0.9rem;
      }
      .tools {
        margin: 0.35rem 0 0;
        font-family: var(--mono);
        font-size: 0.8rem;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class EntryAboutComponent {
  readonly entry = input.required<DirectoryEntry>();

  /** The directory's words are Markdown, with links to what else is needed. */
  protected readonly text = computed(() => {
    const e = this.entry();
    return renderMarkdown(e.description || e.summary);
  });
  protected readonly links = computed(() => {
    const { links, page } = this.entry();
    const all = [
      { url: page, label: 'On claude.ai' },
      { url: links.publisher, label: 'Its website' },
      { url: links.documentation, label: 'Documentation' },
      { url: links.support, label: 'Support' },
      { url: links.privacy, label: 'Privacy policy' },
    ];
    const seen = new Set<string>();
    return all.filter((l): l is { url: string; label: string } => {
      if (!l.url || seen.has(l.url)) return false;
      seen.add(l.url);
      return true;
    });
  });
}
