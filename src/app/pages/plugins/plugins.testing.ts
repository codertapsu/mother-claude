// The Plugins page against the demo's own server (`mock-plugins.ts`): every
// step of its windows as it is there, for their specs.
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import {
  FakeBackend,
  Route,
  asDesktop,
  flush,
  serveAccounts,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { MockPlugins } from '../../core/mock/mock-plugins';
import { AccountsView } from '../../core/models';
import { PluginsComponent } from './plugins.component';

/** What an element says, its spaces as one. */
export const words = (el: Element | null | undefined): string =>
  (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

export const button = (el: ParentNode | null, text: string): HTMLButtonElement | undefined =>
  [...(el?.querySelectorAll('button') ?? [])].find((b) => words(b).startsWith(text));

/** The projects Claude Code knows here. */
export const SITE = '/Users/me/dev/site';
export const PROJECTS = { projects: [{ path: SITE, name: 'site' }] };

/** The page on the desktop. `routes` are answered before the demo's server. */
export async function openPlugins(
  over: { accounts?: AccountsView; routes?: Record<string, Route> } = {},
) {
  const backend = new FakeBackend();
  useFakeServer(backend, [provideRouter([])]);
  asDesktop();
  if (over.accounts) serveAccounts(backend, over.accounts);
  backend.routes.set('/projects', () => ({ status: 200, body: PROJECTS }));
  for (const [path, route] of Object.entries(over.routes ?? {})) backend.routes.set(path, route);
  const mock = new MockPlugins(true, Date.now());
  backend.fallback = async (method, path, body, url) => {
    const r = mock.route(path, method, body, url.searchParams);
    return r && { status: r.status, body: await r.json() };
  };

  const fixture = TestBed.createComponent(PluginsComponent);
  const el = fixture.nativeElement as HTMLElement;
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  fixture.detectChanges();
  await settle();

  /** Search for `q`, which one thing has to match. */
  const find = async (q: string): Promise<HTMLElement> => {
    const input = el.querySelector('input.search') as HTMLInputElement;
    input.value = q;
    input.dispatchEvent(new Event('input'));
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(el.querySelectorAll('.offer').length).toBe(1);
      expect(words(el.querySelector('.offer')).toLowerCase()).toContain(q);
    });
    return el.querySelector('.offer') as HTMLElement;
  };
  const press = async (where: ParentNode, text: string) => {
    const b = button(where, text);
    if (!b) throw new Error(`no button ${text} in: ${words(where as Element)}`);
    b.click();
    await settle();
  };
  const type = (field: Element | null, value: string) => {
    (field as HTMLInputElement).value = value;
    field!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
  };
  const pick = async (field: Element | null, value: string) => {
    (field as HTMLSelectElement).value = value;
    field!.dispatchEvent(new Event('change'));
    await settle();
  };
  return {
    backend,
    fixture,
    el,
    settle,
    /** The window that is open. */
    dialog: () => document.querySelector('dialog[open]') as HTMLElement,
    find,
    /** Search for it and open the window that adds it. */
    add: async (q: string) => press(await find(q), 'Add…'),
    press,
    type,
    pick,
  };
}
