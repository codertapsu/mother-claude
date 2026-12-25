import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { ownedCaps } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { SessionDetail, SessionSummary } from '../../core/models';
import { SessionContext } from './session-context';
import { SessionSkillsComponent } from './session-skills.component';

const session = (over: Partial<SessionSummary> = {}): SessionDetail =>
  ({
    id: 's1',
    name: 'design',
    projectName: 'site',
    cwd: '/w/site',
    surface: 'mother-claude',
    owned: true,
    live: true,
    status: 'working',
    activity: { kind: 'thinking', label: 'Thinking' },
    usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
    messageCount: 2,
    agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
    queued: 0,
    pending: [],
    control: ownedCaps(),
    ...over,
  }) as SessionDetail;

const row = (name: string, loaded?: boolean) => ({
  name,
  command: loaded === undefined ? `/${name}` : `/session:${name}`,
  description: `What ${name} is for`,
  files: 1,
  bytes: 10,
  loaded,
});

const view = (over: Record<string, unknown> = {}) => ({
  own: { can: true, loading: null, skills: [], ...over },
  project: {
    place: { level: 'project', project: '/w/site' },
    project: '/w/site',
    name: 'site',
    skills: [row('deploy')],
  },
  everywhere: {
    place: { level: 'everywhere', account: 'default' },
    accountName: 'Default',
    skills: [row('notes')],
  },
});

describe('SessionSkillsComponent', () => {
  let backend: FakeBackend;
  let answer: unknown;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([]), SessionContext]);
    answer = view();
    backend.routes.set('/sessions/s1/skills', () => ({ status: 200, body: answer }));
  });
  afterEach(() => setActiveMock(null));

  const words = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const render = async (s: SessionDetail) => {
    const ctx = TestBed.inject(SessionContext);
    ctx.id.set(s.id);
    ctx.detail.set(s);
    const fixture = TestBed.createComponent(SessionSkillsComponent);
    const settle = async () => {
      for (let i = 0; i < 5; i++) {
        fixture.detectChanges();
        await flush();
      }
      fixture.detectChanges();
    };
    await settle();
    const el = fixture.nativeElement as HTMLElement;
    const button = (text: string, within: ParentNode = el) =>
      [...within.querySelectorAll('button')].find((b) => words(b).startsWith(text));
    return { ctx, el, settle, button };
  };

  it('shows what it has of its own and what it is given', async () => {
    const { el, button } = await render(session());
    expect(words(el)).toContain('None of its own yet.');
    const given = [...el.querySelectorAll('details')].map((d) => words(d.querySelector('summary')));
    expect(given).toEqual(['From its project site (1)', 'From everywhere (1)']);
    expect(button('Add a skill')).toBeUndefined();
  });

  it('says when the running session gets a new one, and reads again as its turn ends', async () => {
    asDesktop();
    answer = view({ loading: { state: 'afterTurn' }, skills: [row('draft', false)] });
    const { ctx, el, settle, button } = await render(session());
    expect(words(el.querySelector('[data-skill="draft"]'))).toContain('Not loaded yet');
    expect(words(el.querySelector('.loading'))).toBe('This session gets them when its turn ends.');
    expect(button('Load now')).toBeUndefined();

    answer = view({ loading: { state: 'loaded' }, skills: [row('draft', true)] });
    ctx.detail.set(session({ status: 'idle', activity: { kind: 'idle', label: 'Idle' } }));
    await settle();
    expect(words(el.querySelector('.loading'))).toBe('This session has them now.');
    expect(words(el.querySelector('[data-skill="draft"]'))).not.toContain('Not loaded yet');
  });

  it('loads one that waits for an answer when asked to', async () => {
    asDesktop();
    answer = view({ loading: { state: 'held' }, skills: [row('draft', false)] });
    backend.routes.set('/sessions/s1/skills/load', () => ({
      status: 200,
      body: view({ loading: { state: 'loaded' }, skills: [row('draft', true)] }),
    }));
    const { el, settle, button } = await render(session());
    button('Load now')!.click();
    await settle();
    expect(backend.bodyOf('POST /sessions/s1/skills/load')).toEqual({ force: true });
    expect(words(el.querySelector('.loading'))).toBe('This session has them now.');
  });

  it('offers this session first, else its project, and says why', async () => {
    asDesktop();
    const why = 'This session runs outside Mother Claude.';
    answer = view({ can: false, why });
    const { el, settle, button } = await render(session({ owned: false }));
    expect(words(el)).toContain(why);
    backend.routes.set('/skills/read', () => ({
      status: 200,
      body: { read: 'rd_1', skills: [{ index: 0, name: 'x', files: 1, bytes: 1 }], more: 0 },
    }));
    backend.routes.set('/skills/read/rd_1/0', () => ({
      status: 200,
      body: { name: 'x', command: '/x', text: 'Do it.', files: [], notes: [], rev: 'r' },
    }));
    button('Add a skill')!.click();
    await settle();
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    button('GitHub', sheet)!.click();
    await settle();
    const link = sheet.querySelector<HTMLInputElement>('input[name="link"]')!;
    link.value = 'a/b';
    link.dispatchEvent(new Event('input'));
    await settle();
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await settle();
    const radio = (v: string) => sheet.querySelector<HTMLInputElement>(`input[value="${v}"]`)!;
    expect(radio('session').disabled).toBe(true);
    expect(words(radio('session').closest('label'))).toContain(why);
    expect(radio('project').checked).toBe(true);
    expect(words(radio('project').closest('label'))).toContain('This project: site');
  });
});
