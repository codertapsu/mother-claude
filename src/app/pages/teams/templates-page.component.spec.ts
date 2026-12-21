import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FileSaverService, SavedFile } from '../../core/file-saver.service';
import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { TeamTemplate, TemplateEntry } from '../../core/teams';
import { TEMPLATE_FILE_FORMAT, templateFileText } from '../../core/template-file';
import { TemplatesPageComponent } from './templates-page.component';

const ok = { errors: [], warnings: [] };

const templates: TemplateEntry[] = [
  {
    id: 'software-delivery',
    name: 'Software delivery',
    builtin: true,
    report: ok,
    roles: [{ id: 'lead', title: 'Lead', lead: true, model: 'opus', autostart: true }],
  },
  {
    id: 'mine',
    name: 'Mine',
    builtin: false,
    report: ok,
    roles: [
      { id: 'lead', title: 'Lead', lead: true, charter: 'Plan it.' },
      { id: 'dev', title: 'Developer', charter: 'Build it.', machine: 'DESKTOP-PC' },
    ],
    integration: { branch: 'main', gate: 'npm test' },
  },
];

/** A file someone else exported: their computers and an account in it,
 * an id and a name taken here, a gate Mother Claude runs. */
const theirs: TeamTemplate = {
  id: 'mine',
  name: 'Mine',
  description: 'Built elsewhere.',
  roles: [
    {
      id: 'lead',
      title: 'Lead',
      lead: true,
      charter: 'You plan the work and review it.',
      model: 'opus',
      effort: 'high',
      autostart: true,
      account: 'work',
    },
    {
      id: 'dev',
      title: 'Developer',
      charter: 'You build what the plan says.\nRun the tests first.',
      model: 'sonnet',
      permissionMode: 'bypassPermissions',
      worktree: true,
      paths: ['src/**'],
      machine: 'DESKTOP-PC',
    },
    { id: 'scout', title: 'Scout', readOnly: true, machine: 'os:windows' },
  ],
  integration: {
    branch: 'team',
    gate: 'npm test && npm run lint',
    gateRunner: 'auto',
    finish: 'pr',
    target: 'main',
  },
  routines: [
    {
      repeat: { kind: 'weekly', days: [1], time: '09:00' },
      task: {
        title: 'Update the dependencies',
        goal: 'Bump the minor versions and run the tests.',
        role: 'dev',
      },
    },
  ],
};

describe('TemplatesPageComponent: a template to and from a file', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TemplatesPageComponent>;
  let saved: { name: string; text: string }[];
  let answer: SavedFile;
  let report: { ok: boolean; errors: { path: string; message: string }[]; warnings: [] };
  let created: TeamTemplate[];

  beforeEach(() => {
    saved = [];
    created = [];
    answer = { kind: 'downloaded' };
    report = { ok: true, errors: [], warnings: [] };
    backend = new FakeBackend();
    const files = {
      save: async (name: string, text: string) => {
        saved.push({ name, text });
        return answer;
      },
    };
    useFakeServer(backend, [provideRouter([]), { provide: FileSaverService, useValue: files }]);
    backend.routes.set('/team-templates', (method, body) => {
      if (method === 'POST') {
        const t = body as TeamTemplate;
        created.push(t);
        return { status: 201, body: t };
      }
      const mine = created.map((t) => ({ ...t, builtin: false, report: ok }));
      return { status: 200, body: { templates: [...templates, ...mine] } };
    });
    backend.routes.set('/team-templates/validate', () => ({ status: 200, body: report }));
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async () => {
    fixture = TestBed.createComponent(TemplatesPageComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };

  const settle = async () => {
    await flush(10);
    fixture.detectChanges();
    await flush(10);
    fixture.detectChanges();
  };

  const choose = async (el: HTMLElement, file: File) => {
    const input = el.querySelector('input[name="import-file"]') as HTMLInputElement;
    const dt = new DataTransfer();
    dt.items.add(file);
    input.files = dt.files;
    input.dispatchEvent(new Event('change'));
    await settle();
  };

  const fileOf = (content: string, name = 'theirs.team-template.json') =>
    new File([content], name, { type: 'application/json' });

  it('lists the built-ins by what they are for, yours last, and starts a team from one', async () => {
    templates[0].category = 'software';
    try {
      const el = await render();
      const heads = [...el.querySelectorAll('.group-head')].map((h) => text(h));
      expect(heads).toEqual(['Software', 'Your templates']);
      const start = el.querySelector('.template button[name="start"]') as HTMLButtonElement;
      expect(start.getAttribute('aria-label')).toBe('Start a team from Software delivery');
      backend.routes.set('/projects', () => ({ status: 200, body: { projects: [] } }));
      start.click();
      await settle();
      const sheet = el.querySelector('mc-start-team-sheet') as HTMLElement;
      const select = sheet.querySelector('select[name="template"]') as HTMLSelectElement;
      expect(select.value).toBe('software-delivery');
    } finally {
      delete templates[0].category;
    }
  });

  it('exports a template to a file: the template as the editor shows it', async () => {
    const el = await render();
    const rows = [...el.querySelectorAll('.template')];
    const exportOf = (row: Element) => row.querySelector('button[name="export"]') as HTMLElement;
    expect(exportOf(rows[1]).getAttribute('aria-label')).toBe('Export Mine to a file');
    exportOf(rows[1]).click();
    await settle();
    expect(saved.map((s) => s.name)).toEqual(['mine.team-template.json']);
    const file = JSON.parse(saved[0].text);
    expect(file.format).toBe(TEMPLATE_FILE_FORMAT);
    const template: Record<string, unknown> = { ...templates[1] };
    delete template['builtin'];
    delete template['report'];
    expect(file.template).toEqual(template);
    expect(text(el.querySelector('.notice.done'))).toBe(
      'Exported "Mine" as mine.team-template.json.',
    );

    // A built-in exports too; the desktop says where it went.
    answer = { kind: 'saved', path: '/Users/me/Documents/software-delivery.team-template.json' };
    exportOf(rows[0]).click();
    await settle();
    expect(saved[1].name).toBe('software-delivery.team-template.json');
    expect(text(el.querySelector('.notice.done'))).toBe(
      'Saved "Software delivery" to /Users/me/Documents/software-delivery.team-template.json.',
    );
    // Cancelled: nothing said.
    answer = { kind: 'cancelled' };
    exportOf(rows[0]).click();
    await settle();
    expect(el.querySelector('.notice.done')).toBeNull();
  });

  it('shows an imported template whole, without its computers and accounts, before saving it', async () => {
    const el = await render();
    await choose(el, fileOf(templateFileText(theirs)));
    const sheet = el.querySelector('mc-template-import-sheet') as HTMLElement;
    // Its name and id were taken here.
    expect(text(sheet.querySelector('.name'))).toBe('Mine (2)');
    expect(text(sheet.querySelector('.renamed'))).toContain(
      'You have a template called "Mine" already: this one comes in as "Mine (2)".',
    );
    expect(text(sheet.querySelector('.renamed'))).toContain(
      'The id mine is taken here: this one comes in as mine-2.',
    );
    // What it left out.
    const left = [...sheet.querySelectorAll('.left-out li')].map((li) => text(li));
    expect(left).toEqual([
      'Lead named the account work: it runs under the team’s account unless you choose another.',
      'Developer ran on DESKTOP-PC: it runs on the team’s computer unless you choose another.',
      'Scout ran on os:windows: it runs on the team’s computer unless you choose another.',
    ]);
    // Every charter, whole; what it runs; who starts with the team.
    const charters = [...sheet.querySelectorAll('.charter')].map((p) => p.textContent);
    expect(charters).toEqual([
      'You plan the work and review it.',
      'You build what the plan says.\nRun the tests first.',
    ]);
    expect(text(sheet.querySelector('.cmd'))).toBe('npm test && npm run lint');
    expect(text(sheet.querySelector('.gate-line'))).toContain(
      'Mother Claude runs it in each worker’s worktree after every task it finishes',
    );
    expect(text(sheet.querySelector('.finish-line'))).toBe(
      'Once a goal is approved, the lead pushes its work and opens a pull request against main.',
    );
    // The routines it offers, each with what its task says.
    const routine = sheet.querySelector('.routines .routine[data-routine="0"]');
    expect(text(routine)).toMatch(/^Update the dependencies · Every Mon at .+ · Developer/);
    expect(text(routine?.querySelector('.text'))).toBe(
      'Bump the minor versions and run the tests.',
    );
    const role = (id: string) => sheet.querySelector(`.role[data-role="${id}"]`);
    expect(text(role('lead'))).toContain('Lead (lead)');
    expect(text(role('lead'))).toContain('It runs on opus · High; permissions: Ask.');
    expect(text(role('lead'))).toContain('It starts with the team.');
    expect(text(role('dev'))).toContain('no permission prompts');
    expect(text(role('dev'))).toContain('It works in the home folder, in a worktree of its own.');
    expect(text(role('dev'))).toContain('It may change src/**.');
    expect(text(role('dev'))).not.toContain('It starts with the team.');
    expect(text(role('scout'))).toContain('It reads and reports: it changes no file.');
    expect(text(role('scout'))).toContain(
      'No charter of its own: Mother Claude tells it its role and its tasks.',
    );
    // The server checked what would be saved.
    const checked = backend.bodyOf('POST /team-templates/validate') as TeamTemplate;
    expect(checked.id).toBe('mine-2');
    expect(checked.roles.some((r) => 'machine' in r || 'account' in r)).toBe(false);
    expect(backend.calls).not.toContain('POST /team-templates');

    (sheet.querySelector('button[name="import"]') as HTMLButtonElement).click();
    await settle();
    expect(created.length).toBe(1);
    const t = created[0];
    expect(t.id).toBe('mine-2');
    expect(t.name).toBe('Mine (2)');
    expect(t.roles.map((r) => [r.id, r.machine, r['account']])).toEqual([
      ['lead', undefined, undefined],
      ['dev', undefined, undefined],
      ['scout', undefined, undefined],
    ]);
    expect(t.roles[1].charter).toBe(theirs.roles[1].charter);
    expect(t.integration).toEqual(theirs.integration);
    expect(t.routines).toEqual(theirs.routines);
    // Saved, and nothing started.
    expect(backend.calls.filter((c) => c.startsWith('POST') && c.includes('/teams'))).toEqual([]);
    expect(text(el.querySelector('.notice.done'))).toBe(
      'Imported "Mine (2)". Nothing runs until you start a team from it.',
    );
    expect(el.querySelector('mc-template-import-sheet .role')).toBeNull();
  });

  it("keeps out a template the server's check refuses, and says why a file holds none", async () => {
    report = {
      ok: false,
      errors: [{ path: 'roles[1].paths', message: 'Not a pattern.' }],
      warnings: [],
    };
    const el = await render();
    await choose(el, fileOf(JSON.stringify(theirs), 'bare.json'));
    const sheet = el.querySelector('mc-template-import-sheet') as HTMLElement;
    expect(text(sheet.querySelector('.problems'))).toContain('roles[1].paths: Not a pattern.');
    const button = sheet.querySelector('button[name="import"]') as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    (sheet.querySelector('.btn:not([name])') as HTMLButtonElement).click();
    await settle();
    expect(el.querySelector('mc-template-import-sheet .role')).toBeNull();

    await choose(el, fileOf('{"roles": [', 'broken.json'));
    expect(text(el.querySelector('.notice.error'))).toBe(
      'Could not import broken.json: It is not JSON.',
    );
    await choose(el, fileOf(JSON.stringify({ format: 'other', template: theirs }), 'other.json'));
    expect(text(el.querySelector('.notice.error'))).toBe(
      'Could not import other.json: It is not a team template.',
    );
    await choose(el, fileOf(' '.repeat(1024 * 1024 + 1), 'huge.json'));
    expect(text(el.querySelector('.notice.error'))).toBe(
      'Could not import huge.json: it is larger than a template can be (1 MB).',
    );
    expect(created).toEqual([]);
  });
});
