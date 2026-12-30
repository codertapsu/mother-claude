// What Mother Claude runs in a page it reads out of sight (`page_read`,
// src-tauri/src/pages): the browser extension's own reader, so that a page reads
// the same either way. It is bundled into src-tauri/assets/page-reader.js:
//
//   npm run page-reader:build

import { deepQueryAll } from '../../extension/src/content/dom.ts';
import { read, visibleText } from '../../extension/src/content/read.ts';

/** What a page says, as the app reads it (`pages::read::Said`). */
export interface Said {
  title: string;
  url: string;
  /** What its server answered (0: that is not known), and what that is. */
  status: number;
  kind: string;
  content: string;
  /** There is no text to be seen (its title is told all the same). */
  blank?: true;
  /** Nothing on the page matches the selector. */
  missing?: true;
  /** It is no selector. */
  invalid?: true;
  /** Where that is on the page, in CSS pixels. */
  box: { x: number; y: number; width: number; height: number };
}

/** The longest text handed over. */
const MAX = 2_000_000;
/** What is shorter is no main content where the page shows much more. */
const LITTLE = 400;

/** Code (from backticks to as many of them), or a picture and its address, which
 * may hold brackets of its own. */
const CODE_OR_PICTURE =
  /(?<!`)(`+)(?!`)[\s\S]*?(?<!`)\1(?!`)|(!\[[^\n]*?\])\((?:[^\s()]|\([^\s()]*\))*\)/g;

/** A picture is named by what it shows: the addresses of all of them would be
 * most of many a page. (What code says of one stays.) */
export function withoutPictureAddresses(markdown: string): string {
  return markdown.replace(CODE_OR_PICTURE, (all, _code, picture?: string) => picture ?? all);
}

/** The page's main content as Markdown, or that of the first element that
 * matches `selector`. */
export function page(selector: string | null): Said {
  const all = document.documentElement;
  const [came] = performance.getEntriesByType('navigation') as PerformanceNavigationTiming[];
  const said: Said = {
    title: document.title,
    url: location.href,
    status: came?.responseStatus ?? 0,
    kind: document.contentType,
    content: '',
    box: { x: 0, y: 0, width: all.scrollWidth, height: all.scrollHeight },
  };
  if (selector !== null) {
    let part: Element | undefined;
    try {
      part = deepQueryAll(document, selector, 1)[0];
    } catch {
      return { ...said, invalid: true };
    }
    if (!part) return { ...said, missing: true };
    const at = part.getBoundingClientRect();
    said.box = { x: at.x + scrollX, y: at.y + scrollY, width: at.width, height: at.height };
  }
  const what = { mode: 'markdown', maxChars: MAX } as const;
  const found = read(document, selector === null ? what : { ...what, selector });
  said.content = withoutPictureAddresses(found.content);
  let text = said.content;
  if (selector === null && said.content.length < LITTLE) {
    // No article to be found: a page made of parts, or of a form.
    text = document.body ? visibleText(document.body) : '';
    if (text.length > said.content.length * 2) said.content = text.slice(0, MAX);
  }
  if (!text.trim()) said.blank = true;
  return said;
}

/** Down the page and back: what waits for being seen is loaded then. */
export async function wake(): Promise<void> {
  // It is told so once the page was drawn there (one that is not drawn has a while).
  const pause = () =>
    new Promise((done) => {
      setTimeout(done, 250);
      requestAnimationFrame(() => setTimeout(done, 40));
    });
  for (let y = 0, n = 0; n < 12 && y < document.documentElement.scrollHeight; n++) {
    scrollTo(0, y);
    y += Math.max(400, innerHeight);
    await pause();
  }
  scrollTo(0, 0);
}
