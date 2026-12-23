import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { ChatGptView } from '../../core/chatgpt';
import { ChatGptService } from '../../core/chatgpt.service';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { PermissionRule } from '../../core/permission-rules';
import { SessionTalkSettingComponent } from './session-talk-setting.component';

/** *Settings › Sessions working together*: the switch is this computer's
 * permission for talking to other sessions from every session; the ones
 * kept from cards are listed with *Remove*. */
describe('SessionTalkSettingComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<SessionTalkSettingComponent>;
  let rules: PermissionRule[];

  const rule = (id: string, over: Partial<PermissionRule>): PermissionRule => ({
    id,
    kind: 'sessions',
    patterns: [],
    scope: 'session',
    createdAt: 1,
    createdBy: 'Mac',
    uses: 0,
    ...over,
  });

  beforeEach(() => {
    backend = new FakeBackend();
    rules = [];
    backend.routes.set('/permissions', (method, body) => {
      if (method === 'POST') {
        const b = body as { ungated?: boolean };
        const made = rule('pr_0000000000e1', {
          scope: 'computer',
          ...(b.ungated ? { ungated: true } : {}),
        });
        rules = [made, ...rules];
        return { status: 201, body: made };
      }
      return { status: 200, body: { rules, paused: false } };
    });
    backend.routes.set('/permissions/pr_0000000000e1', (method, body) => {
      if (method === 'DELETE') {
        rules = rules.filter((r) => r.id !== 'pr_0000000000e1');
        return { status: 200, body: { rules, paused: false } };
      }
      rules = rules.map((r) => (r.id === 'pr_0000000000e1' ? { ...r, ...(body as object) } : r));
      return { status: 200, body: rules.find((r) => r.id === 'pr_0000000000e1') };
    });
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
    fixture = TestBed.createComponent(SessionTalkSettingComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const box = (el: HTMLElement, name: string) =>
    el.querySelector<HTMLInputElement>(`input[data-switch="${name}"]`)!;

  it('turns every session talking to the others on, then sessions without prompts too', async () => {
    asDesktop();
    const el = await render();
    expect(text(el)).toContain('Let sessions talk to each other without asking');
    expect(box(el, 'everywhere').checked).toBe(false);
    expect(box(el, 'ungated').disabled).toBe(true);

    box(el, 'everywhere').click();
    await settle();
    expect(backend.bodyOf('POST /permissions')).toEqual({ kind: 'sessions', scope: 'computer' });
    expect(box(el, 'everywhere').checked).toBe(true);
    expect(box(el, 'ungated').disabled).toBe(false);

    box(el, 'ungated').click();
    await settle();
    expect(backend.bodyOf('PATCH /permissions/pr_0000000000e1')).toEqual({ ungated: true });
    expect(box(el, 'ungated').checked).toBe(true);

    // Off: the permission goes.
    box(el, 'everywhere').click();
    await settle();
    expect(backend.calls).toContain('DELETE /permissions/pr_0000000000e1');
    expect(box(el, 'everywhere').checked).toBe(false);
  });

  it('has a word of its own for Claude and ChatGPT, once ChatGPT is used here', async () => {
    asDesktop();
    rules = [rule('pr_0000000000e1', { scope: 'computer', ungated: true })];
    let el = await render();
    expect(box(el, 'crossing')).toBeNull();
    fixture.destroy();

    TestBed.inject(ChatGptService).view.set({ enabled: true } as ChatGptView);
    el = await render();
    expect(box(el, 'crossing').checked).toBe(false);
    expect(text(el)).toContain('What Claude’s sessions say then goes to OpenAI');
    box(el, 'crossing').click();
    await settle();
    expect(backend.bodyOf('PATCH /permissions/pr_0000000000e1')).toEqual({ crossing: true });
    expect(box(el, 'crossing').checked).toBe(true);
    expect(box(el, 'ungated').checked).toBe(true);
    fixture.destroy();

    // Two that cards made: the one that reaches further stands for them, and
    // a permission that says so is shown even with ChatGPT off.
    TestBed.inject(ChatGptService).view.set({ enabled: false } as ChatGptView);
    rules = [
      rule('pr_0000000000e2', { scope: 'computer' }),
      rule('pr_0000000000e1', { scope: 'computer', crossing: true }),
      rule('pr_0000000000e3', { session: 's1', sessionName: 'launch', crossing: true }),
    ];
    el = await render();
    expect(box(el, 'crossing').checked).toBe(true);
    expect(text(el.querySelector('.other'))).toContain('Claude and ChatGPT');
  });

  it('stands for every permission of its kind, and says when two never add up', async () => {
    asDesktop();
    TestBed.inject(ChatGptService).view.set({ enabled: true } as ChatGptView);
    for (const id of ['pr_0000000000e2', 'pr_0000000000e3']) {
      backend.routes.set(`/permissions/${id}`, (method, body) => {
        rules =
          method === 'DELETE'
            ? rules.filter((r) => r.id !== id)
            : rules.map((r) => (r.id === id ? { ...r, ...(body as object) } : r));
        return { status: 200, body: rules.find((r) => r.id === id) ?? { rules, paused: false } };
      });
    }
    // Two that cards made: each allows what it says, neither both at once.
    const two = () => [
      rule('pr_0000000000e2', { scope: 'computer', ungated: true }),
      rule('pr_0000000000e3', { scope: 'computer', crossing: true, createdAt: 2 }),
    ];
    rules = two();
    let el = await render();
    const on = () => ['ungated', 'crossing'].map((n) => box(el, n).checked);
    expect(on()).toEqual([true, true]);
    expect(text(el)).toContain('still asks when the other one runs without permission prompts');
    box(el, 'crossing').click();
    await settle();
    expect(on()).toEqual([true, false]);
    expect(rules).toHaveLength(1);
    expect(text(el)).not.toContain('still asks when the other one');
    fixture.destroy();

    rules = two();
    el = await render();
    [...el.querySelectorAll('button')].find((b) => text(b) === 'Allow that too')!.click();
    await settle();
    expect(on()).toEqual([true, true]);
    expect(rules).toHaveLength(1);
    expect(rules[0]).toMatchObject({ ungated: true, crossing: true });
  });

  it('lists the ones kept from cards, and a phone may only take away', async () => {
    rules = [
      rule('pr_0000000000e1', { scope: 'computer' }),
      rule('pr_0000000000e2', {
        session: 's1',
        sessionName: 'docs',
        patterns: ['s2'],
        patternKind: 'session',
        withName: 'video',
        ungated: true,
        uses: 3,
      }),
      rule('pr_0000000000e3', { scope: 'project', project: '/p/shop', projectName: 'shop' }),
      rule('pr_0000000000e4', { kind: 'tool', tool: 'Bash' }),
    ];
    const el = await render();
    const rows = [...el.querySelectorAll('.other')].map((r) => text(r));
    expect(rows.length).toBe(2);
    expect(rows[0]).toContain('From the session docs · Talking with “video”, both ways');
    expect(rows[0]).toContain('Also sessions without permission prompts');
    expect(rows[0]).toContain('Used 3 times');
    expect(rows[1]).toContain('From shop · Talking to other sessions');
    // A phone without the dangerous right: on stays on, off is allowed;
    // more can't be added.
    expect(box(el, 'everywhere').checked).toBe(true);
    expect(box(el, 'everywhere').disabled).toBe(false);
    expect(box(el, 'ungated').disabled).toBe(true);
    expect(text(el)).toContain('Turning these on is for the');
  });
});
