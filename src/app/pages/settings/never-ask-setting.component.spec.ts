import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { PermissionRule } from '../../core/permission-rules';
import { NeverAskSettingComponent } from './never-ask-setting.component';

/** *Settings › Bypass permissions*: the switch is this computer's permission
 * never to ask sessions that run so; the ones chosen on a card are listed. */
describe('NeverAskSettingComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<NeverAskSettingComponent>;
  let rules: PermissionRule[];

  const rule = (id: string, over: Partial<PermissionRule>): PermissionRule => ({
    id,
    kind: 'unasked',
    patterns: [],
    scope: 'computer',
    createdAt: 1,
    createdBy: 'Mac',
    uses: 0,
    ...over,
  });

  beforeEach(() => {
    backend = new FakeBackend();
    rules = [];
    const view = () => ({ status: 200, body: { rules, paused: false } });
    backend.routes.set('/permissions', (method) => {
      if (method !== 'POST') return view();
      const made = rule('pr_0000000000f1', {});
      rules = [made, ...rules];
      return { status: 201, body: made };
    });
    for (const id of ['pr_0000000000f1', 'pr_0000000000f3']) {
      backend.routes.set(`/permissions/${id}`, () => {
        rules = rules.filter((r) => r.id !== id);
        return view();
      });
    }
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    fixture = TestBed.createComponent(NeverAskSettingComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const box = (el: HTMLElement) =>
    el.querySelector<HTMLInputElement>('input[data-switch="never-ask"]')!;

  it('is off at first, says what it risks, and is a permission once turned on', async () => {
    asDesktop();
    const el = await render();
    expect(box(el).checked).toBe(false);
    expect(text(el)).toContain('Never ask sessions in Bypass permissions');
    expect(text(el)).toContain('These questions are Claude Code’s last safety check');
    expect(text(el)).toContain('what touches Mother Claude’s own data');

    box(el).click();
    await settle();
    expect(backend.bodyOf('POST /permissions')).toEqual({ kind: 'unasked', scope: 'computer' });
    expect(box(el).checked).toBe(true);

    box(el).click();
    await settle();
    expect(backend.calls).toContain('DELETE /permissions/pr_0000000000f1');
    expect(box(el).checked).toBe(false);
  });

  it('is only turned on with the dangerous right, and turned off by anyone', async () => {
    let el = await render();
    expect(box(el).disabled).toBe(true);
    expect(text(el)).toContain('or a device allowed to take dangerous actions');
    fixture.destroy();
    rules = [rule('pr_0000000000f1', {})];
    el = await render();
    expect(box(el).checked).toBe(true);
    expect(box(el).disabled).toBe(false);
    box(el).click();
    await settle();
    expect(rules).toEqual([]);
  });

  it('lists the projects and sessions chosen on a card, each to take back', async () => {
    rules = [
      rule('pr_0000000000f2', { scope: 'session', session: 's1', sessionName: 'release' }),
      rule('pr_0000000000f3', { scope: 'project', project: '/w/shop', projectName: 'shop' }),
      rule('pr_0000000000f4', { kind: 'tool', tool: 'Bash' }),
    ];
    const el = await render();
    expect(box(el).checked).toBe(false);
    const rows = () => [...el.querySelectorAll('.other')].map((r) => text(r));
    expect(rows()).toEqual(['In shop (every session) Remove', 'In the session release Remove']);
    el.querySelector<HTMLButtonElement>('.other button')!.click();
    await settle();
    expect(rows()).toEqual(['In the session release Remove']);
  });
});
