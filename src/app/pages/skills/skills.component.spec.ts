import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { MockSkills } from '../../core/mock/mock-skills';
import { NoticeService } from '../../core/notice.service';
import { PEER_ID, machinesView, peer } from '../machines/machines.testing';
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
        projects: () => [SITE, '/Users/me/dev/api'],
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
      '/skills/files',
      '/skills/move',
      '/skills/remove',
      '/skills/undo',
    ]) {
      backend.routes.set(path, async (method, body, url) => {
        const r = mock.route(path, method, body, url!.searchParams);
        return r ? { status: r.status, body: await r.json() } : { status: 404, body: {} };
      });
    }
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

  /** Files as a browser gives them when a folder is chosen. */
  const chooseFiles = (el: HTMLElement, of: string, files: [path: string, text: string][]) => {
    const field = el.querySelector<HTMLInputElement>(`input[data-of="${of}"]`)!;
    const list = new DataTransfer();
    for (const [path, text] of files) {
      const f = new File([text], path.split('/').pop()!);
      if (path.includes('/')) Object.defineProperty(f, 'webkitRelativePath', { value: path });
      list.items.add(f);
    }
    field.files = list.files;
    // (A list made here has the files without the path set above.)
    [...field.files].forEach((f, i) => {
      if (files[i][0].includes('/')) {
        Object.defineProperty(f, 'webkitRelativePath', { value: files[i][0] });
      }
    });
    field.dispatchEvent(new Event('change'));
  };

  it('sends a chosen folder with its paths, and not what tools left in it', async () => {
    asDesktop();
    const { el, press, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    // Nothing chosen: the sheet stays.
    const field = el.querySelector('input[data-of="folder"]')!;
    field.dispatchEvent(new Event('cancel', { bubbles: true, cancelable: true }));
    await wait();
    expect(sheet.hasAttribute('open')).toBe(true);
    chooseFiles(el, 'folder', [
      ['notes/SKILL.md', '---\nname: notes\ndescription: Take notes\n---\nä'],
      ['notes/scripts/run.sh', '#!/bin/sh'],
      ['notes/node_modules/a/index.js', 'x'],
      ['notes/node_modules/b/index.js', 'x'],
    ]);
    await new Promise((r) => setTimeout(r, 50));
    await wait();
    const sent = backend.bodyOf('POST /skills/read') as { files: { path: string; data: string }[] };
    expect(sent.files.map((f) => f.path)).toEqual(['notes/SKILL.md', 'notes/scripts/run.sh']);
    const bytes = Uint8Array.from(atob(sent.files[0].data), (c) => c.charCodeAt(0));
    expect(new TextDecoder().decode(bytes)).toContain('ä');
    expect(words(sheet)).toContain('Take notes');
    expect(words(sheet)).toContain('Not taken along: node_modules/');
    expect(sheet.querySelector<HTMLInputElement>('.name input')!.value).toBe('notes');
  });

  it('shows the place it will use, also for the next skill of a repository', async () => {
    asDesktop();
    const { el, press, type, choose, button, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('GitHub', sheet);
    await type('input[name="link"]', 'anthropics/skills');
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    await press('docx', sheet.querySelector('.found')!);
    await choose('project');
    const select = () => sheet.querySelector('select')!;
    expect(select().value).toBe('');
    expect([...select().options].map((o) => words(o)).slice(1)).toEqual([
      `site — ${SITE}`,
      'api — /Users/me/dev/api',
    ]);
    expect(button('Add it', sheet)!.disabled).toBe(true);
    select().value = SITE;
    select().dispatchEvent(new Event('change'));
    await wait();
    await choose('everywhere');
    await choose('project');
    expect(select().value).toBe(SITE);
    await press('Add it', sheet);
    await press('pdf', sheet.querySelector('.found')!);
    expect(select().value).toBe(SITE);
    expect(button('Add it', sheet)!.disabled).toBe(false);
  });

  it('forgets an answer that comes after the person went on', async () => {
    asDesktop();
    const { el, press, type, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('GitHub', sheet);
    await type('input[name="link"]', 'anthropics/skills');
    let answer: (v: { status: number; body: unknown }) => void = () => undefined;
    backend.routes.set('/skills/read', () => new Promise((done) => (answer = done)));
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    await press('Write it', sheet);
    answer({ status: 200, body: { read: 'rd_9', skills: [{ name: 'late' }, { name: 'x' }] } });
    await wait();
    expect(sheet.querySelector('.found')).toBeNull();
    expect(sheet.querySelector('textarea[name="instructions"]')).not.toBeNull();
  });

  it('keeps what is being written until it is added', async () => {
    asDesktop();
    const { el, press, type, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('Write it', sheet);
    await type('input[name="name"]', 'notes');
    await type('textarea[name="description"]', 'Take notes');
    await type('textarea[name="instructions"]', 'Do it.');
    const text = () => sheet.querySelector<HTMLTextAreaElement>('textarea[name="instructions"]')!;
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    // Back, to change it.
    await press('Change it', sheet);
    expect(text().value).toBe('Do it.');
    await press('', sheet.querySelector('.head')!);
    expect(sheet.hasAttribute('open')).toBe(false);
    await press('Add a skill');
    expect(text().value).toBe('Do it.');
    // Letting go of a selected text outside the panel closes nothing.
    text().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    sheet.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    await wait();
    expect(sheet.hasAttribute('open')).toBe(true);
  });

  it('keeps what was typed when somebody else changed the skill meanwhile', async () => {
    asDesktop();
    const { el, press, type } = await render();
    await press('release-notes', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Edit', sheet);
    await type('mc-skill-sheet textarea', 'Mine.');
    const place = { level: 'everywhere', account: 'default' };
    const look = (await mock
      .route(
        '/skills/skill',
        'GET',
        null,
        new URLSearchParams({ ...place, name: 'release-notes' }),
      )!
      .json()) as { rev: string };
    await new Promise((r) => setTimeout(r, 2));
    mock.route(
      '/skills/skill',
      'PUT',
      { place, name: 'release-notes', rev: look.rev, text: 'Theirs.' },
      new URLSearchParams(),
    );
    await press('Save', sheet);
    expect(words(sheet)).toContain('It was changed meanwhile.');
    const field = sheet.querySelector('textarea')!;
    expect(field.value).toBe('Mine.');
    await press('Save', sheet);
    expect(sheet.hasAttribute('open')).toBe(false);
    expect(backend.bodyOf('PUT /skills/skill')).toMatchObject({ text: 'Mine.' });
  });

  it('removes one, and takes it back from the notice', async () => {
    asDesktop();
    const { el, press, settle: wait } = await render();
    await press('deploy', el.querySelector('[data-level="project"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Remove…', sheet);
    await press('Remove', sheet);
    expect(names(el, 'project')).toEqual([]);
    const toast = TestBed.inject(NoticeService).toasts()[0];
    expect(toast.text).toBe('deploy is removed.');
    toast.action!.run();
    await wait();
    expect(backend.calls).toContain('POST /skills/undo');
  });

  it('copies one to another computer that allows it, whole', async () => {
    asDesktop();
    const grant = { lan: true, internet: true };
    const allowed = { view: grant, control: grant, move: grant, run: grant, dangerous: grant };
    backend.routes.set('/machines', () => ({
      status: 200,
      body: machinesView({
        enabled: true,
        peers: [
          peer({ capabilities: ['skills'], theirGrants: allowed }),
          peer({ id: 'old', name: 'OLD-PC', capabilities: [], theirGrants: allowed }),
          peer({ id: 'no', name: 'SHY-PC', capabilities: ['skills'], theirGrants: null }),
        ],
      }),
    }));
    const there = `/machines/${PEER_ID}/proxy`;
    backend.routes.set(`${there}/skills/read`, () => ({
      status: 200,
      body: { read: 'rd_there', skills: [{ index: 0, name: 'release-notes' }], more: 0 },
    }));
    backend.routes.set(`${there}/skills`, () => ({
      status: 200,
      body: { change: 'c9', what: 'added', name: 'release-notes', place: { level: 'everywhere' } },
    }));
    const { el, press, settle: wait } = await render();
    await press('release-notes', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Copy to another computer', sheet);
    const offered = [...sheet.querySelectorAll('.computers label')].map((l) => words(l));
    expect(offered).toEqual(['DESKTOP-PC']);
    await press('Copy it', sheet);
    expect(backend.bodyOf(`POST ${there}/skills`)).toEqual({
      read: 'rd_there',
      index: 0,
      name: 'release-notes',
      place: { level: 'everywhere' },
      replace: false,
    });
    const toast = TestBed.inject(NoticeService).toasts()[0];
    expect(toast.text).toBe('release-notes is on DESKTOP-PC too.');
    // Taken back there, not here.
    toast.action!.run();
    await wait();
    expect(backend.bodyOf(`POST ${there}/skills/undo`)).toEqual({ change: 'c9' });
    expect(backend.calls).not.toContain('POST /skills/undo');
  });

  /** The list of anthropics/skills, in the add sheet. */
  const fromGithub = async () => {
    asDesktop();
    const page = await render();
    await page.press('Add a skill');
    const sheet = page.el.querySelector('mc-add-skill-sheet dialog')!;
    await page.press('GitHub', sheet);
    await page.type('input[name="link"]', 'anthropics/skills');
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await page.settle();
    return { ...page, sheet, found: () => sheet.querySelector('.found')! };
  };
  /** The newest notice. */
  const said = () => TestBed.inject(NoticeService).toasts().at(-1)!;

  it('names the chosen session each time, and takes one of several back in the list', async () => {
    const { sheet, found, press, choose, button, settle: wait } = await fromGithub();
    await press('docx', found());
    await choose('session');
    const select = sheet.querySelector('select')!;
    select.value = 's1';
    select.dispatchEvent(new Event('change'));
    await wait();
    await press('Add it', sheet);
    expect(said().text).toContain('docx works only in the session checkout.');
    await press('pdf', found());
    await press('Add it', sheet);
    expect(said().text).toContain('pdf works only in the session checkout.');

    // The notice's Undo is behind the sheet: the list has its own.
    const rows = () => [...found().querySelectorAll('li')].map((li) => words(li));
    expect(rows().filter((r) => r.includes('Added'))).toHaveLength(2);
    const pdf = [...found().querySelectorAll('li')].find((li) => words(li).startsWith('pdf'))!;
    await press('Undo', pdf);
    expect(backend.calls).toContain('POST /skills/undo');
    expect(rows().filter((r) => r.includes('Added'))).toEqual([
      expect.stringContaining('docx') as unknown as string,
    ]);
    expect(button('Done', sheet)).toBeDefined();
  });

  it('keeps the name that was typed while another skill was looked at', async () => {
    const { sheet, press, type, settle: wait } = await fromGithub();
    await press('Another source', sheet);
    await press('Write it', sheet);
    await type('input[name="name"]', 'Release Notes');
    await press('GitHub', sheet);
    await type('input[name="link"]', 'anthropics/skills/pdf');
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    expect(sheet.querySelector<HTMLInputElement>('.name input')!.value).toBe('pdf');
    await press('Another source', sheet);
    await press('Write it', sheet);
    const name = sheet.querySelector<HTMLInputElement>('input[name="name"]')!;
    expect(name.value).toBe('release-notes');
  });

  it('leaves alone what the person went on to when an addition ends late', async () => {
    asDesktop();
    const { el, press, type, settle: wait } = await render();
    await press('Add a skill');
    const sheet = el.querySelector('mc-add-skill-sheet dialog')!;
    await press('Write it', sheet);
    await type('input[name="name"]', 'notes');
    await type('textarea[name="description"]', 'Take notes');
    await type('textarea[name="instructions"]', 'Do it.');
    sheet.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await wait();
    const before = backend.routes.get('/skills')!;
    let answer: (v: { status: number; body: unknown }) => void = () => undefined;
    backend.routes.set('/skills', (method, body, url) =>
      method === 'POST' ? new Promise((done) => (answer = done)) : before(method, body, url),
    );
    await press('Add it', sheet);
    await press('Change it', sheet);
    const text = () => sheet.querySelector<HTMLTextAreaElement>('textarea[name="instructions"]')!;
    await type('textarea[name="instructions"]', 'Something else.');
    const place = { level: 'everywhere' };
    answer({ status: 200, body: { change: 'c1', what: 'added', name: 'notes', place } });
    await wait();
    expect(said().text).toContain('notes works in every session');
    expect(sheet.hasAttribute('open')).toBe(true);
    expect(text().value).toBe('Something else.');
  });

  it('says nothing of the other skills when one is removed', async () => {
    asDesktop();
    const { el, press, choose, settle: wait } = await render();
    // A second one for that session.
    await press('release-notes', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Use it elsewhere', sheet);
    await choose('session');
    const select = sheet.querySelector('select')!;
    select.value = 's1';
    select.dispatchEvent(new Event('change'));
    await wait();
    await press('Move it there', sheet);
    expect(said().text).toContain('release-notes works only in the session checkout.');
    await press('interview-notes', el.querySelector('[data-level="session"]')!);
    await press('Remove…', sheet);
    await press('Remove', sheet);
    expect(said().text).toBe('interview-notes is removed.');
  });

  it('asks about the name a skill gets on the other computer', async () => {
    asDesktop();
    const grant = { lan: true, internet: true };
    const allowed = { view: grant, control: grant, move: grant, run: grant, dangerous: grant };
    const peers = [peer({ capabilities: ['skills'], theirGrants: allowed })];
    backend.routes.set('/machines', () => ({
      status: 200,
      body: machinesView({ enabled: true, peers }),
    }));
    const old = { name: 'My_Skill', command: '/My_Skill', files: 1, bytes: 3 };
    backend.routes.set('/skills', () => ({
      status: 200,
      body: { everywhere: [{ place: { level: 'everywhere' }, skills: [old] }] },
    }));
    backend.routes.set('/skills/skill', () => ({
      status: 200,
      body: { ...old, text: 'x', files: [], notes: [], rev: 'r' },
    }));
    backend.routes.set('/skills/files', () => ({ status: 200, body: { files: [] } }));
    const there = `/machines/${PEER_ID}/proxy`;
    backend.routes.set(`${there}/skills/read`, () => ({
      status: 200,
      body: { read: 'rd_there', skills: [{ index: 0, name: 'my-skill' }], more: 0 },
    }));
    backend.routes.set(`${there}/skills`, () => ({
      status: 409,
      body: { error: { code: 'skill_exists', message: 'There is already …' } },
    }));
    const { el, press } = await render();
    await press('My_Skill', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Copy to another computer', sheet);
    await press('Copy it', sheet);
    expect(words(sheet)).toContain('There is already a skill named my-skill there.');
  });

  it('tells nothing of one skill on the sheet of another', async () => {
    asDesktop();
    const { el, press, type, settle: wait } = await render();
    await press('release-notes', el.querySelector('[data-level="everywhere"]')!);
    const sheet = el.querySelector('mc-skill-sheet dialog')!;
    await press('Edit', sheet);
    await type('mc-skill-sheet textarea', 'Mine.');
    const before = backend.routes.get('/skills/skill')!;
    let late: () => void = () => undefined;
    backend.routes.set('/skills/skill', (method, body, url) => {
      if (method === 'PUT') {
        return {
          status: 409,
          body: { error: { code: 'skill_changed', message: 'It changed.' } },
        };
      }
      const mine = url!.searchParams.get('name') === 'release-notes';
      if (!mine) return before(method, body, url);
      return new Promise((done) => (late = () => done(before(method, body, url))));
    });
    await press('Save', sheet);
    await press('', sheet.querySelector('.head')!);
    await press('deploy', el.querySelector('[data-level="project"]')!);
    late();
    await wait();
    expect(words(sheet)).toContain('deploy');
    expect(words(sheet)).not.toContain('It was changed meanwhile.');
  });
});
