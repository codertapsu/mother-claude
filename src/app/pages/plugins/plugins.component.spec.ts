import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { NoticeService } from '../../core/notice.service';
import { PluginsComponent, reloadAllText } from './plugins.component';
import { PROJECTS, SITE, button, openPlugins, words } from './plugins.testing';

const installed = (over: Record<string, unknown> = {}) => ({
  id: 'figma@claude-plugins-official',
  name: 'figma',
  marketplace: 'claude-plugins-official',
  version: '2.2.157',
  scope: 'user',
  enabled: true,
  mcpServers: [{ name: 'figma', kind: 'http', host: 'mcp.figma.com' }],
  ours: false,
  changeable: true,
  notes: [],
  ...over,
});

const view = (list: unknown[]) => ({
  installed: list,
  marketplaces: [
    {
      name: 'claude-plugins-official',
      source: 'github',
      location: 'anthropics/claude-plugins-official',
      ours: false,
    },
    { name: 'mother-claude-local', source: 'directory', location: '/x', ours: true },
  ],
  project: null,
});

const catalog = {
  plugins: [
    {
      id: 'figma@claude-plugins-official',
      name: 'figma',
      description: 'Design files',
      marketplace: 'claude-plugins-official',
      installCount: 900,
    },
    {
      id: 'postman@claude-plugins-official',
      name: 'postman',
      description: 'API testing',
      marketplace: 'claude-plugins-official',
      installCount: 400,
    },
  ],
  total: 120,
  catalog: 4045,
};

describe('PluginsComponent, with everything there is to add', () => {
  afterEach(() => setActiveMock(null));

  it('finds what no marketplace has, and narrows the search to one kind', async () => {
    const { el, find, press } = await openPlugins();
    const kinds = el.querySelector('.kinds')!;
    expect(words(kinds)).toContain('Connectors 6');
    const blender = await find('blender');
    expect(blender.getAttribute('data-kind')).toBe('extension');
    expect(words(blender)).toMatch(/^Blender ?Desktop extension ?By Blender Lab/);
    expect(words(kinds)).toContain('Desktop extensions 1');
    await press(kinds, 'Connectors');
    expect(words(el)).toContain('Nothing matches.');
    // One that Claude Code cannot have by itself is marked before it is opened.
    await press(kinds, 'All');
    expect(words(await find('airtable'))).toContain('Through claude.ai');
  });

  it('keeps the window that was opened after an install went on by itself', async () => {
    let done: (() => void) | undefined;
    const { fixture, el, dialog, find, press, settle } = await openPlugins({
      routes: {
        '/plugins/install': () =>
          new Promise((r) => (done = () => r({ status: 200, body: { ok: true } }))),
      },
    });
    await press(await find('postman'), 'Install…');
    await press(dialog(), 'Install');
    await press(dialog(), 'Cancel');
    await press(await find('sentry'), 'Install…');
    done!();
    await settle();
    fixture.detectChanges();
    expect(words(dialog())).toContain('Install sentry');
    expect(el.querySelector('.changed')).not.toBeNull();
  });

  it('knows for each account what its running sessions have not loaded', async () => {
    const accounts = buildAccounts(Date.now(), true);
    const work = accounts.accounts.find((a) => a.name === 'Work')!;
    const { backend, el, pick, press } = await openPlugins({ accounts });
    const account = () => el.querySelector('.account select');
    const changed = () => el.querySelector('.changed');
    await pick(account(), work.id);
    await press(el.querySelector('.plugin[data-id^="figma"]')!, 'Turn off');
    await press(changed()!, 'Reload in running sessions');
    expect(backend.bodyOf('POST /plugins/reload')).toEqual({ account: work.id });
    expect(words(changed())).toContain('Running sessions left as they are: 1.');
    // Nothing of that is the Default's.
    await pick(account(), 'default');
    expect(changed()).toBeNull();
    await pick(account(), work.id);
    await press(changed()!, 'Reload them anyway');
    expect(backend.bodyOf('POST /plugins/reload')).toEqual({ account: work.id, force: true });
    expect(changed()).toBeNull();
  });
});

describe('PluginsComponent', () => {
  let backend: FakeBackend;
  let list: unknown[];

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    list = [
      installed(),
      installed({
        id: 'mother-claude@mother-claude-local',
        name: 'mother-claude',
        marketplace: 'mother-claude-local',
        ours: true,
        mcpServers: [],
      }),
      installed({
        id: 'engineering@synced',
        name: 'engineering',
        marketplace: 'synced',
        scope: 'synced',
        changeable: false,
        mcpServers: [],
        notes: ['Synced from claude.ai'],
      }),
    ];
    backend.routes.set('/plugins', () => ({ status: 200, body: view(list) }));
    backend.routes.set('/plugins/available', () => ({ status: 200, body: catalog }));
    backend.routes.set('/projects', () => ({ status: 200, body: PROJECTS }));
  });
  afterEach(() => setActiveMock(null));

  const render = async () => {
    const fixture = TestBed.createComponent(PluginsComponent);
    fixture.detectChanges();
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
    return { fixture, el: fixture.nativeElement as HTMLElement };
  };
  const settle = async (fixture: { detectChanges(): void }) => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };

  it('shows what is installed and where, read only on a phone', async () => {
    const { el } = await render();
    const figma = el.querySelector('[data-id="figma@claude-plugins-official"]');
    expect(words(figma)).toContain('Everywhere');
    expect(words(figma)).toContain('MCP servers: figma (mcp.figma.com)');
    expect(words(el.querySelector('[data-id="mother-claude@mother-claude-local"]'))).toContain(
      'Sessions started elsewhere',
    );
    const synced = el.querySelector('[data-id="engineering@synced"]');
    expect(words(synced)).toContain('From claude.ai');
    expect(words(synced)).toContain('Changed where it comes from, not here.');
    // A phone changes nothing here.
    expect(words(el)).toContain(
      'plugins are installed and changed in Mother Claude on the computer',
    );
    expect(button(figma, 'Turn off')).toBeUndefined();
    expect(button(el, 'Install…')).toBeUndefined();
    expect(el.querySelector('form.add')).toBeNull();
    // The catalog: most installed first, and how many more there are.
    expect(words(el.querySelector('[data-id="postman@claude-plugins-official"]'))).toContain(
      '400 installs',
    );
    expect(words(el)).toContain('Showing 2 of 120: search to narrow it down.');
  });

  it('installs one for a project only for you, after showing the command its marketplace runs', async () => {
    asDesktop();
    let accepted = '';
    backend.routes.set('/plugins/install', (_m, body) => {
      const b = body as { acceptCommand?: string };
      if (!b.acceptCommand) {
        return {
          status: 409,
          body: {
            error: {
              code: 'confirm_command',
              message: 'The marketplace runs a command to install this plugin.',
              command: 'npx postman-installer',
              sha256: 'c'.repeat(64),
            },
          },
        };
      }
      accepted = b.acceptCommand;
      list = [
        ...list,
        installed({ id: 'postman@claude-plugins-official', name: 'postman', scope: 'local' }),
      ];
      return { status: 200, body: { ok: true } };
    });
    const { fixture, el } = await render();
    // Installed already: no second install offered.
    expect(
      button(el.querySelector('[data-id="figma@claude-plugins-official"].offer'), 'Install…'),
    ).toBeUndefined();
    button(
      el.querySelector('[data-id="postman@claude-plugins-official"].offer'),
      'Install…',
    )!.click();
    await settle(fixture);
    const sheet = () => document.querySelector('dialog[open]')!;
    expect(words(sheet())).toContain('Install postman');
    (sheet().querySelector('input[value="local"]') as HTMLInputElement).click();
    fixture.detectChanges();
    const select = sheet().querySelector('select') as HTMLSelectElement;
    select.value = SITE;
    select.dispatchEvent(new Event('change'));
    fixture.detectChanges();
    button(sheet(), 'Install')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/install')).toEqual({
      plugin: 'postman@claude-plugins-official',
      scope: 'local',
      project: SITE,
    });
    expect(words(sheet())).toContain('npx postman-installer');
    button(sheet(), 'Run it and install')!.click();
    await settle(fixture);
    expect(accepted).toBe('c'.repeat(64));
    expect(words(el.querySelector('[data-id="postman@claude-plugins-official"].plugin'))).toContain(
      'This project, only you',
    );
    // Running sessions can load it now.
    backend.routes.set('/plugins/reload', () => ({
      status: 200,
      body: { reloaded: 2, held: 0, busy: 1, failed: 0 },
    }));
    const success = vi.spyOn(TestBed.inject(NoticeService), 'success');
    button(el.querySelector('.changed'), 'Reload in running sessions')!.click();
    await settle(fixture);
    expect(success).toHaveBeenCalledWith('2 reloaded · 1 working (reload them once they finish)');
  });

  it('turns one off and removes another, and adds and removes a marketplace', async () => {
    asDesktop();
    backend.routes.set('/plugins/enabled', (_m, body) => {
      list = list.map((p) =>
        (p as { id: string }).id === 'figma@claude-plugins-official'
          ? { ...(p as object), enabled: (body as { enabled: boolean }).enabled }
          : p,
      );
      return { status: 200, body: { ok: true } };
    });
    backend.routes.set('/plugins/uninstall', () => {
      list = list.filter((p) => (p as { id: string }).id !== 'figma@claude-plugins-official');
      return { status: 200, body: { ok: true } };
    });
    backend.routes.set('/plugins/marketplaces', () => ({ status: 200, body: { ok: true } }));
    backend.routes.set('/plugins/marketplaces/claude-plugins-official', () => ({
      status: 200,
      body: { ok: true },
    }));
    const { fixture, el } = await render();
    const figma = () => el.querySelector('[data-id="figma@claude-plugins-official"].plugin');
    button(figma(), 'Turn off')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/enabled')).toEqual({
      plugin: 'figma@claude-plugins-official',
      enabled: false,
      scope: 'user',
    });
    expect(words(figma())).toContain('Off');
    // Mother Claude's own and a synced one offer nothing.
    expect(
      button(el.querySelector('[data-id="mother-claude@mother-claude-local"]'), 'Remove'),
    ).toBeUndefined();
    expect(button(el.querySelector('[data-id="engineering@synced"]'), 'Remove')).toBeUndefined();

    button(figma(), 'Remove…')!.click();
    fixture.detectChanges();
    button(figma(), 'Remove')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/uninstall')).toEqual({
      plugin: 'figma@claude-plugins-official',
      scope: 'user',
    });
    expect(figma()).toBeNull();

    const input = el.querySelector('form.add input') as HTMLInputElement;
    input.value = 'acme/team-plugins';
    input.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    (el.querySelector('form.add') as HTMLFormElement).dispatchEvent(new Event('submit'));
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/marketplaces')).toEqual({ source: 'acme/team-plugins' });
    expect((el.querySelector('form.add input') as HTMLInputElement).value).toBe('');
    // Its own marketplace can't be removed from here.
    expect(button(el.querySelector('[data-name="mother-claude-local"]'), 'Remove')).toBeUndefined();
    button(el.querySelector('[data-name="claude-plugins-official"]'), 'Remove…')!.click();
    fixture.detectChanges();
    button(el.querySelector('[data-name="claude-plugins-official"]'), 'Remove')!.click();
    await settle(fixture);
    expect(backend.calls).toContain('DELETE /plugins/marketplaces/claude-plugins-official');
  });

  it("shows a project's own plugin with its project, and switches it in that project", async () => {
    asDesktop();
    const local = (known: boolean) =>
      installed({
        id: 'tokens@team',
        name: 'tokens',
        marketplace: 'team',
        scope: 'local',
        project: SITE,
        enabled: known,
        enabledKnown: known,
        mcpServers: [],
      });
    backend.routes.set('/plugins', (_m, _b, url) => ({
      status: 200,
      body: view([installed(), local(url?.searchParams.get('project') === SITE)]),
    }));
    backend.routes.set('/plugins/enabled', () => ({ status: 200, body: { ok: true } }));
    const { fixture, el } = await render();
    const tokens = () => el.querySelector('[data-id="tokens@team"].plugin');
    expect(words(tokens())).toContain('This project, only you');
    expect(words(tokens())).toContain('in site');
    // Whether it is on is known only in its project.
    expect(words(tokens())).not.toContain('Off');
    expect(button(tokens(), 'Turn off')).toBeUndefined();
    button(tokens(), 'Show site')!.click();
    await settle(fixture);
    expect(backend.urls).toContain(`/plugins?project=${encodeURIComponent(SITE)}`);
    button(tokens(), 'Turn off')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/enabled')).toEqual({
      plugin: 'tokens@team',
      enabled: false,
      scope: 'local',
      project: SITE,
    });
  });

  it('asks again for the directory it could not reach, and waits for one that is read', async () => {
    asDesktop();
    let directory = 'unreachable';
    backend.routes.set('/plugins/available', () => ({
      status: 200,
      body: { ...catalog, directory },
    }));
    const { fixture, el } = await render();
    expect(words(el.querySelector('.away'))).toContain(
      'connectors and desktop extensions may be missing here',
    );
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const later = async (ms: number) => {
      await vi.advanceTimersByTimeAsync(ms);
      fixture.detectChanges();
    };
    try {
      directory = 'reading';
      button(el.querySelector('.away'), 'Try again')!.click();
      fixture.detectChanges();
      expect(button(el.querySelector('.away'), 'Trying…')!.disabled).toBe(true);
      await later(10);
      expect(backend.urls.at(-1)).toBe('/plugins/available?q=&again=true');
      expect(el.querySelector('.away')).toBeNull();
      expect(words(el)).toContain('Reading Anthropic’s directory');
      // It is there now: the search has it, and the list its names.
      directory = 'read';
      const lists = backend.calls.filter((c) => c === 'GET /plugins').length;
      await later(2600);
      await later(10);
      expect(words(el)).not.toContain('Reading Anthropic’s directory');
      expect(backend.calls.filter((c) => c === 'GET /plugins').length).toBe(lists + 1);
      const searches = backend.calls.length;
      await later(10_000);
      expect(backend.calls.length).toBe(searches);
    } finally {
      vi.useRealTimers();
    }
  });

  it('reloads the sessions it left alone only when that is said once more', async () => {
    asDesktop();
    backend.routes.set('/plugins/enabled', () => ({ status: 200, body: { ok: true } }));
    backend.routes.set('/plugins/reload', (_m, body) => ({
      status: 200,
      body: (body as { force?: boolean }).force
        ? { reloaded: 3, held: 0, busy: 0, failed: 0 }
        : { reloaded: 1, held: 2, busy: 0, failed: 0 },
    }));
    const { fixture, el } = await render();
    const changed = () => el.querySelector('.changed');
    button(
      el.querySelector('[data-id="figma@claude-plugins-official"].plugin'),
      'Turn off',
    )!.click();
    await settle(fixture);
    button(changed(), 'Reload in running sessions')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/reload')).toEqual({});
    expect(words(changed())).toContain('Running sessions left as they are: 2.');
    button(changed(), 'Reload them anyway')!.click();
    await settle(fixture);
    expect(backend.bodyOf('POST /plugins/reload')).toEqual({ force: true });
    expect(changed()).toBeNull();
  });

  it('says what a reload of every session did', () => {
    expect(reloadAllText({ reloaded: 0, held: 0, busy: 0, failed: 0 })).toContain(
      'No session Mother Claude runs needed it',
    );
    expect(reloadAllText({ reloaded: 1, held: 1, busy: 0, failed: 1 })).toBe(
      '1 reloaded · 1 left as they are: their next message would re-read the whole conversation · 1 could not reload',
    );
  });
});
