import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { MockSkills } from '../../core/mock/mock-skills';
import { NoticeService } from '../../core/notice.service';
import { SkillsComponent } from './skills.component';

const SITE = '/Users/me/dev/site';

describe('SkillsComponent', () => {
  let backend: FakeBackend;
  let mock: MockSkills;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    mock = new MockSkills(
      true,
      Date.now(),
      {
        changed: () => undefined,
        session: (id) =>
          id === 's1'
            ? {
                name: 'checkout',
                projectName: 'site',
                cwd: SITE,
                live: true,
                owned: true,
                busy: true,
              }
            : undefined,
      },
      { project: SITE, session: 's1' },
    );
    for (const path of [
      '/skills',
      '/skills/skill',
      '/skills/file',
      '/skills/read',
      '/skills/read/rd_1/0',
      '/skills/read/rd_1/1',
      '/skills/read/rd_1/1/file',
      '/skills/read/rd_2/0',
      '/skills/move',
      '/skills/remove',
      '/skills/undo',
    ]) {
      backend.routes.set(path, async (method, body, url) => {
        const r = mock.route(path, method, body, url!.searchParams);
        return r ? { status: r.status, body: await r.json() } : { status: 404, body: {} };
      });
    }
    backend.routes.set('/projects', () => ({
      status: 200,
      body: { projects: [{ path: SITE, name: 'site' }] },
    }));
    backend.routes.set('/sessions', () => ({
      status: 200,
      body: {
        sessions: [
          { id: 's1', name: 'checkout', projectName: 'site', owned: true, live: true },
          { id: 's2', name: 'in a terminal', projectName: 'site', owned: false, live: true },
          { id: 's3', name: 'talk', projectName: 'site', assistant: 'chatgpt', live: false },
        ],
      },
    }));
    backend.routes.set('/accounts', () => ({ status: 200, body: { accounts: [] } }));
  });
  afterEach(() => setActiveMock(null));

  const words = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async (fixture: { detectChanges(): void }) => {
    for (let i = 0; i < 6; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    const fixture = TestBed.createComponent(SkillsComponent);
    fixture.detectChanges();
    await settle(fixture);
    const el = fixture.nativeElement as HTMLElement;
    const button = (text: string, within: ParentNode = el) =>
      [...within.querySelectorAll('button')].find((b) => words(b).startsWith(text));
    const press = async (text: string, within?: ParentNode) => {
      const b = button(text, within);
      expect(b, text).toBeDefined();
      b!.click();
      await settle(fixture);
    };
    const type = async (selector: string, value: string) => {
      const field = el.querySelector<HTMLInputElement>(selector)!;
      field.value = value;
      field.dispatchEvent(new Event('input'));
      await settle(fixture);
    };
    const choose = async (value: string) => {
      const radio = el.querySelector<HTMLInputElement>(`dialog input[value="${value}"]`)!;
      radio.checked = true;
      radio.dispatchEvent(new Event('change'));
      await settle(fixture);
    };
    return { fixture, el, button, press, type, choose, settle: () => settle(fixture) };
  };
  const names = (el: HTMLElement, level: string) =>
    [...el.querySelectorAll(`[data-level="${level}"] [data-skill]`)].map((li) =>
      li.getAttribute('data-skill'),
    );

  it('shows each skill where it applies, and changes nothing on a phone', async () => {
    const { el, button, press } = await render();
    expect(names(el, 'everywhere')).toEqual(['find-skills', 'release-notes']);
    expect(names(el, 'project')).toEqual(['deploy']);
    expect(names(el, 'session')).toEqual(['interview-notes']);
    expect(words(el)).toContain('12 more come from claude.ai');
    const deploy = el.querySelector('[data-skill="deploy"]');
    expect(words(deploy)).toContain('Only you start it');
    expect(words(el)).toContain('You can look here.');
    expect(button('Add a skill')).toBeUndefined();
    expect(button('Undo')).toBeUndefined();
    // Its sheet only shows it.
    await press('release-notes', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    expect(words(sheet)).toContain('Read the commits since the last tag');
    expect(button('Remove', sheet)).toBeUndefined();
    expect(button('Use it elsewhere', sheet)).toBeUndefined();
  });

  it('adds one from GitHub, after showing what it could do', async () => {
    asDesktop();
    const { el, press, type, choose, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('GitHub', sheet);
    await type('input[name="link"]', 'https://github.com/anthropics/skills');
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    expect(backend.bodyOf('POST /skills/read')).toEqual({
      from: 'github',
      link: 'https://github.com/anthropics/skills',
    });
    // Several: one is chosen, and shown whole.
    expect(sheet.querySelectorAll('.found button')).toHaveLength(4);
    await press('pdf', sheet.querySelector('.found')!);
    expect(words(sheet.querySelector('[data-about="tools"]'))).toContain('Bash(python3 *)');
    expect(sheet.querySelector('[data-about="tools"]')!.classList).toContain('warn');
    const file = [...sheet.querySelectorAll('details')].find((d) =>
      words(d).startsWith('scripts/fill_form.py'),
    )!;
    file.open = true;
    file.dispatchEvent(new Event('toggle'));
    await wait();
    expect(words(file)).toContain('print("filled")');
    expect(words(sheet)).toContain('examples/form.pdf');
    // Everywhere is offered first; this one goes to a project.
    expect(sheet.querySelector<HTMLInputElement>('input[value="everywhere"]')!.checked).toBe(true);
    await choose('project');
    const select = sheet.querySelector('select')!;
    select.value = SITE;
    select.dispatchEvent(new Event('change'));
    await wait();
    await press('Add it', sheet);
    expect(backend.bodyOf('POST /skills')).toEqual({
      read: 'rd_1',
      index: 1,
      name: 'pdf',
      place: { level: 'project', project: SITE },
    });
    expect(names(el, 'project')).toEqual(['deploy', 'pdf']);
    // Back at the others, that one marked.
    expect(words(sheet.querySelector('.found'))).toContain('Added');
    expect(words(el.querySelector('.changes'))).toContain('Added to a project');
  });

  it('writes one here, and asks before it replaces another', async () => {
    asDesktop();
    const { el, press, type, button, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('Write it', sheet);
    await type('input[name="name"]', 'Release Notes');
    expect(sheet.querySelector<HTMLInputElement>('input[name="name"]')!.value).toBe(
      'release-notes',
    );
    expect(button('Next', sheet)!.disabled).toBe(true);
    await type('textarea[name="description"]', 'Short ones');
    await type('textarea[name="instructions"]', 'Three lines.');
    expect(button('Next', sheet)!.disabled).toBe(false);
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    await press('Add it', sheet);
    expect(words(sheet)).toContain('There is already a skill named release-notes there.');
    await press('Replace it', sheet);
    expect(backend.bodyOf('POST /skills')).toMatchObject({ replace: true });
    expect(TestBed.inject(NoticeService).toasts()[0].text).toContain('release-notes works');
    expect(words(el.querySelector('[data-skill="release-notes"]'))).toContain('Short ones');
    // And back as it was.
    await press('Undo', el.querySelector('.changes')!);
    expect(words(el.querySelector('[data-skill="release-notes"]'))).toContain(
      'from the commits since the last tag',
    );
    expect(words(el.querySelector('.changes li'))).toContain('Undone');
  });

  it('takes a session’s skill everywhere', async () => {
    asDesktop();
    const { el, press, choose } = await render();
    await press('interview-notes', el.querySelector('[data-level="session"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    expect(words(sheet)).toContain('It works only in the session checkout.');
    await press('Use it elsewhere', sheet);
    await choose('everywhere');
    await press('Move it there', sheet);
    expect(backend.bodyOf('POST /skills/move')).toEqual({
      from: { level: 'session', session: 's1' },
      name: 'interview-notes',
      to: { level: 'everywhere', account: 'default' },
      keep: false,
      replace: false,
    });
    expect(names(el, 'session')).toEqual([]);
    expect(names(el, 'everywhere')).toContain('interview-notes');
  });

  it('only copies a linked skill, and offers sessions it can reach', async () => {
    asDesktop();
    const { el, press, choose, button } = await render();
    await press('find-skills', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    expect(words(sheet)).toContain('It is a link to /Users/you/.agents/skills/find-skills');
    expect(button('Edit', sheet)).toBeUndefined();
    await press('Use it elsewhere', sheet);
    const keep = sheet.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(keep.checked && keep.disabled).toBe(true);
    await choose('session');
    const offered = [...sheet.querySelectorAll('option')].map((o) => words(o));
    expect(offered).toEqual(['Choose a session…', 'checkout — site']);
    expect(button('Copy it there', sheet)!.disabled).toBe(true);
  });
});
