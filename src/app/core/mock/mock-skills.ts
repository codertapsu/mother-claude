// Dev-only: skills for `?mock=1` (docs/SKILLS.md): the Skills page
// (`/api/skills*`) and a session's own on its Info tab
// (`/api/sessions/{id}/skills*`). Mirrors the server: reading a source holds
// what was found, adding writes it where asked (`409 skill_exists` until
// `replace`), each change can be undone, and a running session gets its first
// own skill when its turn ends. Never bundled in production builds.

const MIN = 60_000;
const DAY = 24 * 60 * MIN;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function err(status: number, code: string, message: string): Response {
  return json({ error: { code, message } }, status);
}

interface MockFile {
  path: string;
  text: string | null;
  bytes: number;
}

interface MockSkill {
  name: string;
  description: string;
  files: MockFile[];
  notes: { about: string; items?: string[] }[];
  byItself?: boolean;
  linked?: string;
  changedAt: number;
  /** Its folder in what it was read from. */
  at?: string;
}

interface Place {
  level: string;
  session?: string;
  project?: string;
  account?: string;
}

/** One place's key in the store. */
const key = (p: Place): string =>
  p.level === 'session'
    ? `s:${p.session}`
    : p.level === 'project'
      ? `p:${p.project}`
      : `e:${p.account ?? 'default'}`;

const text = (name: string, description: string, body: string, more = '') =>
  `---\nname: ${name}\ndescription: ${description}\n${more}---\n\n${body}\n`;

function skill(
  name: string,
  description: string,
  body: string,
  changedAt: number,
  more: Partial<MockSkill> & { front?: string; others?: MockFile[] } = {},
): MockSkill {
  const { front, others, ...rest } = more;
  const md = text(name, description, body, front);
  return {
    name,
    description,
    files: [{ path: 'SKILL.md', text: md, bytes: md.length }, ...(others ?? [])],
    notes: [],
    changedAt,
    ...rest,
  };
}

/** What anthropics/skills holds, as the demo's GitHub answers. */
function repository(now: number): MockSkill[] {
  return [
    skill('docx', 'Create, read and edit Word documents.', '# Word documents\n\n…', now, {
      notes: [{ about: 'programs', items: ['scripts/pack.py', 'scripts/unpack.py'] }],
      others: [
        { path: 'scripts/pack.py', text: 'import zipfile\n', bytes: 1840 },
        { path: 'scripts/unpack.py', text: 'import zipfile\n', bytes: 1210 },
      ],
    }),
    skill('pdf', 'Read, fill in, merge and split PDF files.', '# PDF\n\n…', now, {
      front: 'allowed-tools: Read, Bash(python3 *)\n',
      notes: [
        { about: 'tools', items: ['Read', 'Bash(python3 *)'] },
        { about: 'programs', items: ['scripts/fill_form.py'] },
      ],
      others: [
        { path: 'forms.md', text: '# Forms\n\nHow to fill in a form.\n', bytes: 4210 },
        { path: 'scripts/fill_form.py', text: 'print("filled")\n', bytes: 2980 },
        { path: 'examples/form.pdf', text: null, bytes: 48_200 },
      ],
    }),
    skill('brand-guidelines', "Apply your brand's colours and fonts.", '# Brand\n\n…', now),
    skill('webapp-testing', 'Test a local web app in a real browser.', '# Testing\n\n…', now, {
      notes: [
        { about: 'runs', items: ['node --version'] },
        { about: 'programs', items: ['scripts/with_server.py'] },
      ],
      others: [{ path: 'scripts/with_server.py', text: 'print()\n', bytes: 3300 }],
    }),
  ];
}

export interface MockSkillsHost {
  changed(): void;
  /** Every project's folder. */
  projects(): string[];
  /** The session: its project's folder, and how it runs. */
  session(id: string):
    | {
        name: string;
        projectName: string;
        cwd: string;
        live: boolean;
        owned: boolean;
        busy: boolean;
      }
    | undefined;
}

export class MockSkills {
  private readonly at = new Map<string, MockSkill[]>();
  private readonly reads = new Map<string, MockSkill[]>();
  private changes: {
    id: string;
    at: number;
    what: string;
    name: string;
    place: Place;
    from?: Place;
    undoneAt?: number;
    before: Map<string, MockSkill[]>;
  }[] = [];
  /** Sessions whose first own skill waits for their turn's end. */
  private readonly waits = new Set<string>();
  private n = 0;

  constructor(
    private readonly mayChange: boolean,
    now: number,
    private readonly host: MockSkillsHost,
    seed: { project: string; session: string },
  ) {
    this.at.set('e:default', [
      skill(
        'find-skills',
        'Helps find and add skills when you ask “is there a skill for…”.',
        '# Find skills\n\n…',
        now - 90 * DAY,
        { linked: '/Users/you/.agents/skills/find-skills' },
      ),
      skill(
        'release-notes',
        'Writes release notes from the commits since the last tag. Use it when asked for release notes.',
        'Read the commits since the last tag and sort them by what a user notices.',
        now - 3 * DAY,
      ),
    ]);
    this.at.set(`p:${seed.project}`, [
      skill(
        'deploy',
        'Deploys the site to staging or production.',
        'Run the checks first, then `npm run deploy`.',
        now - 12 * DAY,
        { byItself: false, front: 'disable-model-invocation: true\n' },
      ),
    ]);
    this.at.set(`s:${seed.session}`, [
      skill(
        'interview-notes',
        'Turns the notes of a customer interview into findings.',
        'One finding each: what they said, what it means, how sure we are.',
        now - 40 * MIN,
      ),
    ]);
    this.changes = [
      {
        id: 'chg-1',
        at: now - 40 * MIN,
        what: 'added',
        name: 'interview-notes',
        place: { level: 'session', session: seed.session },
        before: new Map([[`s:${seed.session}`, []]]),
      },
      {
        id: 'chg-2',
        at: now - 3 * DAY,
        what: 'moved',
        name: 'release-notes',
        place: { level: 'everywhere', account: 'default' },
        from: { level: 'project', project: seed.project },
        before: new Map(),
        undoneAt: undefined,
      },
    ];
  }

  private row(p: Place, s: MockSkill) {
    const own = p.level === 'session' ? this.host.session(p.session ?? '') : undefined;
    return {
      name: s.name,
      command: p.level === 'session' ? `/session:${s.name}` : `/${s.name}`,
      description: s.description,
      files: s.files.length,
      bytes: s.files.reduce((n, f) => n + f.bytes, 0),
      changedAt: s.changedAt,
      byItself: s.byItself !== false,
      byHand: true,
      ...(s.linked ? { linked: s.linked } : {}),
      ...(own?.live ? { loaded: !this.waits.has(p.session ?? '') } : {}),
    };
  }

  private rows(p: Place) {
    return (this.at.get(key(p)) ?? []).map((s) => this.row(p, s));
  }

  private look(s: MockSkill, command: string) {
    return {
      name: s.name,
      command,
      description: s.description,
      byItself: s.byItself !== false,
      byHand: true,
      text: s.files[0].text,
      files: s.files.map((f) => ({ path: f.path, bytes: f.bytes, text: f.text !== null })),
      bytes: s.files.reduce((n, f) => n + f.bytes, 0),
      notes: s.notes,
      rev: `${s.name}-${s.changedAt}`,
      ...(s.linked ? { linked: s.linked } : {}),
    };
  }

  private overview() {
    const of = (prefix: string) =>
      [...this.at].filter(([k, l]) => k.startsWith(prefix) && l.length);
    return {
      everywhere: [
        {
          place: { level: 'everywhere', account: 'default' },
          account: 'default',
          accountName: 'Default',
          folder: '/Users/you/.claude/skills',
          skills: this.rows({ level: 'everywhere' }),
          synced: 12,
        },
      ],
      projects: of('p:').map(([k]) => {
        const project = k.slice(2);
        const place = { level: 'project', project };
        return { place, project, name: project.split('/').pop(), skills: this.rows(place) };
      }),
      sessions: of('s:').map(([k]) => {
        const session = k.slice(2);
        const s = this.host.session(session);
        const place = { level: 'session', session };
        return {
          place,
          session,
          name: s?.name,
          projectName: s?.projectName,
          live: s?.live === true,
          skills: this.rows(place),
        };
      }),
      folders: this.host.projects(),
      changes: this.changes.map(({ id, at, what, name, place, from, undoneAt }) => ({
        id,
        at,
        what,
        name,
        place,
        from,
        undoneAt,
      })),
    };
  }

  private change(what: string, name: string, place: Place, from?: Place) {
    this.n += 1;
    const id = `chg-new-${this.n}`;
    const touched = [place, ...(from ? [from] : [])].map(key);
    const before = new Map(touched.map((k) => [k, [...(this.at.get(k) ?? [])]]));
    this.changes = [{ id, at: Date.now(), what, name, place, from, before }, ...this.changes];
    return id;
  }

  private done(id: string, what: string, name: string, place: Place): Response {
    this.host.changed();
    const loading = place.level === 'session' ? this.loading(place.session ?? '') : undefined;
    return json({ change: id, what, name, place, ...(loading ? { loading } : {}) });
  }

  private loading(session: string) {
    if (!(this.at.get(`s:${session}`) ?? []).length) return null;
    const s = this.host.session(session);
    if (!s?.live) return { state: 'whenContinued' };
    if (this.waits.has(session) && !s.busy) this.waits.delete(session);
    return { state: this.waits.has(session) ? 'afterTurn' : 'loaded' };
  }

  private put(place: Place, s: MockSkill): void {
    const k = key(place);
    const session = place.session ?? '';
    if (place.level === 'session' && !this.at.get(k)?.length && this.host.session(session)?.busy) {
      this.waits.add(session);
    }
    const others = (this.at.get(k) ?? []).filter((x) => x.name !== s.name);
    const all = [...others, s].sort((a, b) => a.name.localeCompare(b.name));
    this.at.set(k, all);
  }

  private take(place: Place, name: string): void {
    this.at.set(
      key(place),
      (this.at.get(key(place)) ?? []).filter((x) => x.name !== name),
    );
  }

  private hold(skills: MockSkill[]): Response {
    this.n += 1;
    const read = `rd_${this.n}`;
    this.reads.set(read, skills);
    return json({
      read,
      more: 0,
      skills: skills.map((s, index) => ({
        index,
        name: s.name,
        at: s.at ?? `skills/${s.name}`,
        description: s.description,
        files: s.files.length,
        bytes: s.files.reduce((n, f) => n + f.bytes, 0),
      })),
    });
  }

  private readSource(b: Record<string, unknown>): Response {
    const now = Date.now();
    switch (b['from']) {
      case 'github': {
        const link = String(b['link'] ?? '');
        if (!/[\w-]+\/[\w.-]+/.test(link)) {
          return err(422, 'invalid_source', 'Give a GitHub address, or owner/repo.');
        }
        if (link.includes('nothing')) {
          return err(404, 'repository_not_found', 'GitHub has no public repository like that.');
        }
        const all = repository(now);
        const one = all.filter((s) => link.endsWith(`/${s.name}`));
        return this.hold(one.length ? one : all);
      }
      case 'written': {
        const [name, description] = [String(b['name']), String(b['description'])];
        return this.hold([skill(name, description, String(b['instructions']), now)]);
      }
      case 'zip':
        return this.hold([skill('from-a-zip', 'A skill you chose.', 'Do it.', now)]);
      default:
        return this.readFiles((b['files'] as { path: string; data: string }[] | undefined) ?? []);
    }
  }

  /** What was chosen: each folder with a `SKILL.md`, its files as they came. */
  private readFiles(sent: { path: string; data: string }[]): Response {
    const folders = sent
      .filter((f) => /(^|\/)skill\.md$/i.test(f.path))
      .map((f) => f.path.split('/').slice(0, -1).join('/'));
    if (!folders.length) {
      return err(
        422,
        'no_skill',
        'There is no skill in it: a skill is a folder with a file named SKILL.md.',
      );
    }
    const found = folders.map((folder) => {
      const files = sent
        .filter((f) => !folder || f.path.startsWith(`${folder}/`))
        .map((f) => {
          const bytes = Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0));
          const text = new TextDecoder().decode(bytes);
          return { path: f.path.slice(folder ? folder.length + 1 : 0), text, bytes: bytes.length };
        })
        .sort((a, b) => Number(b.path === 'SKILL.md') - Number(a.path === 'SKILL.md'));
      const said = (key: string) => new RegExp(`^${key}: (.*)$`, 'm').exec(files[0].text)?.[1];
      const name = said('name') ?? folder.split('/').pop() ?? '';
      const one = skill(name, said('description') ?? '', '', Date.now());
      return { ...one, files, at: folder };
    });
    return this.hold(found);
  }

  route(path: string, method: string, body: unknown, q: URLSearchParams): Response | null {
    if (!path.startsWith('/skills')) return null;
    const b = (body ?? {}) as Record<string, unknown>;
    if (method !== 'GET' && !this.mayChange) {
      return err(403, 'dangerous_blocked', 'Changing skills is only allowed on the computer.');
    }
    if (path === '/skills' && method === 'GET') return json(this.overview());
    if (path === '/skills/read' && method === 'POST') return this.readSource(b);
    const read = /^\/skills\/read\/([^/]+)\/(\d+)(\/file)?$/.exec(path);
    if (read && method === 'GET') {
      const s = this.reads.get(read[1])?.[Number(read[2])];
      if (!s) return err(404, 'read_gone', 'What was read is no longer held here. Read it again.');
      if (read[3]) return this.file(s, q.get('path'));
      return json({ ...this.look(s, `/${s.name}`), leftOut: [] });
    }
    const asked: Place = {
      level: q.get('level') ?? '',
      ...(q.get('session') ? { session: q.get('session')! } : {}),
      ...(q.get('project') ? { project: q.get('project')! } : {}),
      ...(q.get('account') ? { account: q.get('account')! } : {}),
    };
    const find = (p: Place, name: unknown) => this.at.get(key(p))?.find((s) => s.name === name);
    const missing = () => err(404, 'skill_not_found', 'This skill is not there any more.');
    const exists = (name: string) =>
      err(409, 'skill_exists', `There is already a skill named ${name} there.`);
    if (method === 'GET') {
      const s = find(asked, q.get('name'));
      if (!s) return missing();
      if (path === '/skills/skill') return json(this.look(s, this.row(asked, s).command));
      if (path === '/skills/file') return this.file(s, q.get('path'));
      if (path === '/skills/files') {
        return json({
          name: s.name,
          files: s.files.map((f) => ({ path: f.path, data: btoa('x') })),
        });
      }
      return null;
    }
    if (path === '/skills' && method === 'POST') {
      const s = this.reads.get(String(b['read']))?.[Number(b['index'] ?? 0)];
      const [name, place] = [String(b['name']), b['place'] as Place];
      if (!s) return err(404, 'read_gone', 'What was read is no longer held here. Read it again.');
      if (!/^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/.test(name)) {
        return err(
          422,
          'invalid_name',
          "A skill's name has lower-case letters, digits and hyphens.",
        );
      }
      const there = find(place, name);
      if (there && b['replace'] !== true) return exists(name);
      const what = there ? 'replaced' : 'added';
      const id = this.change(what, name, place);
      this.put(place, { ...s, name, changedAt: Date.now() });
      return this.done(id, what, name, place);
    }
    if (path === '/skills/skill' && method === 'PUT') {
      const [name, place] = [String(b['name']), b['place'] as Place];
      const s = find(place, name);
      if (!s) return missing();
      if (b['rev'] !== `${s.name}-${s.changedAt}`) {
        return err(409, 'skill_changed', 'The skill changed since you opened it.');
      }
      const id = this.change('edited', name, place);
      const md = String(b['text']);
      const files = [{ path: 'SKILL.md', text: md, bytes: md.length }, ...s.files.slice(1)];
      const description = /^description: (.*)$/m.exec(md)?.[1] ?? s.description;
      this.put(place, { ...s, files, description, changedAt: Date.now() });
      return this.done(id, 'edited', name, place);
    }
    if (path === '/skills/move' && method === 'POST') {
      const [name, from, to] = [String(b['name']), b['from'] as Place, b['to'] as Place];
      const s = find(from, name);
      if (!s) return missing();
      if (find(to, name) && b['replace'] !== true) return exists(name);
      const what = b['keep'] === true ? 'copied' : 'moved';
      const id = this.change(what, name, to, from);
      this.put(to, { ...s, linked: undefined });
      if (what === 'moved') this.take(from, name);
      return this.done(id, what, name, to);
    }
    if (path === '/skills/remove' && method === 'POST') {
      const [name, place] = [String(b['name']), b['place'] as Place];
      if (!find(place, name)) return missing();
      const id = this.change('removed', name, place);
      this.take(place, name);
      return this.done(id, 'removed', name, place);
    }
    if (path === '/skills/undo' && method === 'POST') {
      const c = this.changes.find((x) => x.id === b['change']);
      if (!c) return err(409, 'undo_gone', 'That change can no longer be undone.');
      if (c.undoneAt) return err(409, 'already_undone', 'That change was already undone.');
      for (const [k, skills] of c.before) this.at.set(k, skills);
      c.undoneAt = Date.now();
      return this.done(c.id, c.what, c.name, c.place);
    }
    return null;
  }

  private file(s: MockSkill, path: string | null): Response {
    const f = s.files.find((x) => x.path === path);
    return f
      ? json({ path: f.path, bytes: f.bytes, text: f.text })
      : err(404, 'file_not_found', 'The skill has no such file any more.');
  }

  /** A session's own: `sub` is what follows `/sessions/{id}/`. */
  routeSession(id: string, sub: string, method: string): Response | null {
    if (sub !== 'skills' && !(sub === 'skills/load' && method === 'POST')) return null;
    if (sub === 'skills/load') this.waits.delete(id);
    const s = this.host.session(id);
    if (!s) return err(404, 'session_not_found', `No session ${id}.`);
    const can = s.owned || !s.live;
    const own = { level: 'session', session: id };
    const project = { level: 'project', project: s.cwd };
    return json({
      own: {
        place: own,
        can,
        why: can
          ? null
          : 'This session runs outside Mother Claude, where nothing can be added to it alone. Add the skill to its project, or continue the session here first.',
        loading: this.loading(id),
        skills: this.rows(own),
      },
      project: { place: project, project: s.cwd, name: s.projectName, skills: this.rows(project) },
      everywhere: this.overview().everywhere[0],
    });
  }
}
