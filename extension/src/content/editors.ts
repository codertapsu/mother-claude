// Text in rich editors (contenteditable): what one holds, and writing into
// it (0.1.7). Lexical (Facebook's), Draft.js, ProseMirror and their like keep
// the text themselves and redraw after the event. So they need a moment
// between two keys, learn where the caret is only from `selectionchange`, and
// take a text of several lines well only when it is pasted. What an editor
// makes of a text is its own business: the answer says when it holds
// something else.

import {
  containsDeep,
  deepActiveElement,
  isBlock,
  isElement,
  isHtml,
  isText,
  parentElementOrHost,
  renderedChildren,
  styleOf,
  tag,
  windowOf,
} from './dom.ts';

/** The longest text told of an editor. */
const TEXT_LIMIT = 100_000;
/** How long an editor may take to draw what it was given. */
const DRAW_MS = 1500;
/** No change for this long: it is done. */
const STILL_MS = 150;

/** The top of the editable region `el` is in. */
export function editingHost(el: Element): HTMLElement | null {
  if (!isHtml(el) || !el.isContentEditable) return null;
  let host: HTMLElement = el;
  for (;;) {
    const parent = parentElementOrHost(host);
    if (!parent || !isHtml(parent) || !parent.isContentEditable) return host;
    host = parent;
  }
}

/** Invisible characters editors put in for the caret. */
const FILLER = /[\u200b\ufeff]/g;

function keepsLines(el: Element | null): boolean {
  return !el || /pre|break-spaces/.test(styleOf(el)?.whiteSpace ?? '');
}

/** Nothing after it in its block: a `<br>` there only holds the line open. */
function endsBlock(br: Element, host: Element): boolean {
  for (let n: Element = br; ;) {
    for (let next = n.nextSibling; next; next = next.nextSibling) {
      if ((next.textContent ?? '').replace(FILLER, '')) return false;
      if (isElement(next) && (next.matches('br, img') || next.querySelector('br, img')))
        return false;
    }
    const parent = n.parentElement;
    if (!parent || parent === host || isBlock(parent)) return true;
    n = parent;
  }
}

/**
 * The text an editor holds, a line for each of its lines; an emoji drawn as a
 * picture counts as what its `alt` says, a placeholder as nothing.
 */
export function editorText(host: Element): string {
  const lines: string[] = [];
  let line: string | null = null;
  let size = 0;
  const add = (text: string): void => {
    line = (line ?? '') + text;
    size += text.length;
  };
  const end = (): void => {
    if (line !== null) lines.push(line);
    line = null;
  };
  const walk = (node: Node): void => {
    if (size > TEXT_LIMIT) return;
    if (isText(node)) {
      const text = node.data.replace(FILLER, '');
      if (!text) return;
      if (!keepsLines(node.parentElement)) return add(text.replace(/\s+/g, ' '));
      text.split('\n').forEach((part, i) => {
        if (i > 0) {
          end();
          line = '';
        }
        add(part);
      });
      return;
    }
    if (!isElement(node)) return;
    if (node.getAttribute('aria-hidden') === 'true') return;
    if (node.hasAttribute('data-slate-placeholder')) return;
    if (styleOf(node)?.display === 'none') return;
    const t = tag(node);
    if (t === 'img') return add(node.getAttribute('alt') ?? '');
    if (t === 'br') {
      add('');
      if (endsBlock(node, host)) return;
      end();
      line = '';
      return;
    }
    const block = isBlock(node);
    if (block) end();
    for (const child of renderedChildren(node)) walk(child);
    if (block) end();
  };
  walk(host);
  end();
  return lines
    .join('\n')
    .slice(0, TEXT_LIMIT)
    .replace(/\u00a0/g, ' ');
}

function plain(s: string): string {
  return s
    .replace(FILLER, '')
    .split(/\r\n|\r|\n/)
    .map((l) => l.replace(/[\s\u00a0]+/g, ' ').trim())
    .filter(Boolean)
    .join('\n');
}

/** The same words on the same lines: how many blank lines an editor keeps is up to it. */
export function sameText(a: string, b: string): boolean {
  return plain(a) === plain(b);
}

/** `part` is somewhere in `all`. */
export function hasText(all: string, part: string): boolean {
  return plain(all).includes(plain(part));
}

/**
 * Where typed text goes is still `host`: a page may move the focus (a menu, a
 * dialog), and the rest would go there.
 */
export function hasFocus(host: Element): boolean {
  const at = deepActiveElement(host.ownerDocument);
  if (!at) return false;
  return containsDeep(host, at) || (at !== at.ownerDocument.body && containsDeep(at, host));
}

/**
 * Let the page's own work run: a task, after its microtasks. Not a timer: a
 * tab in the background gets one a second.
 */
export function yieldToPage(): Promise<void> {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = () => {
      channel.port1.close();
      resolve();
    };
    channel.port2.postMessage(null);
  });
}

/**
 * An editor may take a paste a moment later, in a box of its own that has the
 * focus until then (Quill 1): until it is back, at most a tenth of a second.
 */
export async function focusBack(host: Element): Promise<void> {
  for (let i = 0; i < 7 && !hasFocus(host); i++) await new Promise((r) => setTimeout(r, 15));
}

/** Put the caret at the end of `part`, or select all of it, and let the editor hear of it. */
export async function placeCaret(part: HTMLElement, all: boolean): Promise<void> {
  const doc = part.ownerDocument;
  const sel = windowOf(part)?.getSelection();
  if (!sel) return;
  const range = doc.createRange();
  range.selectNodeContents(part);
  if (!all) range.collapse(false);
  const now = sel.rangeCount ? sel.getRangeAt(0) : null;
  const same =
    !!now &&
    now.startContainer === range.startContainer &&
    now.startOffset === range.startOffset &&
    now.endContainer === range.endContainer &&
    now.endOffset === range.endOffset;
  if (!same) {
    const heard = new Promise<void>((resolve) => {
      doc.addEventListener('selectionchange', () => resolve(), { once: true });
      setTimeout(resolve, 60);
    });
    sel.removeAllRanges();
    sel.addRange(range);
    await heard;
  }
  await yieldToPage();
}

/** Paste a text, as a person would; false when the page did nothing with it. */
export function pasteInto(host: HTMLElement, text: string): boolean {
  const w = windowOf(host);
  if (!w || typeof w.ClipboardEvent !== 'function' || typeof w.DataTransfer !== 'function')
    return false;
  const clipboardData = new w.DataTransfer();
  clipboardData.setData('text/plain', text);
  const event = new w.ClipboardEvent('paste', {
    bubbles: true,
    cancelable: true,
    composed: true,
    clipboardData,
  });
  return !host.dispatchEvent(event);
}

/**
 * Wait until an editor holds `want`, or stopped changing; what it holds then.
 * `patient`: it took something over and has yet to begin drawing it.
 */
export async function drawn(host: Element, want: string, patient = false): Promise<string> {
  const start = Date.now();
  let text = editorText(host);
  let changed = patient ? Infinity : start;
  while (!sameText(text, want)) {
    const now = Date.now();
    if (now - start > DRAW_MS || now - changed > STILL_MS) break;
    await new Promise((r) => setTimeout(r, 15));
    const next = editorText(host);
    if (next !== text) {
      text = next;
      changed = Date.now();
    }
  }
  return text;
}
