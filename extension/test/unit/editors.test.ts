import assert from 'node:assert/strict';
import { afterEach, describe, it } from 'node:test';
import { uploadThrough } from '../../src/content/actions.ts';
import { editingHost, editorText, sameText } from '../../src/content/editors.ts';
import { page, type TestPage } from './dom.ts';

let open: TestPage[] = [];
function load(html: string): Document {
  const p = page(html);
  open.push(p);
  return p.document;
}
afterEach(async () => {
  await Promise.all(open.map((p) => p.close()));
  open = [];
});

function get(doc: Document, selector: string): Element {
  const el = doc.querySelector(selector);
  assert.ok(el, selector);
  return el;
}

/** The text of an editor with this inside. */
function held(inside: string, style = 'white-space: pre-wrap'): string {
  const doc = load(`<div id="e" contenteditable="true" style="${style}">${inside}</div>`);
  return editorText(get(doc, '#e'));
}

describe('what a rich editor holds', () => {
  it('has a line for each block and each break, blank ones too', () => {
    assert.equal(held('<p>One</p><p><br></p><p>Two <b>bold</b></p>'), 'One\n\nTwo bold');
    assert.equal(held('One<br>Two<br><br>Four<br>'), 'One\nTwo\n\nFour');
    // A break at a block's end only holds its line open.
    assert.equal(
      held('<div>One<br></div><div><span><br></span></div><div>Two</div>'),
      'One\n\nTwo',
    );
    assert.equal(held('<ul><li>a</li><li>b</li></ul>after'), 'a\nb\nafter');
    assert.equal(held(''), '');
    assert.equal(held('<p><br></p>'), '');
  });

  it('keeps new lines only where the page shows them', () => {
    assert.equal(held('One\nTwo'), 'One\nTwo');
    assert.equal(held('One\n   Two', 'white-space: normal'), 'One Two');
  });

  it('reads an emoji drawn as a picture, and neither placeholders nor fillers', () => {
    assert.equal(held('<p>Hi <img alt="🎨" src="x.png">\u200b\ufeff!</p>'), 'Hi 🎨!');
    assert.equal(held('<span data-slate-placeholder="true">Write something</span><p>a</p>'), 'a');
    assert.equal(
      held('<p>a<span aria-hidden="true">x</span><i style="display:none">y</i></p>'),
      'a',
    );
  });

  it('compares words and lines, not how many blank ones there are', () => {
    assert.ok(sameText('a  b\n\n\nc\u200b', 'a\u00a0b\r\nc\n'));
    assert.ok(!sameText('a b c', 'a b\nc'));
    assert.ok(!sameText('Colour', 'Color'));
  });

  it('is found from anything in it', () => {
    const doc = load('<section><div id="e" contenteditable="true"><p><b>x</b></p></div></section>');
    assert.equal(editingHost(get(doc, 'b')), get(doc, '#e'));
    assert.equal(editingHost(get(doc, 'section')), null);
  });
});

describe('how files get into a page', () => {
  it('goes into a file input, through a button that opens the dialog, or is dropped', () => {
    const doc = load(`
      <label id="l"><input type="file" id="f">Attach</label>
      <button id="b">Add photo</button>
      <div id="r" role="button">Add video</div>
      <div id="m" role="menuitem">From this computer</div>
      <div id="z">Drop files here</div>
      <button id="own"><input type="file"></button>`);
    const through = (id: string): string => uploadThrough(get(doc, `#${id}`));
    assert.deepEqual(['l', 'f', 'own'].map(through), ['input', 'input', 'input']);
    assert.deepEqual(['b', 'r', 'm'].map(through), ['chooser', 'chooser', 'chooser']);
    assert.equal(through('z'), 'drop');
  });
});
