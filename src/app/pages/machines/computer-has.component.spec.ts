import { ComponentFixture, TestBed } from '@angular/core/testing';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { mockResources } from '../../core/mock/mock-resources';
import { AllResources, Held } from '../../core/resources';
import { ComputerHasComponent } from './computer-has.component';
import { PEER_ID, SELF_ID, peer } from './machines.testing';

/** What a computer has, on the Computers page. */
describe('ComputerHasComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ComputerHasComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    asDesktop();
  });

  afterEach(() => fixture?.destroy());

  const text = (el: Element | null) => (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const render = async (v: AllResources, machine?: string) => {
    backend.routes.set('/machines/resources', () => ({ status: 200, body: v }));
    fixture = TestBed.createComponent(ComputerHasComponent);
    fixture.componentRef.setInput('machine', machine);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const both = (over = {}) =>
    mockResources({ id: SELF_ID, name: 'MacBook', os: 'macos' }, [
      peer({ capabilities: ['resources'], ...over }),
    ]);

  it('shows the room of this computer, and what is on it', async () => {
    const el = await render(both());
    expect(text(el.querySelector('.room'))).toBe(
      '7.4 GB of 24 GB memory free · 12 processors, 38 % busy · 80 GB disk free',
    );
    const rows = [...el.querySelectorAll('dd')].map((d) => text(d));
    expect(rows[0]).toBe('5 open, 2 working · room for 9 more of a team');
    expect(rows[1]).toBe('ready · Plus · 5 hours 7 %, week 5 %');
    expect(rows[2]).toBe('5 hours 42 %, week 10 %');
    const off = el.querySelector('.programs .off');
    expect(text(off)).toBe('Docker 29.10.2 (its engine is off)');
  });

  it('says of a computer that is off what it said last, and when', async () => {
    const el = await render(both({ online: false }), PEER_ID);
    expect(text(el.querySelector('.room'))).toContain('41 GB of 64 GB memory free');
    expect(text(el.querySelector('.room .muted'))).toMatch(/^· as of /);
    expect(text(el.querySelectorAll('dd')[1])).toBe('not installed');
  });

  it('shows what one session uses alone, and lets you free it here', async () => {
    const until = new Date().setHours(23, 59, 0, 0);
    const all = both();
    const its = { name: 'test server', by: 'shop/tester', on: 'PC', note: 'recording', until };
    const held: Held[] = [its];
    all.here.has = { ...all.here.has!, held };
    let el = await render(all);
    const row = () => el.querySelector('.held li');
    expect(text(row())).toMatch(
      /^test server shop\/tester on PC, until .*59.*: recording Free it$/,
    );
    backend.routes.set('/machines/holds/free', () => ({ status: 200, body: { freed: true } }));
    const none = both();
    backend.routes.set('/machines/resources', () => ({ status: 200, body: none }));
    row()!.querySelector('button')!.click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf('POST /machines/holds/free')).toEqual({ name: 'test server', until });
    expect(row()).toBeNull();
    // Past its time a run still uses it, as that computer says.
    held[0].past = true;
    backend.routes.set('/machines/resources', () => ({ status: 200, body: all }));
    fixture.destroy();
    el = await render(all);
    expect(text(row())).toMatch(
      /^test server shop\/tester on PC, until its command ends: recording /,
    );
    // On another computer that one's user frees it.
    fixture.destroy();
    el = await render(both(), PEER_ID);
    expect(text(row())).toMatch(/^test server storefront\/scout, until /);
    expect(row()!.querySelector('button')).toBeNull();
  });

  it('says until when the ChatGPT plan is used up', async () => {
    const all = both();
    const has = all.here.has!;
    const usedUpUntil = new Date().setHours(23, 59, 0, 0);
    all.here.has = { ...has, chatgpt: { state: 'ready', usedUp: true, usedUpUntil } };
    const el = await render(all);
    expect(text(el.querySelectorAll('dd')[1])).toMatch(/^ready · used up until .*59/);
  });

  it('shows nothing of a computer that never said it', async () => {
    const el = await render(both({ capabilities: [] }), PEER_ID);
    expect(text(el)).toBe('');
  });
});
