import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/** A piece of a text: words, or a web address in it. */
export interface TextPiece {
  text: string;
  href?: string;
}

/** `text` with the web addresses in it told apart (`http`, `https`): each is
 * its own link's whole words, so that nobody presses one they have not read —
 * and one whose host only looks like another's is written as it is asked for.
 * What closes a sentence or a bracket after one is no part of it. */
export function linkedPieces(text: string): TextPiece[] {
  const out: TextPiece[] = [];
  let at = 0;
  for (const m of text.matchAll(/\bhttps?:\/\/[^\s<>"'“”‘’«»]+/gi)) {
    let url = m[0].replace(/[.,;:!?…]+$/, '');
    if (url.endsWith(')') && !url.includes('(')) url = url.slice(0, -1).replace(/[.,;:!?…]+$/, '');
    let [href, words] = ['', url];
    try {
      const u = new URL(url);
      if (/^https?:$/.test(u.protocol) && u.hostname && !u.username && !u.password) href = u.href;
      const host = /^https?:\/\/([^/?#\\]*)/i.exec(url)?.[1].toLowerCase();
      if (host !== u.host || url.includes('\\')) words = u.href;
    } catch {
      /* no address after all */
    }
    if (!href) continue;
    if (m.index > at) out.push({ text: text.slice(at, m.index) });
    out.push({ text: words, href });
    at = m.index + url.length;
  }
  if (at < text.length) out.push({ text: text.slice(at) });
  return out;
}

/**
 * A line somebody else wrote — a team's role, say — with the web addresses in
 * it as links that open in the browser. Text otherwise, never markup.
 */
@Component({
  selector: 'mc-linked-text',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `@for (p of pieces(); track $index) {
    @if (p.href) {
      <a [href]="p.href" target="_blank" rel="noopener noreferrer">{{ p.text }}</a>
    } @else {
      <span>{{ p.text }}</span>
    }
  }`,
  styles: [
    `
      :host {
        overflow-wrap: anywhere;
        white-space: pre-line;
      }
    `,
  ],
})
export class LinkedTextComponent {
  readonly text = input.required<string>();
  protected readonly pieces = computed(() => linkedPieces(this.text()));
}
