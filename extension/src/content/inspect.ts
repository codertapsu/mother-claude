// What an action would land on, what has the focus, and what the page's
// editors hold (docs/BROWSER-PROTOCOL.md, `inspect`, 0.1.7). The desktop asks
// before it lets a session press something that speaks in the user's name: a
// name in a snapshot may be old by then, an element without one tells
// nothing, and a selector even less.

import { accessibleName } from './accname.ts';
import { centerOf, defaultButton, hitTest } from './actions.ts';
import {
  collapse,
  containsDeep,
  deepActiveElement,
  deepQueryAll,
  isHtml,
  isRendered,
  isTextArea,
  isTextEntry,
  parentElementOrHost,
  styleOf,
  tag,
  truncate,
  windowOf,
} from './dom.ts';
import { editingHost, editorText } from './editors.ts';
import { isSecretField } from './redact.ts';
import { roleOf } from './roles.ts';

/** An element as the desktop judges it. */
export interface What {
  role: string;
  name: string;
  /** It takes typed text. */
  editable?: boolean;
  /** … on several lines: *Enter* begins a new one. */
  lines?: boolean;
  /** On one line: the button of its form that *Enter* presses. */
  submits?: What;
  /** A press sets it off, whatever its role says. */
  press?: boolean;
}

/** A field with a text in it. */
export interface Written {
  text: string;
  name?: string;
  focused?: boolean;
  /** Of one line: a title, a link, a name. */
  one?: boolean;
}

export interface Inspected {
  on?: What & { within?: What[] };
  focus?: What;
  editors: Written[];
  /** The page's own language, as it says. */
  lang: string;
}

const NAME_MAX = 200;
const EDITORS_MAX = 50;

/** Roles a click sets off. */
const PRESSED = new Set([
  'button',
  'link',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'option',
  'tab',
  'checkbox',
  'radio',
  'switch',
  'treeitem',
]);

/** The page shows the hand over it. */
function hand(el: Element): boolean {
  return styleOf(el)?.cursor === 'pointer';
}

function what(el: Element): What {
  const role = roleOf(el) ?? tag(el);
  // One without a name is told by its text ("Publish" in a bare div).
  const name = accessibleName(el) || collapse(el.textContent ?? '').trim();
  const lines = !!editingHost(el) || isTextArea(el);
  const button = !lines && isTextEntry(el) ? defaultButton(el) : null;
  return {
    role,
    name: truncate(name, NAME_MAX),
    ...(lines || isTextEntry(el) ? { editable: true } : {}),
    ...(lines ? { lines: true } : {}),
    ...(button ? { submits: what(button) } : {}),
    ...(pressed(el) ? { press: true } : {}),
  };
}

function pressed(el: Element): boolean {
  if (PRESSED.has(roleOf(el) ?? '')) return true;
  const t = tag(el);
  if (t === 'button' || t === 'summary' || el.hasAttribute('onclick')) return true;
  // A bare element a page made clickable: the top of the part with the hand.
  const up = parentElementOrHost(el);
  return hand(el) && !(up && hand(up));
}

/** The element a click on `el` reaches: with the real mouse, what is there on the page. */
function landing(el: Element, trusted: boolean): Element {
  if (!trusted || !el.ownerDocument) return el;
  const hit = hitTest(el.ownerDocument, centerOf(el));
  return hit && containsDeep(el, hit) ? hit : el;
}

/** The fields a person sees: text areas, rich editors and fields of one line,
 * but for searches; secrets left out. */
function editors(doc: Document): Element[] {
  const out: Element[] = [];
  for (const el of deepQueryAll(doc, 'textarea, input, [contenteditable]', 500)) {
    if (out.length >= EDITORS_MAX) break;
    const host = isTextEntry(el) ? el : isHtml(el) ? editingHost(el) : null;
    if (!host || out.includes(host) || isSecretField(host)) continue;
    // One line without a text says nothing.
    if (isTextEntry(host) && !isTextArea(host)) {
      if (!host.value.trim() || roleOf(host) === 'searchbox') continue;
    }
    if (host.getAttribute('aria-hidden') === 'true' || !isRendered(host)) continue;
    const box = host.getBoundingClientRect();
    const laidOut = !!windowOf(host) && (box.width > 1 || box.height > 1);
    if (laidOut) out.push(host);
  }
  return out;
}

export function inspect(doc: Document, el: Element | null, trusted: boolean): Inspected {
  const active = deepActiveElement(doc);
  const focus = active && active !== active.ownerDocument.body ? active : null;
  let on: Inspected['on'];
  if (el) {
    const within: What[] = [];
    for (let e: Element | null = landing(el, trusted); e; e = parentElementOrHost(e)) {
      if (e !== el && pressed(e) && within.length < 8) within.push(what(e));
    }
    on = { ...what(el), ...(within.length ? { within } : {}) };
  }
  return {
    ...(on ? { on } : {}),
    ...(focus ? { focus: what(focus) } : {}),
    editors: editors(doc).map((e) => {
      const name = accessibleName(e);
      return {
        text: isTextEntry(e) ? e.value : editorText(e),
        ...(name ? { name: truncate(name, NAME_MAX) } : {}),
        ...(focus && containsDeep(e, focus) ? { focused: true } : {}),
        ...(isTextEntry(e) && !isTextArea(e) ? { one: true } : {}),
      };
    }),
    lang: doc.documentElement.lang.trim(),
  };
}
