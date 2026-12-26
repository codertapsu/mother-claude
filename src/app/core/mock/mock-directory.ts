// Dev-only: Anthropic's directory for `?mock=1` (docs/PLUGINS.md): connectors
// and desktop extensions found beside the plugins, added, signed in to and
// set up. Mirrors the server: changes are the desktop's, a secret is never
// sent back, an extension is read before it is added, and *Blender* can be
// had only through the Claude app — which "has it" a few seconds after its
// window opened, as if the person had installed it there meanwhile. The
// program it needs is here once the person asked for another look.
// Never bundled in production builds.

type Obj = Record<string, unknown>;

export interface MockOffer {
  kind: 'connector' | 'extension';
  id: string;
  name: string;
  description: string;
  publisher: string;
  worksHere: boolean;
}

interface Entry extends MockOffer {
  tools: string[];
  connector?: Obj;
  extension?: Obj;
}

const connector = (id: string, name: string, description: string, over: Obj = {}): Entry => ({
  kind: 'connector',
  id,
  name,
  description,
  publisher: name,
  worksHere: over['worksHere'] !== false,
  tools: ['search', 'fetch', 'create'].map((t) => `${id}_${t}`),
  connector: {
    host: `mcp.${id}.com`,
    choices: [],
    fields: [],
    asksForAddress: false,
    signsIn: true,
    worksHere: true,
    ...over,
  },
});

const ENTRIES: Entry[] = [
  connector(
    'notion',
    'Notion',
    'Connect your Notion workspace to search, update and power workflows',
  ),
  connector('excalidraw', 'Excalidraw', 'Draw diagrams by hand', { signsIn: false }),
  connector('datadog', 'Datadog', 'Debug and resolve issues using Datadog telemetry', {
    host: undefined,
    choices: [
      { url: 'https://mcp.datadoghq.com/mcp', label: 'US1', description: 'Default site' },
      { url: 'https://mcp.datadoghq.eu/mcp', label: 'EU1' },
    ],
  }),
  connector('n8n', 'n8n', 'Access and run your n8n workflows', {
    host: undefined,
    asksForAddress: true,
    addressHelp: 'https://docs.n8n.io/connect/connect-to-n8n-mcp-server',
    client: { required: false, secret: true },
  }),
  connector('snowflake', 'Snowflake', 'Ask your data warehouse', {
    host: undefined,
    asksForAddress: true,
    client: { required: true, secret: true, secretRequired: true },
  }),
  connector('airtable', 'Airtable', 'Bring your structured data to Claude', { worksHere: false }),
  {
    kind: 'extension',
    id: 'ant.dir.gh.blender.blender-mcp',
    name: 'Blender',
    description: 'Natural language interface with the Python API and documentation',
    publisher: 'Blender Lab',
    worksHere: true,
    tools: [],
    extension: {
      version: '1.0.1',
      size: 5_553_493,
      repository: 'https://projects.blender.org/lab/blender_mcp',
      onGithub: false,
      appPage: 'https://claude.ai/desktop/directory/ant.dir.gh.blender.blender-mcp',
    },
  },
  {
    kind: 'extension',
    id: 'ant.dir.gh.example.pdf-tools',
    name: 'PDF Tools',
    description: 'Read, fill in and split PDF files',
    publisher: 'Example Labs',
    worksHere: true,
    tools: ['read_pdf', 'fill_form'],
    extension: {
      version: '0.11.0',
      size: 74_333_777,
      repository: 'https://github.com/example/pdf-tools',
      onGithub: true,
      appPage: 'https://claude.ai/desktop/directory/ant.dir.gh.example.pdf-tools',
    },
  },
];

interface Need {
  name: string;
  label: string;
  wants?: string;
  here: boolean;
  version?: string;
  enough: boolean;
}

const BLENDER = {
  name: 'blender-mcp',
  title: 'Blender',
  version: '1.0.1',
  description: "Work with Blender's Python API from Claude.",
  publisher: 'Blender Lab',
  line: 'uv run --directory . server/main.py',
  tools: [
    { name: 'execute_blender_code', description: 'Run Python in the open Blender file' },
    { name: 'search_api_docs', description: "Search Blender's Python documentation" },
  ],
  settings: [
    {
      key: 'port',
      kind: 'number',
      title: 'Port',
      description: "The add-on's port",
      required: false,
      default: 9876,
      min: 1,
      max: 65535,
    },
  ],
  need: { name: 'uv', label: 'uv', here: false, version: undefined, enough: true } as Need,
  downloads: true,
};

const PDF = {
  name: 'pdf-tools',
  title: 'PDF Tools',
  version: '0.11.0',
  description: 'Read, fill in and split PDF files.',
  publisher: 'Example Labs',
  line: 'node server/index.js <Folders>',
  tools: [
    { name: 'read_pdf', description: 'The text of a PDF' },
    { name: 'fill_form', description: 'Fill in a form' },
  ],
  settings: [
    {
      key: 'folders',
      kind: 'folder',
      title: 'Folders',
      description: 'Where it may read and write',
      required: true,
      multiple: true,
      default: ['${HOME}/Documents'],
    },
    {
      key: 'api_key',
      kind: 'text',
      title: 'API key',
      description: 'For reading scanned pages',
      required: true,
      secret: true,
    },
    {
      key: 'ocr',
      kind: 'switch',
      title: 'Read scanned pages',
      description: '',
      required: false,
      default: true,
    },
  ],
  need: {
    name: 'node',
    label: 'Node.js',
    wants: '>=20',
    here: true,
    version: '24.18.0',
    enough: true,
  } as Need,
  downloads: false,
};

/** The one of these two that is meant. */
type What = typeof BLENDER | typeof PDF;

/** An installed plugin as the mock's list keeps it. */
export interface MockInstalled {
  id: string;
  name: string;
  /** None: where it is already. */
  scope?: string;
  project?: string;
  extension: Obj;
}

/** What was read and may be added. */
interface Read {
  id: string;
  what: What;
  version: string;
  from: string;
  entry?: string;
}

interface SignIn {
  run: string;
  name: string;
  scope: string;
  project?: string;
  account?: string;
  state: string;
  at: number;
}

interface Reply {
  status: number;
  body: unknown;
}
const ok = (body: unknown): Reply => ({ status: 200, body });
const err = (status: number, code: string, message: string): Reply => ({
  status,
  body: { error: { code, message } },
});

export class MockDirectory {
  private connectors: Obj[] = [
    { name: 'linear', scope: 'user', host: 'mcp.linear.app', title: 'Linear', signsIn: true },
  ];
  private readonly signedIn = new Set<string>(['linear']);
  private signIn: SignIn | null = null;
  private signIns = 0;
  private read: Read | null = null;
  private readonly kept = new Map<string, { version: string; settings: Obj; secrets: string[] }>();
  private lookedAtBlender = 0;
  /** uv, which *Blender* needs, was installed meanwhile. */
  private uv = false;

  constructor(
    private readonly install: (p: MockInstalled) => void,
    private readonly installed: (name: string) => boolean,
  ) {}

  /** The entries matching every word. */
  search(words: string[]): MockOffer[] {
    return ENTRIES.filter((e) =>
      words.every((w) => `${e.name} ${e.description} ${e.publisher}`.toLowerCase().includes(w)),
    ).map(({ kind, id, name, description, publisher, worksHere }) => ({
      kind,
      id,
      name,
      description,
      publisher,
      worksHere,
    }));
  }

  configured(): Obj[] {
    return this.connectors;
  }

  private details(id: string): Reply {
    const e = ENTRIES.find((x) => x.id === id);
    if (!e) return err(404, 'entry_not_found', "Anthropic's directory has no such entry.");
    const { connector, extension, ...rest } = e;
    let more = extension;
    if (e.name === 'Blender') {
      this.lookedAtBlender ||= Date.now();
      const has = Date.now() - this.lookedAtBlender > 6000;
      more = { ...extension, ...(has ? { inApp: '1.0.1' } : {}) };
    }
    const mine = this.of(id);
    if (extension && mine && this.installed(mine.name)) {
      more = { ...more, here: { name: mine.name, version: this.kept.get(mine.name)?.version } };
    }
    return ok({
      ...rest,
      summary: e.description,
      links: { publisher: 'https://www.example.com/', privacy: 'https://www.example.com/privacy' },
      page: `https://claude.ai/directory/${e.id}`,
      ...(connector ? { connector } : { extension: more }),
    });
  }

  /** What an entry of the directory is, once it is read. */
  private of(entry: string): What | undefined {
    return [BLENDER, PDF].find((w) => ENTRIES.find((e) => e.id === entry)?.name === w.title);
  }

  private view(what: What): Obj {
    const here = what === BLENDER && this.uv ? { here: true, version: '0.11.21' } : {};
    return { ...what, need: { ...what.need, ...here } };
  }

  private startRead(what: What, version: string, from: string, entry?: string): Reply {
    this.read = { id: `ex_${what.name}`, what, version, from, entry };
    return ok(this.seen(this.read));
  }

  private seen(r: Read): Obj {
    const kept = this.installed(r.what.name) && this.kept.get(r.what.name);
    return {
      ...this.view(r.what),
      version: r.version,
      read: r.id,
      from: r.from,
      ...(r.from === 'github' ? { repository: 'example/pdf-tools' } : {}),
      ...(kept ? { replaces: { name: r.what.name, version: kept.version } } : {}),
      bytes: 5_553_493,
      files: 312,
    };
  }

  /** Add what was read, or one whose files are here to another place; with
   * no place named, a newer version goes where the older one is. */
  private add(b: Obj): Reply {
    const r = this.read;
    if (b['read'] ? b['read'] !== r?.id : !this.kept.has(String(b['name']))) {
      return err(404, 'read_gone', 'What was read is no longer held here. Get its files again.');
    }
    const what = b['read'] ? r!.what : [BLENDER, PDF].find((w) => w.name === b['name'])!;
    const version = b['read'] ? r!.version : this.kept.get(what.name)!.version;
    this.keep(what, version, b);
    const entry = ENTRIES.find((e) => e.name === what.title);
    const listed = String(entry?.extension?.['version']);
    this.install({
      id: `${what.name}@mother-claude-extensions`,
      name: what.name,
      scope: b['scope'] ? String(b['scope']) : undefined,
      project: b['project'] ? String(b['project']) : undefined,
      extension: {
        title: what.title,
        version,
        publisher: what.publisher,
        entry: b['read'] ? r!.entry : entry?.id,
        ...(version < listed ? { newer: listed } : {}),
      },
    });
    if (b['read']) this.read = null;
    return ok({
      plugin: `${what.name}@mother-claude-extensions`,
      name: what.name,
      title: what.title,
      version,
      check: { status: 'connected' },
    });
  }

  /** The settings: a secret only by its name. */
  private keep(what: What, version: string, b: Obj): void {
    const given = { ...((b['settings'] ?? {}) as Obj) };
    const had = this.kept.get(what.name)?.secrets ?? [];
    const secret = what.settings.filter((s) => 'secret' in s && s.secret).map((s) => s.key);
    const now = secret.filter((k) => given[k] || had.includes(k));
    for (const k of secret) delete given[k];
    this.kept.set(what.name, { version, settings: given, secrets: now });
  }

  route(path: string, method: string, body: unknown, q: URLSearchParams): Reply | null {
    const b = (body ?? {}) as Obj;
    const entry = /^\/plugins\/directory\/([^/]+)(\/releases)?$/.exec(path);
    if (entry && method === 'GET') {
      const id = decodeURIComponent(entry[1]);
      if (!entry[2]) return this.details(id);
      return ok({
        releases: ['0.18.2', '0.11.0', '0.10.0'].map((version) => ({
          tag: `v${version}`,
          version,
          listed: version === '0.11.0',
          files: [{ name: 'pdf-toolkit.mcpb', size: 74_521_684 }],
        })),
      });
    }
    switch (`${method} ${path}`) {
      case 'POST /plugins/connectors': {
        const e = ENTRIES.find((x) => x.id === b['id'])!;
        const signsIn = e.connector!['signsIn'] === true;
        this.connectors = [
          ...this.connectors,
          {
            name: e.id,
            scope: b['scope'] ?? 'user',
            project: b['project'],
            host: `mcp.${e.id}.com`,
            entry: e.id,
            title: e.name,
            signsIn,
          },
        ];
        if (!signsIn) this.signedIn.add(e.id);
        return ok({ name: e.id, title: e.name, signsIn });
      }
      case 'POST /plugins/connectors/remove':
        this.connectors = this.connectors.filter((c) => c['name'] !== b['name']);
        return ok({ ok: true });
      case 'POST /plugins/connectors/check':
        return ok({
          status: this.signedIn.has(String(b['name'])) ? 'connected' : 'needsSignIn',
        });
      case 'POST /plugins/connectors/sign-in': {
        const open = this.signIn && ['starting', 'waiting'].includes(this.signIn.state);
        if (open && this.signIn!.name !== b['name']) {
          return err(409, 'sign_in_running', 'Another connector is being signed in to.');
        }
        this.signIn = {
          run: `si_${++this.signIns}`,
          name: String(b['name']),
          scope: String(b['scope'] ?? 'user'),
          ...(b['project'] ? { project: String(b['project']) } : {}),
          ...(b['account'] ? { account: String(b['account']) } : {}),
          state: 'starting',
          at: Date.now(),
        };
        return ok(this.signIn);
      }
      case 'GET /plugins/connectors/sign-in': {
        const s = this.signIn;
        const since = s ? Date.now() - s.at : 0;
        if (s && s.state !== 'stopped') s.state = since > 6000 ? 'done' : 'waiting';
        if (s?.state === 'done') this.signedIn.add(s.name);
        return ok({
          signIn: s && { ...s, link: `https://auth.example.com/authorize?for=${s.name}` },
        });
      }
      case 'DELETE /plugins/connectors/sign-in':
        if (this.signIn) this.signIn.state = 'stopped';
        return ok({ signIn: this.signIn });
      case 'POST /plugins/extensions/read':
        return b['from'] === 'claudeApp'
          ? this.startRead(BLENDER, BLENDER.version, 'claudeApp', String(b['id']))
          : this.startRead(PDF, String(b['tag']).replace('v', ''), 'github', String(b['id']));
      case 'POST /plugins/extensions/file':
        return this.startRead(PDF, PDF.version, 'file');
      case 'GET /plugins/extensions/read':
        return ok({ progress: { unpacking: false, bytes: 31_000_000, total: 74_521_684 } });
      case 'POST /plugins/extensions':
        return this.add(b);
    }
    if (path.startsWith('/plugins/extensions/read/')) {
      if (method === 'DELETE') return ok({ ok: true });
      this.uv = true;
      return this.read ? ok(this.seen(this.read)) : err(404, 'read_gone', 'Get its files again.');
    }
    const one = /^\/plugins\/extensions\/([^/]+)$/.exec(path);
    if (!one) return null;
    const what = [BLENDER, PDF].find((x) => x.name === one[1]);
    const kept = what && this.kept.get(what.name);
    if (!what || !kept) {
      return err(404, 'extension_not_found', 'There is no such extension here any more.');
    }
    if (q.get('again')) this.uv = true;
    if (method === 'PUT') {
      this.keep(what, kept.version, b);
      return ok({ ok: true, check: { status: 'connected' } });
    }
    return ok({
      ...this.view(what),
      version: kept.version,
      values: kept.settings,
      secrets: kept.secrets,
      installed: this.installed(what.name),
    });
  }
}
