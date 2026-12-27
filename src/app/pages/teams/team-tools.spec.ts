import { ComponentFixture, TestBed } from '@angular/core/testing';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { TeamTool, byServer, toolParts } from '../../core/team-tools';
import { TeamTemplate, TeamView } from '../../core/teams';
import { TeamToolsComponent } from './team-tools.component';
import { removeRole, renameRole } from './template-graph';
import { addTool, removeTool, toggleToolRole, toolIssues, updateTool } from './template-tools';

const STATUS = 'mcp__studio__film_status';
const CREATE = 'mcp__studio__film_create';

const template = (): TeamTemplate =>
  ({
    id: 'film-desk',
    name: 'Film desk',
    roles: [
      { id: 'lead', title: 'Lead', lead: true },
      { id: 'producer', title: 'Producer' },
      { id: 'writer', title: 'Writer' },
    ],
    outsideTools: [
      { tool: STATUS, description: 'How far a film is.', roles: ['producer'] },
      { tool: CREATE, description: 'Orders a film.', later: 1 },
    ],
  }) as unknown as TeamTemplate;

describe('tools of other apps', () => {
  it('reads the server and the tool of a name, and takes no pattern', () => {
    expect(toolParts(STATUS)).toEqual({ server: 'studio', name: 'film_status' });
    expect(toolParts('mcp__plugin_figma_figma__get_file')).toEqual({
      server: 'plugin_figma_figma',
      name: 'get_file',
    });
    for (const no of ['', 'Bash', 'mcp__studio', 'mcp__studio__', 'mcp__studio__*', 'mcp____x']) {
      expect(toolParts(no), no).toBeNull();
    }
  });

  it('are shown by the app they come from, with the accounts that lack it', () => {
    const tool = (name: string, server: string, standing: 'there' | 'missing'): TeamTool => ({
      tool: name,
      description: '',
      server,
      allowed: false,
      roles: [
        { role: 'producer', account: 'work', standing },
        { role: 'writer', account: 'work', standing },
      ],
    });
    const all = byServer([
      tool(STATUS, 'studio', 'missing'),
      tool('mcp__tracker__find', 'tracker', 'there'),
      tool(CREATE, 'studio', 'missing'),
    ]);
    expect(all.map((s) => [s.server, s.tools.length, s.missing])).toEqual([
      ['studio', 2, ['work']],
      ['tracker', 1, []],
    ]);
  });

  it('follow the roles of the template, and one for nobody goes', () => {
    const t = template();
    expect(renameRole(t, 'producer', 'maker').outsideTools?.[0].roles).toEqual(['maker']);
    const without = removeRole(t, 'producer');
    // Never for everybody because its one role is gone.
    expect(without.outsideTools?.map((o) => o.tool)).toEqual([CREATE]);
    // What this version does not know stays.
    expect(without.outsideTools?.[0]).toHaveProperty('later', 1);
  });

  it('are edited one by one: every role is the same as none named', () => {
    let t = toggleToolRole(template(), 1, 'writer', false);
    expect(t.outsideTools?.[1].roles).toEqual(['lead', 'producer']);
    t = toggleToolRole(t, 1, 'writer', true);
    expect(t.outsideTools?.[1]).not.toHaveProperty('roles');
    // The last role stays: none named would be every role.
    expect(toggleToolRole(t, 0, 'producer', false).outsideTools?.[0].roles).toEqual(['producer']);
    t = addTool(template());
    expect(t.outsideTools?.[2]).toEqual({ tool: 'mcp__studio__', description: '' });
    const said: string[] = [];
    toolIssues(updateTool(t, 0, { tool: CREATE }), (path) => said.push(path));
    expect(said).toEqual([
      'outsideTools[1].tool',
      'outsideTools[2].tool',
      'outsideTools[2].description',
    ]);
    t = removeTool(removeTool(removeTool(t, 0), 0), 0);
    expect(t).not.toHaveProperty('outsideTools');
  });
});

describe("a team's tools of other apps", () => {
  let backend: FakeBackend;
  const tools: TeamTool[] = [STATUS, CREATE].map((tool, i) => ({
    tool,
    description: `Tool ${i}`,
    server: 'studio',
    allowed: i === 0,
    roles: [{ role: 'producer', account: 'default', standing: 'missing' }],
  }));
  const team = {
    id: 'tm_0123456789ab',
    outsideTools: { named: 2, allowed: 1 },
    roles: [
      { id: 'lead', title: 'Lead' },
      { id: 'producer', title: 'Producer' },
    ],
  } as unknown as TeamView;

  let fixture: ComponentFixture<TeamToolsComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    asDesktop();
  });
  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };

  const render = async (t: TeamView): Promise<HTMLElement> => {
    fixture = TestBed.createComponent(TeamToolsComponent);
    fixture.componentRef.setInput('team', t);
    await settle();
    return fixture.nativeElement as HTMLElement;
  };

  it('says how many run without asking, and changes which', async () => {
    const more = { ...team, outsideTools: { named: 2, allowed: 2 } };
    backend.routes.set(`/teams/${team.id}/tools`, (method) => ({
      status: 200,
      body: method === 'PUT' ? more : { tools },
    }));
    const el = await render(team);
    const changed: TeamView[] = [];
    fixture.componentInstance.changed.subscribe((t) => changed.push(t));
    expect(el.textContent).toContain('1 of 2 run without asking you');
    el.querySelector<HTMLButtonElement>('[name="change-tools"]')!.click();
    await settle();
    // Which account lacks the server is said before a role finds out.
    expect(el.querySelector('[data-missing="default"]')?.textContent).toContain('studio');
    const boxes = [...el.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    expect(boxes.map((b) => [b.checked, b.disabled])).toEqual([
      [true, false],
      [false, false],
    ]);
    boxes[1].click();
    await settle();
    el.querySelector<HTMLButtonElement>('[name="save-tools"]')!.click();
    await settle();
    expect(backend.bodyOf(`PUT /teams/${team.id}/tools`)).toEqual({ allow: [STATUS, CREATE] });
    expect(changed[0].outsideTools?.allowed).toBe(2);
  });

  it('says which roles use every tool, ticked or not', async () => {
    backend.routes.set(`/teams/${team.id}/tools`, () => ({ status: 200, body: { tools } }));
    const free = (id: string) =>
      team.roles.map((r) => (r.id === id ? { ...r, permissionMode: 'bypassPermissions' } : r));
    const shown = async (id: string) => {
      const el = await render({ ...team, roles: free(id) });
      el.querySelector<HTMLButtonElement>('[name="change-tools"]')!.click();
      await settle();
      return el.querySelector('[data-role="unprompted"]')?.textContent?.trim();
    };
    expect(await shown('producer')).toBe(
      'Without permission prompts, every tool runs, ticked or not: Producer.',
    );
    fixture.destroy();
    expect(await shown('lead'), 'it uses none of them').toBeUndefined();
  });

  it('is not there for a template that names none', async () => {
    const el = await render({ ...team, outsideTools: undefined });
    expect(el.textContent?.trim()).toBe('');
  });
});
