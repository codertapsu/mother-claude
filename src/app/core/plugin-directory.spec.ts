import {
  ExtensionSetting,
  firstRelease,
  normalizeCheck,
  normalizeEntry,
  normalizeExtensionRead,
  normalizeExtensionSettings,
  normalizeReleases,
  normalizeSignIn,
  problemText,
  sameConnector,
  settingProblem,
  statusText,
} from './plugin-directory';
import { useLanguage } from './i18n/i18n';
import { normalizeCatalog, normalizePlugins } from './plugins';

describe('what Anthropic’s directory offers', () => {
  it('reads an entry field by field, and links only to https pages', () => {
    const e = normalizeEntry({
      kind: 'connector',
      id: 'x',
      name: 'n8n',
      publisher: 7,
      links: { documentation: 'javascript:alert(1)', privacy: 'https://n8n.io/privacy' },
      page: 'http://claude.ai/directory/x',
      tools: ['a', 1, 'b'],
      connector: {
        choices: [{ label: 'no address' }, { url: 'https://a', label: 'A' }],
        fields: [{ title: 'no key' }, { key: 'k' }],
        client: { required: true },
      },
    })!;
    expect(e.publisher).toBeUndefined();
    expect(e.links).toEqual({ privacy: 'https://n8n.io/privacy' });
    expect(e.page).toBe('https://claude.ai/');
    expect(e.tools).toEqual(['a', 'b']);
    expect(e.connector).toMatchObject({
      choices: [{ url: 'https://a', label: 'A' }],
      fields: [{ key: 'k', title: 'k' }],
      client: { required: true, secret: false },
      signsIn: true,
      worksHere: true,
    });
    expect(normalizeEntry({ id: 'x' })).toBeNull();
    const x = normalizeEntry({
      kind: 'extension',
      id: 'y',
      name: 'Blender',
      extension: { version: '1.0.1', inApp: '1.0.1', here: { name: 'blender-mcp', version: '1' } },
    })!;
    expect(x.connector).toBeUndefined();
    expect(x.extension).toMatchObject({ onGithub: false, here: { name: 'blender-mcp' } });
  });

  it('reads a search that knows only plugins, and one that knows all kinds', () => {
    const old = normalizeCatalog({ plugins: [{ id: 'figma@m' }], total: 3 });
    expect(old.plugins[0]).toMatchObject({ kind: 'plugin', name: 'figma', worksHere: true });
    expect(old.kinds).toEqual({ plugin: 3, connector: 0, extension: 0 });
    const now = normalizeCatalog({
      plugins: [{ id: 'a', name: 'Airtable', kind: 'connector', worksHere: false }],
      kinds: { plugin: 2, connector: 1, extension: 4 },
      directory: 'unreachable',
    });
    expect(now.plugins[0]).toMatchObject({ kind: 'connector', worksHere: false });
    expect(now.kinds.extension).toBe(4);
    expect([old.directory, now.directory]).toEqual(['off', 'unreachable']);
    // A server without connectors in its answer.
    expect(normalizePlugins({ installed: [] }).connectors).toEqual([]);
  });

  it('offers the release Anthropic’s directory lists before a newer one', () => {
    const file = (name: string) => ({ name, size: 1 });
    const releases = normalizeReleases({
      releases: [
        { tag: 'v3-rc', version: '3.0-rc', prerelease: true, files: [file('a.mcpb')] },
        { tag: 'v2', version: '2.0', files: [file('a.mcpb')] },
        { tag: 'v1', version: '1.0', listed: true, files: [file('a.mcpb')] },
        { tag: 'v0', files: [] },
      ],
    });
    expect(releases.map((r) => r.version)).toEqual(['3.0-rc', '2.0', '1.0']);
    expect(firstRelease(releases)?.version).toBe('1.0');
    expect(firstRelease(releases.slice(0, 2))?.version).toBe('2.0');
    expect(firstRelease(releases.slice(0, 1))?.version).toBe('3.0-rc');
    expect(firstRelease([])).toBeUndefined();
  });

  it('reads what was read of an extension, and its settings without secrets', () => {
    const r = normalizeExtensionRead({
      read: 'ex_1',
      from: 'elsewhere',
      title: 'T',
      settings: [
        { key: 'n', kind: 'number', min: 1, default: 5 },
        { key: 'f', kind: 'folder', multiple: true, default: ['${HOME}'] },
        { kind: 'text' },
        { key: 'new', kind: 'colour' },
      ],
      need: { name: 'node', here: true },
    })!;
    expect(r.from).toBe('file');
    expect(r.settings.map((s) => [s.key, s.kind])).toEqual([
      ['n', 'number'],
      ['f', 'folder'],
      ['new', 'text'],
    ]);
    expect(r.need).toMatchObject({ label: 'node', here: true, enough: true });
    expect(normalizeExtensionRead({ title: 'T' })).toBeNull();
    const s = normalizeExtensionSettings({
      name: 't',
      values: { a: 1, b: { odd: true }, c: ['x'] },
      secrets: ['key'],
      installed: true,
    })!;
    expect(s.values).toEqual({ a: 1, c: ['x'] });
    expect(s.secrets).toEqual(['key']);
  });

  it('knows how a server stands and how a sign-in goes', () => {
    expect(normalizeCheck({ status: 'connected' })).toEqual({ status: 'connected' });
    expect(normalizeCheck({ status: 'something new' })).toEqual({ status: 'unknown' });
    expect(normalizeCheck(null)).toBeUndefined();
    expect(normalizeSignIn({ run: 'si', state: 'waiting', link: 'https://x' })).toMatchObject({
      state: 'waiting',
      link: 'https://x',
    });
    expect(normalizeSignIn({ run: 'si', state: '?' })).toBeNull();
  });

  it('says what is missing or wrong in a setting', () => {
    const s = (over: Partial<ExtensionSetting> = {}): ExtensionSetting => ({
      key: 'k',
      kind: 'text',
      title: 'K',
      description: '',
      required: true,
      secret: false,
      multiple: false,
      ...over,
    });
    expect(settingProblem(s(), undefined, false)).toBe('This is needed.');
    expect(settingProblem(s({ required: false }), '', false)).toBe('');
    expect(settingProblem(s({ default: 'x' }), undefined, false)).toBe('');
    expect(settingProblem(s({ secret: true }), undefined, true)).toBe('');
    expect(settingProblem(s({ multiple: true }), [' '], false)).toBe('This is needed.');
    expect(settingProblem(s(), 'a ${HOME}', false)).toBe('This cannot have ${ in it.');
    const n = s({ kind: 'number', min: 1, max: 9 });
    expect(settingProblem(n, 'x', false)).toBe('A number, please.');
    expect(settingProblem(n, '0', false)).toBe('1 at least.');
    expect(settingProblem(n, '10', false)).toBe('9 at most.');
    expect(settingProblem(n, '5', false)).toBe('');
  });

  it('says for which systems an extension is made, in the language shown', async () => {
    const problem = 'It is made for macOS and Windows only.';
    expect(problemText(problem)).toBe(problem);
    expect(problemText('Something else.')).toBe('Something else.');
    try {
      await useLanguage('vi');
      expect(problemText(problem)).not.toBe(problem);
      expect(problemText(problem)).toMatch(/macOS và Windows/);
      expect(statusText('waitsForYou')).toBe('Đang chờ bạn đồng ý trong terminal');
    } finally {
      await useLanguage('en');
    }
  });

  it('tells one server from its namesake elsewhere', () => {
    expect(sameConnector({ name: 'n' }, { name: 'n', scope: 'user' })).toBe(true);
    expect(sameConnector({ name: 'n' }, { name: 'n', scope: 'local' })).toBe(false);
    const at = (project: string) => ({ name: 'n', scope: 'local' as const, project });
    expect(sameConnector(at('/a'), at('/b'))).toBe(false);
    expect(sameConnector({ name: 'n', account: 'acc_1' }, { name: 'n' })).toBe(false);
  });
});
