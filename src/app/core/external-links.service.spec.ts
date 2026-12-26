import { TestBed } from '@angular/core/testing';

import { ExternalLinksService } from './external-links.service';

interface Internals {
  __TAURI_INTERNALS__?: { invoke: (cmd: string, args: unknown) => Promise<unknown> };
}

describe('ExternalLinksService', () => {
  const w = window as unknown as Internals;
  let asked: [string, unknown][];
  let box: HTMLElement;

  beforeEach(() => {
    asked = [];
    box = document.createElement('div');
    document.body.append(box);
    box.innerHTML = `
      <a id="page" href="https://example.com/a?b=1" target="_blank"><span>A page</span></a>
      <a id="here" href="#/plugins">Plugins</a>
      <a id="mail" href="mailto:me@example.com" target="_blank">Mail</a>`;
    // What nobody took is not followed in a test either.
    box.addEventListener('click', (e) => {
      if (!e.defaultPrevented) followed.push((e.target as Element).id);
      e.preventDefault();
    });
    followed = [];
  });
  let followed: string[];
  afterEach(() => {
    delete w.__TAURI_INTERNALS__;
    box.remove();
  });
  const click = (selector: string) => (box.querySelector(selector) as HTMLElement).click();

  it('leaves links alone in a browser', () => {
    TestBed.inject(ExternalLinksService).start();
    click('#page');
    expect(followed).toEqual(['page']);
  });

  it('opens a page of its own in the person’s browser from the desktop app', async () => {
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd, args) => {
        asked.push([cmd, args]);
        return null;
      },
    };
    TestBed.inject(ExternalLinksService).start();
    click('#page span');
    await vi.waitFor(() =>
      expect(asked).toEqual([['open_link', { url: 'https://example.com/a?b=1' }]]),
    );
    click('#here');
    click('#mail');
    expect(followed).toEqual(['here', 'mail']);
    expect(asked.length).toBe(1);
  });
});
