import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { provideRouter } from '@angular/router';

import { FolderPickerService } from '../../core/folder-picker.service';
import {
  FakeBackend,
  asDesktop,
  flush,
  serveAccounts,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { MOCK_ACCOUNT_WORK, MOCK_MODELS, buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { MachinesService } from '../../core/machines.service';
import { RoleModels } from '../../core/role-models';
import { StartTeamBody, TeamView, TemplateEntry } from '../../core/teams';
import { pairedMachines, remoteSession } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { RemoteSessionsService } from '../../core/remote-sessions.service';
import { ViewportService } from '../../core/viewport.service';
import { PEER2_ID } from '../../core/mock/remote.testing';
import { PEER_ID, machinesView, peer } from '../machines/machines.testing';
import { StartTeamSheetComponent } from './start-team-sheet.component';
import { TemplateEditor } from './template-editor';
import { TemplateSheetComponent } from './template-sheet.component';

const ok = { errors: [], warnings: [] };

/** A template with a folder besides the project, and an optional one. */
const appAndApi: TemplateEntry = {
  id: 'app-and-api',
  name: 'App and API',
  builtin: false,
  report: ok,
  folders: [
    { id: 'api', title: 'The API', description: 'The service the app talks to' },
    { id: 'docs', title: 'Documentation', optional: true },
  ],
  roles: [
    { id: 'lead', title: 'Lead', lead: true, addFolders: ['api', 'docs'] },
    { id: 'frontend', title: 'Frontend' },
    { id: 'backend', title: 'Backend', folder: 'api', worktree: true },
  ],
};

const plain: TemplateEntry = {
  id: 'research',
  name: 'Research',
  builtin: true,
  report: ok,
  roles: [{ id: 'lead', title: 'Lead', lead: true }],
};

const PROXY = `/machines/${PEER_ID}/proxy`;

describe('StartTeamSheetComponent', () => {
  let backend: FakeBackend;
  /** What is set for new teams. */
  let spreadTeams = false;
  let fixture: ComponentFixture<StartTeamSheetComponent>;
  let picked: (string | undefined)[];

  beforeEach(() => {
    backend = new FakeBackend();
    picked = [];
    useFakeServer(backend, [
      provideRouter([]),
      {
        provide: FolderPickerService,
        useValue: {
          available: () => true,
          pick: async (start?: string) => {
            picked.push(start);
            return '/Users/me/dev/picked';
          },
        },
      },
    ]);
    backend.routes.set('/projects', () => ({
      status: 200,
      body: {
        projects: [
          { name: 'shop', path: '/Users/me/dev/shop', lastActivityAt: 5 },
          { name: 'old', path: '/Users/me/old/thing', lastActivityAt: 1 },
        ],
      },
    }));
    backend.routes.set('/machines', () => ({
      status: 200,
      body: machinesView({ enabled: true, peers: [peer()] }),
    }));
    backend.routes.set(`${PROXY}/projects`, () => ({
      status: 200,
      body: { projects: [{ name: 'api', path: 'D:\\dev\\api', lastActivityAt: 3 }] },
    }));
    backend.routes.set('/teams', () => ({
      status: 201,
      body: { id: 'tm_aaaaaaaaaaaa' } as TeamView,
    }));
    backend.routes.set('/capacity', () => ({ status: 200, body: { settings: { spreadTeams } } }));
    backend.routes.set('/defaults', () => ({
      status: 200,
      body: { models: MOCK_MODELS, modelsRead: true },
    }));
    spreadTeams = false;
    localStorage.removeItem('mc.teams.spread');
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async (templates: TemplateEntry[] = [appAndApi, plain]) => {
    fixture = TestBed.createComponent(StartTeamSheetComponent);
    fixture.componentRef.setInput('templates', templates);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const el = () => fixture.nativeElement as HTMLElement;
  const type = async (selector: string, value: string) => {
    const input = el().querySelector(selector) as HTMLInputElement;
    expect(input, selector).not.toBeNull();
    input.value = value;
    input.dispatchEvent(new Event('input'));
    await settle();
  };
  /** Choose the option of a `<select name>` whose text starts with `label`. */
  const choose = async (name: string, label: string) => {
    const s = el().querySelector(`select[name="${name}"]`) as HTMLSelectElement;
    expect(s, name).not.toBeNull();
    const option = [...s.options].find((o) => text(o).startsWith(label));
    expect(option, `${name}: ${label}`).toBeDefined();
    s.value = option?.value ?? '';
    s.dispatchEvent(new Event('change'));
    await settle();
  };
  const button = (label: string) =>
    [...el().querySelectorAll('button')].find((b) => text(b) === label) as HTMLButtonElement;
  const submit = () => el().querySelector('button[type="submit"]') as HTMLButtonElement;

  it("asks where each of the template's folders is, here or on a paired computer", async () => {
    asDesktop();
    await render();
    await choose('project', 'shop');
    const slots = [...el().querySelectorAll('.slot')].map((s) => text(s));
    expect(slots[0]).toContain('The API');
    expect(slots[0]).toContain('Backend works here · Lead uses it');
    expect(slots[0]).toContain('The service the app talks to');
    expect(slots[1]).toContain('Documentation');
    expect(slots[1]).toContain('optional');
    // The role says where it works.
    expect(text(el().querySelector('.roles'))).toContain('works in The API');
    // A folder the template needs is not optional.
    expect(text(el())).toContain('Say where The API is to start the team.');
    expect(submit().disabled).toBe(true);

    // On this computer: its projects are offered, and the picker fills it.
    const offered = [...el().querySelectorAll('#team-folders-api option')].map((o) =>
      o.getAttribute('value'),
    );
    expect(offered).toEqual(['/Users/me/dev/shop', '/Users/me/old/thing']);
    const slot = el().querySelectorAll('.slot')[0];
    const pick = [...slot.querySelectorAll('button')].find((b) => text(b) === 'Choose…');
    pick?.click();
    await settle();
    expect((el().querySelector('input[name="folder-api"]') as HTMLInputElement).value).toBe(
      '/Users/me/dev/picked',
    );
    expect(submit().disabled).toBe(false);

    // On the paired computer: that computer's projects, through its proxy,
    // and no picker (it is not this computer's folder).
    await choose('where-api', 'DESKTOP-PC');
    expect(backend.calls).toContain(`GET ${PROXY}/projects`);
    expect((el().querySelector('input[name="folder-api"]') as HTMLInputElement).value).toBe('');
    expect(
      [...el().querySelectorAll('#team-folders-api option')].map((o) => o.getAttribute('value')),
    ).toEqual(['D:\\dev\\api']);
    expect(
      [...el().querySelectorAll('.slot')[0].querySelectorAll('button')].some(
        (b) => text(b) === 'Choose…',
      ),
    ).toBe(false);
    await type('input[name="folder-api"]', 'D:\\dev\\api');
    expect(text(el())).toContain('A role whose folder is on another computer works there');

    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'app-and-api',
      folders: { api: { path: 'D:\\dev\\api', machine: PEER_ID } },
    });
  });

  describe('for a team that works for another', () => {
    const leader = {
      id: 'tm_shop',
      label: 'shop',
      project: '/Users/me/dev/shop',
      stopped: false,
      teamSlots: [
        {
          id: 'pay',
          title: 'Payments',
          description: 'Cards.',
          template: 'research',
          owns: ['src/pay/**'],
        },
        { id: 'map', title: 'Map', template: 'app-and-api', mount: 'apps/map' },
      ],
    } as unknown as TeamView;
    const led = { ...leader, id: 'tm_led', label: 'led', ledBy: { team: 'tm_shop' } };
    const copy = {
      project: leader.project,
      path: '/Users/me/dev/shop-pay',
      parent: '/Users/me/dev',
      name: 'shop-pay',
      exists: false,
      branch: 'main',
      files: 1204,
      needsBytes: 40_000_000,
      freeBytes: 90_000_000_000,
      fits: true,
      carried: ['.env'],
      carriedCount: 1,
      ignoredBytes: 700_000_000,
      uncommitted: 1,
    };
    let starts: unknown[];
    let copies: { dryRun?: boolean }[];

    beforeEach(() => {
      starts = [];
      copies = [];
      backend.routes.set('/teams', (method, body) => {
        if (method === 'GET') return { status: 200, body: { teams: [leader, led] } };
        starts.push(body);
        return { status: 201, body: { id: 'tm_aaaaaaaaaaaa' } };
      });
      backend.routes.set('/teams/copies', (_m, body) => {
        const asked = body as { dryRun?: boolean; name?: string };
        copies.push(asked);
        return asked.dryRun
          ? { status: 200, body: { ...copy, exists: asked.name === 'taken' } }
          : { status: 201, body: { path: copy.path, name: copy.name, copyOf: copy.project } };
      });
    });
    /** Past the moment the copy's fields are left alone. */
    const looked = async () => {
      await new Promise((r) => setTimeout(r, 350));
      await settle();
    };

    it('makes the copy as it starts, once for a start that is refused', async () => {
      asDesktop();
      await render();
      // Only a team that works for none may lead one.
      const leaders = [...el().querySelectorAll('select[name="led-by"] option')].map((o) =>
        text(o),
      );
      expect(leaders).toEqual(['None: it works on its own', 'shop — /Users/me/dev/shop']);
      expect(el().querySelector('select[name="project"]')).not.toBeNull();
      const asked = () => el().querySelectorAll('fieldset.approver').length;
      expect(asked()).toBe(2);
      await choose('led-by', 'shop');
      await looked();
      // Its goals come from that team: nothing is asked about them here, and
      // how the team works says who answers and where the work goes.
      expect(asked()).toBe(0);
      expect(text(el())).toContain('Leave it empty: the lead of shop gives it its goals.');
      const who = [...el().querySelectorAll('mc-team-journey .who')].map((w) => text(w));
      expect([who[0], who[2], who[who.length - 1]]).toEqual([
        'The lead of shop',
        'The lead of shop',
        'Mother Claude',
      ]);
      // Its first part nobody works on, with its template and its files, in
      // a copy: no project to choose.
      expect(text(el().querySelector('mc-start-link'))).toContain('Cards.');
      expect((el().querySelector('[name="template"]') as HTMLSelectElement).value).toBe('research');
      expect(el().querySelector('select[name="project"]')).toBeNull();
      const facts = [...el().querySelectorAll('mc-start-link .facts li')].map((l) => text(l));
      expect(facts).toEqual([
        '1204 files of main, 38 MB; 84 GB is free there.',
        'What git ignores there is not copied (668 MB): its roles install their own dependencies.',
        'These ignored files come along (.worktreeinclude): .env',
        'What nobody committed there stays behind.',
      ]);
      await type('input[name="copy-name"]', 'taken');
      await looked();
      expect(text(el())).toContain('exists already: give the copy another name');
      expect(submit().disabled).toBe(true);
      await type('input[name="copy-name"]', 'shop-pay');
      await looked();
      expect(submit().disabled).toBe(false);

      // Refused after the copy was made: the next start uses it.
      const made = () => copies.filter((c) => !c.dryRun);
      const start = backend.routes.get('/teams');
      backend.routes.set('/teams', (method) =>
        method === 'GET'
          ? { status: 200, body: { teams: [leader] } }
          : { status: 409, body: { error: { code: 'too_many_teams', message: 'Too many.' } } },
      );
      submit().click();
      await settle();
      expect(text(el())).toContain('Too many.');
      expect(text(el())).toContain('The copy is made: /Users/me/dev/shop-pay.');
      backend.routes.set('/teams', start ?? (() => ({ status: 500, body: {} })));
      submit().click();
      await settle();
      expect(made()).toEqual([
        { project: leader.project, parent: '/Users/me/dev', name: 'shop-pay' },
      ]);
      expect(starts).toEqual([
        {
          project: copy.path,
          template: 'research',
          ledBy: { team: 'tm_shop', plans: 'lead', owns: ['src/pay/**'], slot: 'pay' },
        },
      ]);
    });

    it('starts in a folder you choose, and only the desktop makes a copy', async () => {
      TestBed.inject(ViewportService).phone.set(true);
      await render();
      await choose('led-by', 'shop');
      await choose('slot', 'Map');
      const place = (v: string) => el().querySelector(`input[value="${v}"]`) as HTMLInputElement;
      expect([place('copy').disabled, place('folder').checked]).toEqual([true, true]);
      expect(text(el())).toContain('can make the copy.');
      await choose('project', 'old');
      // Where its part says its repository belongs, unless you say otherwise.
      const mount = el().querySelector('input[name="mount"]') as HTMLInputElement;
      expect(mount.value).toBe('apps/map');
      mount.value = 'maps';
      mount.dispatchEvent(new Event('input'));
      (el().querySelector('input[name="link-plans"][value="user"]') as HTMLInputElement).click();
      await choose('template', 'Research');
      expect(submit().disabled).toBe(false);
      submit().click();
      await settle();
      expect(copies).toEqual([]);
      expect(starts).toEqual([
        {
          project: '/Users/me/old/thing',
          template: 'research',
          ledBy: { team: 'tm_shop', plans: 'user', owns: [], mount: 'maps', slot: 'map' },
        },
      ]);
    });
  });

  it('says where each check runs, and asks which computer when several fit', async () => {
    asDesktop();
    const everywhere: TemplateEntry = {
      ...plain,
      id: 'both',
      name: 'Both systems',
      builtin: false,
      integration: {
        gateRunner: 'auto',
        gate: 'npm test',
        checks: [
          { id: 'mac', title: 'On macOS', cmd: 'npm test', machine: 'os:macos' },
          { id: 'win', title: 'On Windows', cmd: 'npm run win', machine: 'os:windows' },
          { id: 'here', cmd: 'npm run lint' },
        ],
      },
    };
    const linux: TemplateEntry = {
      ...everywhere,
      id: 'linux',
      name: 'On Linux',
      integration: {
        gateRunner: 'auto',
        checks: [{ id: 'l', cmd: 'make', machine: 'os:linux' }],
      },
    };
    const rows = () => [...el().querySelectorAll('.checks-on .slot')].map((x) => text(x));
    // One computer of each system: said, nothing to choose.
    await render([everywhere, linux]);
    await choose('project', 'shop');
    expect(rows().length).toBe(2);
    expect(rows()[0]).toMatch(/^On macOS npm test ?This \w+$/);
    expect(rows()[1]).toMatch(/^On Windows npm run win ?DESKTOP-PC$/);
    expect(submit().disabled).toBe(false);
    // None of that system: it cannot start, and says why.
    await choose('template', 'On Linux');
    expect(rows()[0]).toContain('It names any Linux computer, and none is paired with this one');
    expect(submit().disabled).toBe(true);
    fixture.destroy();

    // Two Windows computers: the person says which.
    const laptop = peer({ id: 'e'.repeat(32), name: 'Laptop', online: false });
    backend.routes.set('/machines', () => ({
      status: 200,
      body: machinesView({ enabled: true, peers: [peer(), laptop] }),
    }));
    const asked: unknown[] = [];
    backend.routes.set('/teams', (method, body) => {
      if (method === 'GET') return { status: 200, body: { teams: [] } };
      asked.push(body);
      const accepted = !!(body as { acceptCommand?: string }).acceptCommand;
      return accepted
        ? { status: 201, body: { id: 'tm_aaaaaaaaaaaa' } }
        : {
            status: 409,
            body: {
              error: {
                code: 'confirm_command',
                message: 'Confirm them.',
                command: 'npm test',
                sha256: 'f'.repeat(64),
              },
            },
          };
    });
    await render([everywhere]);
    await choose('project', 'shop');
    expect(submit().disabled).toBe(true);
    await choose('check-on-win', 'Laptop (off now)');
    expect(submit().disabled).toBe(false);
    submit().click();
    await settle();
    button('Run it and start the team').click();
    await settle();
    const machines = { win: 'e'.repeat(32) };
    expect(asked).toEqual([
      { project: '/Users/me/dev/shop', template: 'both', checkMachines: machines },
      {
        project: '/Users/me/dev/shop',
        template: 'both',
        checkMachines: machines,
        acceptCommand: 'f'.repeat(64),
      },
    ]);
  });

  it('starts the brief from an example, shows how the team works, and opens on a preset', async () => {
    asDesktop();
    const research: TemplateEntry = {
      ...plain,
      category: 'research',
      description: 'A lead and a researcher.',
      approvals: { plan: 'user' },
      examples: [
        {
          title: 'Market scan',
          setup: 'An empty folder.',
          brief: 'Scan the market.',
          outcome: 'A report.',
        },
        { title: 'Competitors', brief: 'List the competitors.' },
      ],
    };
    await render([appAndApi, research]);
    // The built-ins by what they are for, then yours.
    const groups = [...el().querySelectorAll('select[name="template"] optgroup')].map((g) =>
      g.getAttribute('label'),
    );
    expect(groups).toEqual(['Research & data', 'Your templates']);
    await choose('template', 'Research');
    expect(text(el())).toContain('A lead and a researcher.');
    const brief = () => el().querySelector('textarea[name="brief"]') as HTMLTextAreaElement;
    const examples = () => [...el().querySelectorAll('button[name="example"]')] as HTMLElement[];
    expect(examples().map((b) => text(b))).toEqual(['Market scan', 'Competitors']);
    examples()[0].click();
    await settle();
    expect(brief().value).toBe('Scan the market.');
    expect(examples()[0].getAttribute('aria-pressed')).toBe('true');
    const notes = [...el().querySelectorAll('.example-note')].map((n) => text(n));
    expect(notes).toEqual(['Before you start: An empty folder.', 'What comes out: A report.']);
    // Another example replaces an example without asking; your own words
    // only once you say so.
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(false);
    examples()[1].click();
    await settle();
    expect(ask).not.toHaveBeenCalled();
    expect(brief().value).toBe('List the competitors.');
    await type('textarea[name="brief"]', 'My own words.');
    expect(el().querySelector('.example-note')).toBeNull();
    examples()[0].click();
    await settle();
    expect(ask).toHaveBeenCalledWith('Replace the brief you wrote with the example “Market scan”?');
    expect(brief().value).toBe('My own words.');
    ask.mockReturnValue(true);
    examples()[0].click();
    await settle();
    expect(brief().value).toBe('Scan the market.');
    // How this team works follows who approves the plan.
    const approval = () =>
      [...el().querySelectorAll('mc-team-journey .station')].find(
        (st) => text(st.querySelector('.head strong')) === 'Plan approval',
      );
    expect(text(approval()?.querySelector('.who'))).toBe('You');
    (el().querySelector('input[name="plan-approver"][value="lead"]') as HTMLInputElement).click();
    await settle();
    expect(text(approval()?.querySelector('.who'))).toBe('Lead');

    // Opened from a template's example: that template and that brief.
    await choose('template', 'App and API');
    fixture.componentRef.setInput('preset', { template: 'research', brief: 'From the page.' });
    await settle();
    expect((el().querySelector('select[name="template"]') as HTMLSelectElement).value).toBe(
      'research',
    );
    expect(brief().value).toBe('From the page.');
    await choose('project', 'shop');
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual(
      expect.objectContaining({ template: 'research', brief: 'From the page.' }),
    );
  });

  it('makes a new project on the desktop and starts the team in it', async () => {
    asDesktop();
    backend.routes.set('/teams/projects', (_m, body) => {
      const name = (body as { name: string }).name;
      if (name === 'shop') {
        return {
          status: 409,
          body: { error: { code: 'folder_exists', message: 'There is a folder by that name.' } },
        };
      }
      return {
        status: 201,
        body: { path: `/Users/me/dev/${name}`, name, commit: 'a'.repeat(40) },
      };
    });
    await render([plain]);
    button('New project…').click();
    await settle();
    // It offers the folder the latest project is in.
    const parent = el().querySelector('input[name="newParent"]') as HTMLInputElement;
    expect(parent.value).toBe('/Users/me/dev');
    const make = button('Make the folder');
    expect(make.disabled).toBe(true);
    await type('input[name="newName"]', 'a/b');
    expect(text(el().querySelector('.new-project'))).toContain('it is not a path');
    expect(make.disabled).toBe(true);
    await type('input[name="newName"]', 'CON');
    expect(text(el().querySelector('.new-project'))).toContain('Windows cannot keep the name CON');
    // Refused: the reason shows in the box that asked.
    await type('input[name="newName"]', 'shop');
    make.click();
    await settle();
    expect(text(el().querySelector('.new-project .notice.error'))).toBe(
      'There is a folder by that name.',
    );
    await type('input[name="newName"]', 'garden');
    expect(make.disabled).toBe(false);
    make.click();
    await settle();
    expect(backend.bodyOf('POST /teams/projects')).toEqual({
      parent: '/Users/me/dev',
      name: 'garden',
    });
    expect(el().querySelector('.new-project')).toBeNull();
    expect((el().querySelector('input[name="projectPath"]') as HTMLInputElement).value).toBe(
      '/Users/me/dev/garden',
    );
    // Not one of the known projects: the select shows its prompt.
    const known = el().querySelector('select[name="project"]') as HTMLSelectElement;
    expect(text(known.selectedOptions[0])).toBe('Choose a project…');
    expect(text(el())).toContain(
      'Made /Users/me/dev/garden: a git repository with a first, empty commit.',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/garden',
      template: 'research',
    });
  });

  it('takes any folder of the desktop, typed or picked', async () => {
    asDesktop();
    await render([plain]);
    button('Choose…').click();
    await settle();
    expect(picked).toEqual(['']);
    expect((el().querySelector('input[name="projectPath"]') as HTMLInputElement).value).toBe(
      '/Users/me/dev/picked',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/picked',
      template: 'research',
    });
  });

  it("offers the template's routines, and keeps only the ones ticked", async () => {
    asDesktop();
    const weekly: TemplateEntry = {
      ...plain,
      id: 'rhythm',
      name: 'Rhythm',
      builtin: false,
      routines: [
        {
          repeat: { kind: 'weekly', days: [1], time: '09:00' },
          task: { title: 'Update the dependencies', role: 'lead' },
        },
        { repeat: { kind: 'daily', time: '08:30' }, task: { title: 'Read the error reports' } },
      ],
    };
    await render([weekly, plain]);
    const offers = [...el().querySelectorAll<HTMLElement>('fieldset.routines .routine-offer')];
    expect(offers.length).toBe(2);
    expect(text(offers[0])).toMatch(/^Update the dependencies · Every Mon at 0?9:00.* · Lead$/);
    expect(text(offers[1])).toMatch(/^Read the error reports · Every day at 0?8:30/);
    // None is ticked until the person picks one.
    const boxes = offers.map((o) => o.querySelector('input') as HTMLInputElement);
    expect(boxes.map((b) => b.checked)).toEqual([false, false]);
    boxes[1].click();
    await settle();
    button('Choose…').click();
    await settle();
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/picked',
      template: 'rhythm',
      routines: [1],
    });
    // A template without routines offers none.
    await render([plain]);
    expect(el().querySelector('fieldset.routines')).toBeNull();
  });

  it('gives a phone the known projects only', async () => {
    await render([plain]);
    expect(el().querySelector('input[name="projectPath"]')).toBeNull();
    expect(button('New project…')).toBeUndefined();
    expect(el().querySelector('select[name="project"]')).not.toBeNull();
  });

  it('runs a role under an account of its own', async () => {
    asDesktop();
    serveAccounts(backend, buildAccounts(Date.now(), true));
    await render([plain, appAndApi]);
    await choose('project', 'shop');
    await choose('template', 'App and API');
    await type('input[name="folder-api"]', '/Users/me/dev/api');
    const advanced = el().querySelector('details.advanced') as HTMLDetailsElement;
    expect(advanced).not.toBeNull();
    expect(advanced.open).toBe(false);
    await choose('account-backend', 'Work');
    expect(advanced.open).toBe(true);
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'app-and-api',
      overrides: { backend: { account: MOCK_ACCOUNT_WORK } },
      folders: { api: { path: '/Users/me/dev/api' } },
    });
  });

  describe('over the computers', () => {
    const crew: TemplateEntry = {
      ...plain,
      id: 'crew',
      name: 'Crew',
      roles: [plain.roles[0], { id: 'builder', title: 'Builder' }],
    };
    const field = (name: string) => el().querySelector(`[name="${name}"]`) as HTMLInputElement;
    const says = () => text(el().querySelector('[data-role="spread-says"]'));
    const start = async () => {
      submit().click();
      await settle();
      return backend.bodyOf('POST /teams') as { spread?: boolean; overrides?: object };
    };

    it('aims for a first version soon when asked, for this start alone', async () => {
      asDesktop();
      await render([crew, appAndApi]);
      await choose('project', 'shop');
      const care = (v: string) =>
        el().querySelector<HTMLInputElement>(`input[name="care"][value="${v}"]`)!;
      expect(care('usual').checked).toBe(true);
      care('quick').click();
      await settle();
      expect(text(el())).toContain('the whole is reviewed once, at the end');
      expect(((await start()) as { quick?: boolean }).quick).toBe(true);
      care('usual').click();
      await settle();
      expect(((await start()) as { quick?: boolean }).quick).toBeUndefined();
    });

    it('spreads its workers when asked, and remembers that for the template', async () => {
      asDesktop();
      await render([crew, appAndApi]);
      await choose('project', 'shop');
      expect(field('spread').checked).toBe(false);
      expect(says()).toBe('');
      field('spread').click();
      await settle();
      expect(says()).toContain('its work comes back here as a branch');
      expect((await start()).spread).toBe(true);
      // Another template starts over; this one is as it was left.
      fixture.destroy();
      await render([crew, appAndApi]);
      expect(field('spread').checked).toBe(true);
      await choose('template', 'App and API');
      expect(field('spread').checked).toBe(false);
    });

    it('says where a role goes then, and keeps one here that is told to stay', async () => {
      asDesktop();
      await render([crew]);
      await choose('project', 'shop');
      const first = () =>
        text(
          (el().querySelector('select[name="machine-builder"]') as HTMLSelectElement).options[0],
        );
      expect(first()).toBe('This computer');
      field('spread').click();
      await settle();
      expect(first()).toBe('Where there is room');
      await choose('machine-builder', 'This computer');
      expect(says()).toBe('');
      const sent = await start();
      expect(sent.overrides).toEqual({ builder: { machine: '' } });
      expect(sent.spread).toBe(true);
    });

    it('follows what was set for new teams, and says it when a team stays here', async () => {
      asDesktop();
      spreadTeams = true;
      await render([crew]);
      await choose('project', 'shop');
      expect(field('spread').checked).toBe(true);
      field('spread').click();
      await settle();
      expect((await start()).spread).toBe(false);
    });

    it('sends one role to a computer by what it has', async () => {
      asDesktop();
      backend.routes.set('/machines/resources', () => ({
        status: 200,
        body: {
          here: { machine: '', name: 'Mac', os: 'macos', online: true },
          machines: [
            {
              machine: PEER_ID,
              name: 'DESKTOP-PC',
              os: 'windows',
              online: true,
              has: { programs: [{ name: 'docker', label: 'Docker' }], chatgpt: {}, claude: [] },
            },
          ],
        },
      }));
      await render([crew]);
      await choose('project', 'shop');
      await choose('machine-builder', 'One with Docker');
      expect(says()).not.toBe('');
      const sent = await start();
      expect(sent.overrides).toEqual({ builder: { machine: 'has:docker' } });
      expect(sent.spread).toBeUndefined();
    });

    it('asks nothing of it while Computers is off here', async () => {
      asDesktop();
      backend.routes.set('/machines', () => ({
        status: 200,
        body: machinesView({ enabled: false, peers: [peer()] }),
      }));
      await render([crew]);
      expect(field('spread')).toBeNull();
      await choose('project', 'shop');
      expect('spread' in (await start())).toBe(false);
    });
  });

  it('is never asked about a role in Bypass permissions once that is ticked', async () => {
    asDesktop();
    const free: TemplateEntry = {
      ...plain,
      id: 'free',
      name: 'Free',
      roles: plain.roles.map((r) => ({ ...r, permissionMode: 'bypassPermissions' as const })),
    };
    await render([plain, free]);
    await choose('project', 'shop');
    const box = () => el().querySelector<HTMLInputElement>('input[name="unasked"]');
    expect(box()).toBeNull();
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).not.toHaveProperty('unasked');

    await choose('template', 'Free');
    const says = () => text(el().querySelector('.unprompted'));
    expect(box()!.checked).toBe(false);
    expect(says()).toContain('Claude Code still asks such a role before a few risky commands');
    box()!.click();
    await settle();
    expect(says()).toContain('These questions are Claude Code’s last safety check');
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toMatchObject({ unasked: true });

    // For that start only: another template starts without it.
    await choose('template', plain.name);
    await choose('template', 'Free');
    expect(box()!.checked).toBe(false);
  });

  it('finds a session nobody used lately, and says what naming one allows', async () => {
    asDesktop();
    const used = (id: string, over: object) => remoteSession(id, { lastActivityAt: 5, ...over });
    const list = [{ id: PEER_ID, name: 'DESKTOP-PC', online: true, sessions: [] }];
    Object.defineProperty(TestBed.inject(RemoteSessionsService), 'list', { value: signal(list) });
    const page = (sessions: object[]) => () => ({ status: 200, body: { sessions } });
    backend.routes.set('/sessions', page([used('old-here', { title: 'Zebra launch' })]));
    backend.routes.set(
      `${PROXY}/sessions`,
      page([
        used('old-there', {
          title: 'Zebra names',
          assistant: 'chatgpt',
          permissionMode: 'bypassPermissions',
        }),
      ]),
    );
    await render([plain]);
    await choose('project', 'shop');
    await type('input[name="find-session"]', 'zebra');
    expect(text(el().querySelector('.found'))).toBe('Searching…');
    await vi.waitFor(async () => {
      await settle();
      expect(text(el().querySelector('.found'))).not.toBe('Searching…');
    }, 5000);
    const all = backend.urls.filter((u) => u.includes('scope=all') && u.includes('q=zebra'));
    expect(all.length).toBe(2);
    const offered = () => [...el().querySelectorAll('.found .pick')].map((b) => text(b));
    expect(offered().map((o) => o.split(' mc')[0])).toEqual(['Zebra launch', 'Zebra names']);
    const asks = () => text(el().querySelector('details.asks'));
    expect(asks()).not.toContain('OpenAI');
    [...el().querySelectorAll<HTMLButtonElement>('.found .pick')][1].click();
    await settle();
    // An all-Claude team: what it asks there leaves for OpenAI all the same.
    expect(asks()).toContain('What a role asks a ChatGPT conversation goes to OpenAI.');
    expect(text(el().querySelector('[data-role="unprompted"]'))).toContain(
      '“Zebra names” runs without permission prompts',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toMatchObject({
      sources: [{ session: 'old-there', machine: PEER_ID }],
    });
  });

  it('names sessions its roles may ask, here and on another computer', async () => {
    asDesktop();
    const about = (id: string, over: object) => remoteSession(id, { lastActivityAt: 5, ...over });
    Object.defineProperty(TestBed.inject(RemoteSessionsService), 'sessions', {
      value: signal([about('far', { title: 'Shop facts', projectName: 'shop', machine: PEER_ID })]),
    });
    Object.defineProperty(TestBed.inject(RealtimeService), 'sessions', {
      value: signal([
        about('near', { title: 'Zebra audit', projectName: 'zebra' }),
        about('gpt', { title: 'Zebra names', projectName: 'zebra', assistant: 'chatgpt' }),
      ]),
    });
    await render([plain]);
    await choose('project', 'shop');
    const offered = () => [...el().querySelectorAll('.found .pick')].map((b) => text(b));
    await type('input[name="find-session"]', 'zebra');
    expect(offered()).toEqual(['Zebra audit zebra', 'Zebra names zebra · ChatGPT']);
    (el().querySelector('.found .pick') as HTMLButtonElement).click();
    await settle();
    await type('input[name="find-session"]', 'facts');
    (el().querySelector('.found .pick') as HTMLButtonElement).click();
    await settle();
    // Chosen, they are not offered again, and can be taken out.
    expect([...el().querySelectorAll('.one')].map((o) => o.getAttribute('data-session'))).toEqual([
      'near',
      'far',
    ]);
    await type('input[name="find-session"]', 'audit');
    expect(offered()).toEqual([]);
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toMatchObject({
      sources: [{ session: 'near' }, { session: 'far', machine: PEER_ID }],
    });
  });

  describe('what a role runs with', () => {
    const delivery: TemplateEntry = {
      ...plain,
      id: 'delivery',
      name: 'Delivery',
      roles: [
        { id: 'lead', title: 'Lead', lead: true, model: 'opus', effort: 'high' },
        { id: 'dev', title: 'Developer', model: 'opus', effort: 'high', classes: ['implement'] },
        { id: 'writer', title: 'Writer', model: 'sonnet', effort: 'low', classes: ['docs'] },
      ],
      routines: [{ repeat: { kind: 'daily', time: '09:00' }, task: { title: 'Triage' } }],
    };
    /** What the server is asked, the newest last. */
    let asked: StartTeamBody[];
    /** Its rules know planning and implementation tasks only. */
    const serveModels = () => {
      asked = [];
      backend.routes.set('/teams/models', (_m, body) => {
        const b = body as StartTeamBody;
        asked.push(b);
        const roles = (b.adapted ?? delivery).roles.map((r) => {
          const kind = r.lead ? 'plan' : (r.classes ?? [])[0];
          const rules: Record<string, object> = {
            plan: { model: 'opus', effort: 'high' },
            implement: { model: 'sonnet', effort: 'medium' },
          };
          const { model, effort } = b.overrides?.[r.id] ?? {};
          const chosen = { ...(model && { model }), ...(effort && { effort }) };
          const rule = rules[kind ?? ''];
          const run = {
            classes: kind ? [kind] : [],
            reason: '',
            ...(rule ?? { model: r.model ?? 'sonnet', effort: r.effort ?? 'medium' }),
            ...chosen,
            ...(rule ? { ruled: true } : {}),
          };
          return [r.id, { runs: [run], ...(Object.keys(chosen).length ? { chosen } : {}) }];
        });
        return { status: 200, body: { roles: Object.fromEntries(roles) as RoleModels } };
      });
    };
    const says = (role: string) =>
      text(el().querySelector(`[data-role="${role}"] [data-role="runs-with"]`));
    const none = (name: string) =>
      text((el().querySelector(`[name="${name}"]`) as HTMLSelectElement).options[0]);
    /** Until the pause after typing is over. */
    const answered = async () => {
      await new Promise((r) => setTimeout(r, 350));
      await settle();
    };
    const editor = () => {
      const sheet = fixture.debugElement.query(By.directive(TemplateSheetComponent));
      return {
        ed: sheet.injector.get(TemplateEditor),
        press: async (label: string) => {
          const all = [...(sheet.nativeElement as HTMLElement).querySelectorAll('button')];
          (all.find((b) => text(b) === label) as HTMLButtonElement).click();
          await settle();
        },
      };
    };

    beforeEach(() => {
      serveModels();
      backend.routes.set('/team-templates/validate', () => ({
        status: 200,
        body: { ok: true, errors: [], warnings: [] },
      }));
    });

    it('says it, and who says so, as the choices are made', async () => {
      await render([delivery]);
      await answered();
      // Not what the template names: the person's model rules come first.
      expect(none('model-dev')).toBe('By your rules');
      expect(none('effort-dev')).toBe('By your rules');
      expect(says('dev')).toBe(
        'Runs with claude-sonnet-5-6 · medium: what your model rules say for implementation tasks.',
      );
      // They say nothing for this one's tasks.
      expect(none('model-writer')).toBe('claude-sonnet-5-6 (template)');
      expect(none('effort-writer')).toBe('low');
      expect(says('writer')).toBe('Runs with claude-sonnet-5-6 · low: the template’s choice.');
      await choose('model-dev', 'claude-opus-5-6');
      await choose('effort-dev', 'max');
      await answered();
      expect(says('dev')).toBe('Runs with claude-opus-5-6 · max, as you chose.');
      expect(asked.at(-1)).toMatchObject({
        template: 'delivery',
        overrides: { dev: { model: 'claude-opus-5-6', effort: 'max' } },
        quick: false,
      });
    });

    it('says nothing where the server does not, as an older one', async () => {
      backend.routes.set('/teams/models', () => ({ status: 404, body: {} }));
      await render([delivery]);
      await answered();
      expect(says('dev')).toBe('');
      expect(none('model-dev')).toBe('By your rules');
    });

    it('changes the whole template for this team alone, and takes it back', async () => {
      asDesktop();
      await render([delivery, plain]);
      await choose('project', 'shop');
      await choose('model-dev', 'claude-opus-5-6');
      await choose('mode-dev', 'plan');
      await choose('mode-writer', 'plan');
      (el().querySelector('input[name="routine"]') as HTMLInputElement).click();
      (el().querySelector('input[name="care"][value="quick"]') as HTMLInputElement).click();
      await settle();
      button('Change more for this team…').click();
      await settle();
      const { ed, press } = editor();
      // As the sheet has it: its settings in the template, the model beside.
      expect(ed.template().roles[1]).toMatchObject({ model: 'opus', permissionMode: 'plan' });
      expect(ed.chosen()['dev']).toEqual({ model: 'claude-opus-5-6' });
      ed.choose('dev', 'effort', 'max');
      ed.addRole({ x: 500, y: 300 });
      const added = ed.template().roles[3].id;
      ed.choose(added, 'model', 'haiku');
      ed.apply({ ...ed.template(), idleStopMinutes: 5 });
      await press('Use for this team');
      expect(fixture.debugElement.query(By.directive(TemplateSheetComponent))).toBeNull();
      expect(text(el().querySelector('.adapt'))).toContain('Changed for this team');
      expect(el().querySelector(`[data-role="${added}"]`)).not.toBeNull();
      await answered();
      expect(says('dev')).toBe('Runs with claude-opus-5-6 · max, as you chose.');
      // (A new role takes any kind of task.)
      expect(says(added)).toContain('your model; your model rules choose the effort');
      submit().click();
      await settle();
      const sent = backend.bodyOf('POST /teams') as StartTeamBody;
      expect(sent.template).toBe('delivery');
      expect(sent.overrides).toEqual({
        dev: { model: 'claude-opus-5-6', effort: 'max' },
        [added]: { model: 'haiku' },
      });
      expect(sent.adapted).toMatchObject({ id: 'delivery', idleStopMinutes: 5 });
      expect(sent.adapted?.roles[1]).toMatchObject({ model: 'opus', permissionMode: 'plan' });
      expect(sent.adapted).not.toHaveProperty('builtin');
      // What is chosen beside the template stays chosen.
      expect(sent).toMatchObject({ routines: [0], quick: true });
      // That start is over: the next team has the template as it is saved.
      expect(button('Undo the changes')).toBeUndefined();
      expect(el().querySelector(`[data-role="${added}"]`)).toBeNull();
    });

    it('says what a routine of the template runs with, unless you chose for its role', async () => {
      const own = structuredClone(delivery);
      own.routines![0].task = {
        title: 'Triage',
        role: 'dev',
        model: { model: 'haiku', effort: 'low' },
      };
      await render([own]);
      const line = () => text(el().querySelector('.routine-offer'));
      expect(line()).toContain('Developer · runs with Haiku · low');
      await choose('effort-dev', 'max');
      expect(line()).not.toContain('runs with');
      // How the team works shows what is chosen, never a default as if it held.
      const walk = () => text(el().querySelector('mc-team-journey'));
      expect(walk()).not.toContain('opus');
      await choose('model-dev', 'claude-haiku-5-5');
      expect(walk()).toContain('claude-haiku-5-5');
    });

    it('starts without a tool its editor took out, though it was ticked', async () => {
      asDesktop();
      const uses: TemplateEntry = {
        ...delivery,
        id: 'uses',
        name: 'Uses',
        outsideTools: [{ tool: 'mcp__tracker__list', description: 'The issues' }],
      };
      const tool = {
        tool: 'mcp__tracker__list',
        description: 'The issues',
        server: 'tracker',
        roles: [],
        allowed: false,
      };
      backend.routes.set('/teams/tools', () => ({ status: 200, body: { tools: [tool] } }));
      await render([uses]);
      await choose('project', 'shop');
      await answered();
      const tick = el().querySelector('mc-tool-choice input[type="checkbox"]') as HTMLInputElement;
      tick.click();
      await settle();
      button('Change more for this team…').click();
      await settle();
      const { ed, press } = editor();
      ed.apply({ ...ed.template(), outsideTools: [] });
      await press('Use for this team');
      expect(el().querySelector('mc-tool-choice')).toBeNull();
      submit().click();
      await settle();
      expect(backend.bodyOf('POST /teams')).not.toHaveProperty('allowTools');
    });

    it('goes back to the template, with what was chosen before it was changed', async () => {
      await render([delivery, plain]);
      await choose('mode-dev', 'plan');
      button('Change more for this team…').click();
      await settle();
      const { ed, press } = editor();
      ed.deleteRole('writer');
      vi.spyOn(window, 'confirm').mockReturnValue(true);
      ed.deleteRole('writer');
      ed.apply({ ...ed.template(), routines: [] });
      await press('Use for this team');
      expect(el().querySelector('[data-role="writer"]')).toBeNull();
      expect(el().querySelector('input[name="routine"]')).toBeNull();
      button('Undo the changes').click();
      await settle();
      expect(el().querySelector('[data-role="writer"]')).not.toBeNull();
      expect((el().querySelector('[name="mode-dev"]') as HTMLSelectElement).value).toBe('plan');
      // The templates read again: the same one keeps what was chosen for it.
      await choose('model-dev', 'claude-haiku-5-5');
      button('Change more for this team…').click();
      await settle();
      await editor().press('Use for this team');
      fixture.componentRef.setInput('templates', structuredClone([delivery, plain]));
      await settle();
      expect(button('Undo the changes')).toBeDefined();
      expect((el().querySelector('[name="model-dev"]') as HTMLSelectElement).value).toBe(
        'claude-haiku-5-5',
      );
      button('Undo the changes').click();
      await choose('model-dev', 'By your rules');
      // Left without using it: nothing changes.
      button('Change more for this team…').click();
      await settle();
      editor().ed.choose('dev', 'model', 'haiku');
      await editor().press('Cancel');
      expect((el().querySelector('[name="model-dev"]') as HTMLSelectElement).value).toBe('');
      // Another template starts over.
      button('Change more for this team…').click();
      await settle();
      await editor().press('Use for this team');
      expect(button('Undo the changes')).toBeDefined();
      await choose('template', 'Research');
      expect(button('Undo the changes')).toBeUndefined();
    });
  });

  describe('ChatGPT', () => {
    const posts: TemplateEntry = {
      ...plain,
      id: 'posts',
      name: 'Posts',
      roles: [
        { id: 'lead', title: 'Lead', lead: true },
        { id: 'writer', title: 'Writer', model: 'sonnet', permissionMode: 'acceptEdits' },
      ],
    };
    const byChatGpt: TemplateEntry = {
      ...posts,
      id: 'drawn',
      name: 'Drawn',
      roles: [posts.roles[0], { id: 'artist', title: 'Artist', assistant: 'chatgpt' }],
    };
    /** Ready on DESKTOP-PC, none here. */
    const there = (state: string, more: object = {}) => {
      pairedMachines();
      const chatgpt = { state, plan: 'plus', usedUp: false, ...more };
      backend.routes.set('/machines/resources', () => ({
        status: 200,
        body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt } }] },
      }));
      backend.routes.set('/chatgpt', () => ({
        status: 200,
        body: { enabled: false, state: 'missing', minVersion: '0.180.0', refreshing: false },
      }));
    };
    const says = () => text(el().querySelector('[data-role="chatgpt-says"]'));
    const field = (name: string) => el().querySelector(`[name="${name}"]`) as HTMLInputElement;
    /** What a select says while nothing is chosen in it. */
    const first = (name: string) => text((field(name) as unknown as HTMLSelectElement).options[0]);

    it('says until when its plan is used up', async () => {
      asDesktop();
      const usedUpUntil = new Date().setHours(23, 59, 0, 0);
      there('ready', { usedUp: true, usedUpUntil });
      await render([posts]);
      await choose('project', 'shop');
      await choose('runner-writer', 'ChatGPT');
      expect(says()).toMatch(/Its plan is used up until .*59.*: they wait until then\./);
    });

    it('says that Claude has them meanwhile, where it is to go on', async () => {
      asDesktop();
      const usedUpUntil = new Date().setHours(23, 59, 0, 0);
      const fallback = { on: true, model: 'opus', permissionMode: 'bypassPermissions' };
      backend.routes.set('/chatgpt', () => ({
        status: 200,
        body: {
          enabled: true,
          state: 'ready',
          minVersion: '0.180.0',
          refreshing: false,
          usedUp: true,
          usedUpUntil,
          fallback,
        },
      }));
      await render([posts]);
      await choose('project', 'shop');
      await choose('runner-writer', 'ChatGPT');
      expect(says()).toMatch(/Its plan is used up until .*59.*: Claude has them until then\./);
    });

    it('can run any role but the lead, wherever it is', async () => {
      asDesktop();
      there('ready');
      await render([posts]);
      await choose('project', 'shop');
      expect(field('runner-lead')).toBeNull();
      expect(field('runner-writer').value).toBe('claude');
      expect(says()).toBe('');
      await choose('model-writer', 'Newest Opus');
      await choose('runner-writer', 'ChatGPT');
      // What was Claude's goes; what is not ChatGPT's is not asked.
      expect(field('model-writer').value).toBe('');
      expect(first('model-writer')).toBe('ChatGPT’s own');
      expect(field('mode-writer')).toBeNull();
      expect(says()).toContain('ChatGPT runs Writer. What it reads there goes to OpenAI');
      expect(says()).toContain('They use the ChatGPT plan of DESKTOP-PC (Plus).');
      // It runs there, and its work comes back.
      expect(text(el())).toContain('Its work comes back here as a branch.');
      submit().click();
      await settle();
      expect(backend.bodyOf('POST /teams')).toMatchObject({
        overrides: { writer: { assistant: 'chatgpt' } },
      });
      // Claude's again, as the template has it.
      await choose('runner-writer', 'Claude');
      expect(says()).toBe('');
      expect(first('model-writer')).toBe('By your rules');
      submit().click();
      await settle();
      const sent = backend.bodyOf('POST /teams') as { overrides?: Record<string, object> };
      expect(sent.overrides?.['writer'] ?? {}).toEqual({});
    });

    it('sets every role Claude runs at once, and each still by itself', async () => {
      asDesktop();
      const crew: TemplateEntry = {
        ...byChatGpt,
        id: 'crew',
        name: 'Crew',
        roles: [
          posts.roles[0],
          { id: 'dev', title: 'Dev', permissionMode: 'acceptEdits' },
          { id: 'checker', title: 'Checker', permissionMode: 'plan', readOnly: true },
          byChatGpt.roles[1],
        ],
      };
      await render([crew, plain]);
      await choose('project', 'shop');
      const shown = (key: string) =>
        ['all', 'lead', 'dev', 'checker'].map((r) => field(`${key}-${r}`).value);
      expect([shown('model'), shown('effort'), shown('mode')]).toEqual([
        ['', '', '', ''],
        ['', '', '', ''],
        ['', '', '', ''],
      ]);
      await choose('model-all', 'claude-opus-5-6');
      await choose('effort-all', 'xhigh');
      await choose('mode-all', 'bypassPermissions');
      expect(shown('model')).toEqual(Array(4).fill('claude-opus-5-6'));
      expect(shown('effort')).toEqual(Array(4).fill('xhigh'));
      expect(shown('mode')).toEqual(Array(4).fill('bypassPermissions'));
      // ChatGPT's keeps what is its own.
      expect([field('model-artist').value, field('effort-artist').value]).toEqual(['', '']);
      // One changed by itself: they are no longer the same, and the others stay.
      await choose('mode-checker', 'acceptEdits');
      expect(shown('mode')).toEqual(['-', 'bypassPermissions', 'bypassPermissions', 'acceptEdits']);
      const says = (name: string) => {
        const select = field(name) as unknown as HTMLSelectElement;
        return text(select.selectedOptions[0]);
      };
      expect(says('mode-all')).toBe('Different');
      expect(says('model-all')).toBe(says('model-lead'));
      // Only the efforts each of their models takes are on offer (the one it
      // had is none of them any more, so they differ); one without any keeps
      // none.
      await choose('model-dev', 'claude-opus-4-6');
      const offered = () =>
        [...(field('effort-all') as unknown as HTMLSelectElement).options].map((o) => o.value);
      expect(offered()).toEqual(['-', '', 'low', 'medium', 'high', 'max']);
      await choose('model-checker', 'claude-haiku-4-5');
      await choose('effort-all', 'max');
      expect(shown('effort')).toEqual(['max', 'max', 'max', '']);
      submit().click();
      await settle();
      expect((backend.bodyOf('POST /teams') as { overrides: object }).overrides).toEqual({
        lead: { model: 'claude-opus-5-6', effort: 'max', permissionMode: 'bypassPermissions' },
        dev: { model: 'claude-opus-4-6', effort: 'max', permissionMode: 'bypassPermissions' },
        checker: { model: 'claude-haiku-4-5-20251001', permissionMode: 'acceptEdits' },
      });
      // Back to what each has by itself.
      for (const key of ['model', 'mode'] as const) await choose(`${key}-all`, 'Each role’s own');
      expect([shown('model'), shown('mode')]).toEqual([Array(4).fill(''), Array(4).fill('')]);
      // Of one role there is nothing to set at once.
      await choose('template', 'Research');
      expect(el().querySelector('[data-all-roles]')).toBeNull();
    });

    it('says when there is none that is ready, and Claude can take over', async () => {
      asDesktop();
      there('off');
      await render([byChatGpt, posts]);
      await choose('project', 'shop');
      await choose('template', 'Drawn');
      expect(says()).toContain('No computer of yours has a ChatGPT that is ready');
      await choose('runner-artist', 'Claude');
      expect(field('mode-artist')).not.toBeNull();
      submit().click();
      await settle();
      expect(backend.bodyOf('POST /teams')).toMatchObject({
        overrides: { artist: { assistant: 'claude' } },
      });
      // A template without one has nothing to choose there.
      await choose('template', 'Posts');
      expect(field('runner-writer')).toBeNull();
    });

    it('gives a role that prefers it to ChatGPT where a computer has it, as shown', async () => {
      const prefers: TemplateEntry = {
        ...posts,
        roles: [posts.roles[0], { ...posts.roles[1], prefers: 'chatgpt' }],
      };
      const sent = async () => {
        submit().click();
        await settle();
        const body = backend.bodyOf('POST /teams') as { overrides?: Record<string, object> };
        return body.overrides;
      };
      asDesktop();
      there('ready');
      await render([prefers]);
      await choose('project', 'shop');
      expect(field('runner-writer').value).toBe('chatgpt');
      expect(says()).toContain('ChatGPT runs Writer. What it reads there goes to OpenAI');
      expect(first('model-writer')).toBe('ChatGPT’s own');
      expect(await sent()).toEqual({ writer: { assistant: 'chatgpt' } });
      // Claude's instead: as the template sets it.
      await choose('runner-writer', 'Claude');
      expect(says()).toBe('');
      expect(first('model-writer')).toBe('By your rules');
      expect(await sent()).toEqual({ writer: { assistant: 'claude' } });
    });

    it('goes by the server where a project cannot go to the computer that has it', async () => {
      asDesktop();
      there('ready');
      let who = 'claude';
      backend.routes.set('/teams/assistants', () => ({
        status: 200,
        body: { assistants: { writer: who } },
      }));
      const writer = { ...posts.roles[1], prefers: 'chatgpt' };
      await render([{ ...posts, roles: [posts.roles[0], writer] }]);
      await choose('project', 'shop');
      const asked = async () => {
        await new Promise((r) => setTimeout(r, 330));
        await settle();
      };
      await asked();
      expect(backend.bodyOf('POST /teams/assistants')).toMatchObject({
        template: 'posts',
        project: '/Users/me/dev/shop',
      });
      expect(says()).toBe('');
      for (const key of ['model', 'effort', 'mode'] as const) {
        const claudes = { model: 'claude-opus-5-6', effort: 'high', mode: 'bypassPermissions' };
        await choose(`${key}-all`, claudes[key]);
      }
      // Another folder, another answer.
      who = 'chatgpt';
      await type('input[name="projectPath"]', '/Users/me/dev/other');
      await asked();
      expect(says()).toContain('ChatGPT runs Writer.');
      // What was chosen for Claude's went with it: ChatGPT takes none of it.
      submit().click();
      await settle();
      const sent = backend.bodyOf('POST /teams') as { overrides: Record<string, object> };
      expect(sent.overrides['writer']).toEqual({ assistant: 'chatgpt' });
      expect(sent.overrides['lead']).toMatchObject({ permissionMode: 'bypassPermissions' });
    });

    it('says whose plan each role uses', async () => {
      asDesktop();
      there('ready');
      backend.routes.set('/machines', () => ({
        status: 200,
        body: machinesView({
          enabled: true,
          peers: [peer(), peer({ id: PEER2_ID, name: 'BUILD-BOX', os: 'linux' })],
        }),
      }));
      TestBed.inject(MachinesService).apply(
        machinesView({
          enabled: true,
          peers: [peer(), peer({ id: PEER2_ID, name: 'BUILD-BOX', os: 'linux' })],
        }),
      );
      const has = (plan: string) => ({ chatgpt: { state: 'ready', plan, usedUp: false } });
      backend.routes.set('/machines/resources', () => ({
        status: 200,
        body: {
          here: {},
          machines: [
            { machine: PEER_ID, has: has('plus') },
            { machine: PEER2_ID, has: has('pro') },
          ],
        },
      }));
      const two = [...byChatGpt.roles, { id: 'editor', title: 'Editor', assistant: 'chatgpt' }];
      await render([{ ...byChatGpt, roles: two }]);
      await choose('project', 'shop');
      expect(says()).toContain('They use the ChatGPT plan of DESKTOP-PC (Plus).');
      await choose('machine-editor', 'BUILD-BOX');
      expect(says()).toContain('Artist: They use the ChatGPT plan of DESKTOP-PC (Plus).');
      expect(says()).toContain('Editor: They use the ChatGPT plan of BUILD-BOX (Pro).');
    });

    it('leaves a role that prefers it to Claude where no computer has it', async () => {
      asDesktop();
      there('off');
      const writer = { ...posts.roles[1], prefers: 'chatgpt' };
      await render([{ ...posts, roles: [posts.roles[0], writer] }]);
      await choose('project', 'shop');
      expect(field('runner-writer')).toBeNull();
      expect(says()).toBe('');
      await choose('model-writer', 'Newest Opus');
      submit().click();
      await settle();
      expect(backend.bodyOf('POST /teams')).toMatchObject({
        overrides: { writer: { assistant: 'claude', model: 'opus' } },
      });
    });
  });

  it("asks for each goal's plan as the template does, unless the person chooses", async () => {
    const careful: TemplateEntry = {
      ...plain,
      id: 'careful',
      name: 'Careful',
      builtin: false,
      approvals: { plan: 'user' },
    };
    asDesktop();
    await render([plain, careful]);
    await choose('project', 'shop');
    const radio = (who: string) =>
      el().querySelector(`input[name="plan-approver"][value="${who}"]`) as HTMLInputElement;
    const hint = () => text(el().querySelector('.approver .field-hint'));
    // Research goes ahead by itself.
    expect(radio('lead').checked).toBe(true);
    expect(hint()).toBe(
      'The lead writes each goal’s plan and its tasks, and sets them going itself.',
    );
    // A template that asks: the choice follows it, and a start as it is
    // sends none.
    await choose('template', 'Careful');
    expect(radio('user').checked).toBe(true);
    expect(hint()).toBe(
      'The lead writes each goal’s plan and its tasks, which wait until you approve the plan here or on your phone.',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'careful',
    });
    // Go ahead instead: this team only.
    radio('lead').click();
    await settle();
    expect(radio('lead').checked).toBe(true);
    submit().click();
    await settle();
    // The template's approvals with the choices, which replace them.
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'careful',
      approvals: { plan: 'lead', finish: 'lead' },
    });
    // And the other way round.
    await choose('template', 'Research');
    expect(radio('lead').checked).toBe(true);
    radio('user').click();
    await settle();
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'research',
      approvals: { plan: 'user', finish: 'lead' },
    });
  });

  it("asks for each goal's final verdict as the template does, unless the person chooses", async () => {
    // As the built-ins do: both wait for you.
    const asks: TemplateEntry = {
      ...plain,
      id: 'asks',
      name: 'Asks',
      approvals: { plan: 'user', finish: 'user' },
    };
    asDesktop();
    await render([asks, { ...plain, integration: { review: false } }]);
    await choose('project', 'shop');
    const radio = (who: string) =>
      el().querySelector(`input[name="finish-approver"][value="${who}"]`) as HTMLInputElement;
    const hint = () => text(el().querySelectorAll('.approver .field-hint')[1]);
    expect(radio('user').checked).toBe(true);
    expect(hint()).toBe(
      'Once a goal’s tasks are done, the team reviews its whole change, then you do, here or on your phone, before the lead finishes it.',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'asks',
    });
    radio('lead').click();
    await settle();
    expect(hint()).toBe(
      'Once a goal’s tasks are done, the team reviews its whole change and the lead finishes it.',
    );
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'asks',
      approvals: { plan: 'user', finish: 'lead' },
    });
    // A team that does not review: only you, or nobody.
    await choose('template', 'Research');
    expect(radio('lead').checked).toBe(true);
    expect(hint()).toBe('Once a goal’s tasks are done, the lead finishes it.');
    radio('user').click();
    await settle();
    expect(hint()).toBe(
      'Once a goal’s tasks are done, you review its whole change, here or on your phone, before the lead finishes it.',
    );
  });

  it("shows the gate's command to confirm before a team runs it unasked", async () => {
    const SHA = 'b'.repeat(64);
    const gated: TemplateEntry = {
      ...plain,
      id: 'gated',
      name: 'Gated',
      builtin: false,
      integration: { gate: 'npm test', gateRunner: 'auto' },
    };
    backend.routes.set('/teams', (_m, body) =>
      (body as { acceptCommand?: string }).acceptCommand === SHA
        ? { status: 201, body: { id: 'tm_aaaaaaaaaaaa' } as TeamView }
        : {
            status: 409,
            body: {
              error: {
                code: 'confirm_command',
                message: 'Read the command, and confirm it only if you trust it.',
                command: 'npm test',
                sha256: SHA,
              },
            },
          },
    );
    // A phone without the dangerous right cannot start it.
    await render([gated]);
    await choose('project', 'shop');
    const warn = () => text(el().querySelector('.notice.warn'));
    expect(warn()).toContain(
      'Mother Claude runs this team’s gate itself after every task a worker finishes: you confirm its command before the team starts.',
    );
    expect(warn()).toContain('can start this team.');
    expect(submit().disabled).toBe(true);

    asDesktop();
    await settle();
    expect(warn()).not.toContain('can start this team.');
    expect(submit().disabled).toBe(false);
    const started: TeamView[] = [];
    fixture.componentInstance.started.subscribe((t) => started.push(t));
    submit().click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'gated',
    });
    // The command, in place of the buttons; no error.
    const box = () => el().querySelector('mc-gate-confirm') as HTMLElement;
    expect(text(box().querySelector('pre.cmd'))).toBe('npm test');
    expect(submit()).toBeNull();
    expect(el().querySelector('.notice.error')).toBeNull();
    expect(started).toEqual([]);
    // Not now: back to the form.
    (
      [...box().querySelectorAll('button')].find((b) => text(b) === 'Cancel') as HTMLButtonElement
    ).click();
    await settle();
    expect(box()).toBeNull();
    submit().click();
    await settle();
    button('Run it and start the team').click();
    await settle();
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'gated',
      acceptCommand: SHA,
    });
    expect(started.map((t) => t.id)).toEqual(['tm_aaaaaaaaaaaa']);
    expect(box()).toBeNull();
  });
});
