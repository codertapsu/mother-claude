import { TestBed } from '@angular/core/testing';

import { setActiveMock } from '../../core/mock/mock-api';
import { NoticeService } from '../../core/notice.service';
import { SITE, button, openPlugins, words } from './plugins.testing';

const PDF = 'ant.dir.gh.example.pdf-tools';

describe('ExtensionSheetComponent', () => {
  afterEach(() => {
    vi.useRealTimers();
    setActiveMock(null);
  });

  it('gets an extension from GitHub, shows it, and adds it with its settings', async () => {
    const { backend, el, dialog, add, press, type } = await openPlugins();
    const setting = (key: string) =>
      dialog().querySelector(`[data-key="${key}"] :is(input, textarea)`);
    await add('pdf');
    // The version Anthropic's directory lists comes first.
    expect(words(dialog())).toContain('0.11.0 (in the directory)');
    await press(dialog(), 'Get it');
    expect(backend.bodyOf('POST /plugins/extensions/read')).toEqual({
      from: 'github',
      id: PDF,
      tag: 'v0.11.0',
      file: 'pdf-toolkit.mcpb',
    });
    expect(words(dialog())).toContain('node server/index.js <Folders>');
    expect(words(dialog())).toContain('It needs Node.js: this computer has 24.18.0.');
    // Only for everywhere or one project for me: its files are here alone.
    expect(dialog().querySelectorAll('input[name="scope"]').length).toBe(2);
    await press(dialog(), 'Add it');
    expect(words(dialog())).toContain('This is needed.');
    expect(words(dialog())).toContain('Something above is missing or not right.');
    expect(backend.calls).not.toContain('POST /plugins/extensions');
    type(setting('api_key'), 's3cret');
    expect(words(dialog())).not.toContain('Something above is missing or not right.');
    type(setting('folders'), '/a\n/b');
    // A click beside the window keeps what was typed.
    for (const kind of ['pointerdown', 'click']) dialog().dispatchEvent(new MouseEvent(kind));
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/extensions')).toEqual({
      read: 'ex_pdf-tools',
      settings: { api_key: 's3cret', folders: ['/a', '/b'] },
      scope: 'user',
    });
    expect(words(dialog())).toContain('PDF Tools is added.');
    expect(words(dialog())).toContain('Claude Code started it, and it answers.');
    await press(dialog(), 'Done');

    // Its settings later: the secret is only said to be there.
    const row = el.querySelector('.plugin[data-id="pdf-tools@mother-claude-extensions"]')!;
    expect(words(row)).toMatch(/^PDF Tools ?0\.11\.0/);
    expect(button(row, 'Update')).toBeUndefined();
    await press(row, 'Settings…');
    const key = setting('api_key') as HTMLInputElement;
    expect([key.type, key.value, key.placeholder]).toEqual([
      'password',
      '',
      'Saved: leave empty to keep it',
    ]);
    expect(dialog().querySelector('input[name="scope"]')).toBeNull();
    expect(words(dialog())).not.toContain('To delete the saved one');
    type(setting('folders'), '/c');
    await press(dialog(), 'Save');
    expect(backend.bodyOf('PUT /plugins/extensions/pdf-tools')).toEqual({
      settings: { folders: ['/c'] },
    });
    expect(words(dialog())).toContain('PDF Tools: saved.');
  });

  it('puts a newer version where the older one is, with the settings it had', async () => {
    const { backend, el, dialog, add, press, type, pick } = await openPlugins();
    await add('pdf');
    await pick(dialog().querySelector('.pick select'), 'v0.10.0');
    expect(words(dialog())).toContain('Not the version in Anthropic’s directory (0.11.0)');
    await press(dialog(), 'Get it');
    type(dialog().querySelector('[data-key="api_key"] input'), 's3cret');
    type(dialog().querySelector('[data-key="folders"] textarea'), '/a');
    await press(dialog(), 'Add it');
    await press(dialog(), 'Done');

    const row = () => el.querySelector('.plugin[data-id="pdf-tools@mother-claude-extensions"]')!;
    expect(words(row())).toContain('Version 0.11.0 is out.');
    await press(row(), 'Update…');
    expect(words(dialog())).toContain('Update PDF Tools');
    expect(words(dialog())).not.toContain('It is here already');
    await press(dialog(), 'Get it');
    expect(words(dialog())).toContain('It takes the place of version 0.10.0');
    const folders = dialog().querySelector('[data-key="folders"] textarea') as HTMLTextAreaElement;
    expect(folders.value).toBe('/a');
    await press(dialog(), 'Update it');
    // No place is named: it stays where it is.
    expect(backend.bodyOf('POST /plugins/extensions')).toEqual({
      read: 'ex_pdf-tools',
      settings: { folders: ['/a'] },
    });
    expect(words(dialog())).toContain('PDF Tools is updated.');
    await press(dialog(), 'Done');
    expect(words(row())).toMatch(/^PDF Tools ?0\.11\.0/);
    expect(button(row(), 'Update…')).toBeUndefined();
  });

  it('looks again for the program an added one needs, from its settings too', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    const { backend, el, dialog, add, press, settle } = await openPlugins();
    await add('blender');
    await settle();
    vi.advanceTimersByTime(8000);
    await settle();
    await press(dialog(), 'Use it');
    await press(dialog(), 'Add it');
    await press(dialog(), 'Done');
    await press(el.querySelector('.plugin[data-id^="blender-mcp"]')!, 'Settings…');
    expect(words(dialog())).toContain('It needs uv, which this computer does not have.');
    await press(dialog(), 'Check again');
    expect(backend.urls).toContain('/plugins/extensions/blender-mcp?again=true');
    expect(words(dialog())).toContain('It needs uv: this computer has 0.11.21.');
  });

  it('finds one in the Claude app once it is installed there, and what it needs', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    const { backend, dialog, add, press, settle } = await openPlugins();
    await add('blender');
    const link = dialog().querySelector('.ways a.btn') as HTMLAnchorElement;
    expect(words(link)).toBe('Open the Claude app');
    expect(link.href).toBe('https://claude.ai/desktop/directory/ant.dir.gh.blender.blender-mcp');
    for (let i = 0; i < 2; i++) {
      vi.advanceTimersByTime(4000);
      await settle();
    }
    expect(words(dialog())).toContain('Version 1.0.1, from Anthropic’s directory.');
    await press(dialog(), 'Use it');
    expect(backend.bodyOf('POST /plugins/extensions/read')).toEqual({
      from: 'claudeApp',
      id: 'ant.dir.gh.blender.blender-mcp',
    });
    // The program it needs is not here; the person installs it meanwhile.
    const need = () => dialog().querySelector('.need')!;
    expect(words(need())).toContain('It needs uv, which this computer does not have.');
    expect(words(need().querySelector('a'))).toBe('Get uv');
    await press(need(), 'Check again');
    expect(words(need())).toContain('It needs uv: this computer has 0.11.21.');
    await press(dialog(), 'Add it');
    expect(words(dialog())).toContain('Blender is added.');
  });

  it('uses the files that are here for a project too', async () => {
    const { backend, dialog, add, press, type, pick, settle } = await openPlugins();
    await add('pdf');
    await press(dialog(), 'Get it');
    type(dialog().querySelector('[data-key="api_key"] input'), 's3cret');
    (dialog().querySelector('input[value="local"]') as HTMLInputElement).click();
    await settle();
    await pick(dialog().querySelector('.field select'), SITE);
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/extensions')).toMatchObject({
      scope: 'local',
      project: SITE,
    });
    await press(dialog(), 'Done');

    await add('pdf');
    expect(words(dialog())).toContain('Version 0.11.0: use the same files here too.');
    await press(dialog(), 'Use it');
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/extensions')).toEqual({
      name: 'pdf-tools',
      settings: {},
      scope: 'user',
    });
  });

  it('keeps the rows of one extension in two projects apart', async () => {
    const other = '/Users/me/dev/shop';
    const { el, dialog, add, press, type, pick, settle } = await openPlugins({
      routes: {
        '/projects': () => ({
          status: 200,
          body: { projects: [SITE, other].map((path) => ({ path, name: path.split('/').pop() })) },
        }),
      },
    });
    for (const project of [SITE, other]) {
      await add('pdf');
      await press(dialog(), project === SITE ? 'Get it' : 'Use it');
      if (project === SITE) type(dialog().querySelector('[data-key="api_key"] input'), 's3cret');
      (dialog().querySelector('input[value="local"]') as HTMLInputElement).click();
      await settle();
      await pick(dialog().querySelector('.field select'), project);
      await press(dialog(), 'Add it');
      await press(dialog(), 'Done');
    }
    const rows = el.querySelectorAll('.plugin[data-id^="pdf-tools"]');
    expect(rows.length).toBe(2);
    await press(rows[0], 'Remove…');
    expect([...rows].map((r) => !!r.querySelector('.btn.danger'))).toEqual([true, false]);
  });

  it('drops what belongs to a step that was left', async () => {
    const answers: (() => void)[] = [];
    let held = true;
    const { backend, dialog, add, press, type, pick, settle } = await openPlugins();
    // It is here, for one project: it can still be added elsewhere.
    await add('pdf');
    await press(dialog(), 'Get it');
    type(dialog().querySelector('[data-key="api_key"] input'), 's3cret');
    (dialog().querySelector('input[value="local"]') as HTMLInputElement).click();
    await settle();
    await pick(dialog().querySelector('.field select'), SITE);
    await press(dialog(), 'Add it');
    await press(dialog(), 'Done');
    // Its settings take a while to come: pressed once, they are asked once.
    const settings = backend.fallback!;
    backend.fallback = async (method, path, body, url) => {
      const reply = await settings(method, path, body, url);
      if (held && path === '/plugins/extensions/pdf-tools') {
        await new Promise<void>((r) => answers.push(r));
      }
      return reply;
    };
    await add('pdf');
    await press(dialog(), 'Use it');
    expect(button(dialog(), 'Use it')!.disabled).toBe(true);
    // Another way is chosen meanwhile: the answer to the first one is late.
    held = false;
    await press(dialog(), 'Get it');
    expect(words(dialog())).toContain('It takes the place of version 0.11.0');
    type(dialog().querySelector('[data-key="folders"] textarea'), '/typed');
    answers.forEach((go) => go());
    await settle();
    const folders = dialog().querySelector('[data-key="folders"] textarea') as HTMLTextAreaElement;
    expect(folders.value).toBe('/typed');
    expect(words(dialog())).toContain('Another source');
  });

  it('stops what is being fetched, and says what became of an add nobody waited for', async () => {
    let answer: ((body: unknown) => void) | undefined;
    const waits = () =>
      new Promise<{ status: number; body: unknown }>((done) => {
        answer = (body) => done({ status: 200, body });
      });
    const { backend, el, dialog, add, press, type, settle } = await openPlugins();
    backend.routes.set('/plugins/extensions/read', (method) =>
      method === 'POST' ? waits() : { status: 200, body: { progress: null } },
    );
    await add('pdf');
    await press(dialog(), 'Get it');
    expect(words(dialog())).toContain('Getting its files…');
    await press(dialog(), 'Stop');
    expect(button(dialog(), 'Get it')).toBeDefined();
    // It had come all the same: nobody keeps it.
    answer!({ read: 'ex_late', title: 'PDF Tools', from: 'github' });
    await settle();
    expect(words(dialog())).not.toContain('It runs this program');
    expect(backend.calls).toContain('DELETE /plugins/extensions/read/ex_late');

    backend.routes.delete('/plugins/extensions/read');
    await press(dialog(), 'Get it');
    type(dialog().querySelector('[data-key="api_key"] input'), 's3cret');
    backend.routes.set('/plugins/extensions', waits);
    await press(dialog(), 'Add it');
    await press(dialog(), 'Cancel');
    expect(dialog()).toBeNull();
    const check = { status: 'failed', issue: 'spawn node ENOENT' };
    const show = vi.spyOn(TestBed.inject(NoticeService), 'show');
    answer!({ plugin: 'pdf-tools@x', title: 'PDF Tools', version: '0.11.0', check });
    await settle();
    expect(show).toHaveBeenCalledWith(
      'warning',
      'PDF Tools is added. Claude Code could not start it. spawn node ENOENT',
    );
    expect(backend.calls.at(-1)).toBe('GET /plugins');
    expect(el.querySelector('.changed')).not.toBeNull();
  });
});
