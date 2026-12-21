import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import { Routine, RoutineView } from '../../core/routines';
import { RoleView, TeamView } from '../../core/teams';
import { TeamRoutinesComponent } from './team-routines.component';

const M = 60_000;
const H = 60 * M;

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'backend',
  title: 'Backend',
  lead: false,
  state: 'idle',
  sessionName: 'shop/backend',
  foreign: false,
  permissionMode: 'acceptEdits',
  worktree: true,
  paths: [],
  readOnly: false,
  budgetApplied: false,
  autostart: false,
  classes: [],
  queuedTasks: 0,
  guardDenials: 0,
  ...over,
});

const weekly: Routine = {
  id: 'rt_0a1b2c3d4e5f',
  repeat: { kind: 'weekly', days: [1], time: '09:00' },
  task: {
    title: 'Update the dependencies',
    goal: 'Bump the minor versions.',
    role: 'backend',
    priority: 3,
    model: { model: 'sonnet' },
  },
  skipIfOpen: true,
  enabled: true,
  nextAt: Date.now() + 26 * H,
  last: { at: Date.now() - 2 * H, due: Date.now() - 2 * H, outcome: 'filed', task: 7 },
  lastTask: 7,
  runs: 3,
  createdAt: 1,
  createdBy: 'Desktop',
};

const missed: Routine = {
  id: 'rt_9f8e7d6c5b4a',
  repeat: { kind: 'daily', time: '08:30' },
  task: { title: 'Read the overnight error reports' },
  skipIfOpen: false,
  enabled: false,
  last: { at: Date.now() - 3 * H, due: Date.now() - 4 * H, outcome: 'missed' },
  runs: 12,
  createdAt: 2,
  createdBy: 'Phone',
};

const viewOf = (r: Routine): RoutineView => ({
  id: r.id,
  title: r.task.title,
  role: r.task.role,
  repeat: r.repeat,
  enabled: r.enabled,
  nextAt: r.nextAt,
  last: r.last,
  runs: r.runs,
});

const teamWith = (routines: Routine[], roles: RoleView[] = []): TeamView => ({
  id: 'tm_0123456789ab',
  project: '/w/shop',
  label: 'shop',
  templateId: 'software-delivery',
  templateName: 'Software delivery',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: roles.length
    ? roles
    : [
        role({ id: 'lead', title: 'Lead', lead: true }),
        role({}),
        role({ id: 'qa', title: 'QA', kind: 'checker' }),
      ],
  counts: {},
  routines: routines.map(viewOf),
});

/** A team's routines: what each files, when, how it went; File now, off and
 * on, change, remove, and a new one. */
describe('TeamRoutinesComponent', () => {
  let backend: FakeBackend;
  let list: Routine[];
  let fixture: ComponentFixture<TeamRoutinesComponent>;

  const BASE = '/teams/tm_0123456789ab/routines';

  beforeEach(() => {
    backend = new FakeBackend();
    list = [structuredClone(weekly), structuredClone(missed)];
    backend.routes.set(BASE, (method, body) => {
      if (method === 'GET') return { status: 200, body: { routines: list, zone: null } };
      const b = body as { repeat: Routine['repeat']; task: Routine['task']; skipIfOpen?: boolean };
      const made: Routine = {
        id: 'rt_00000000000a',
        repeat: b.repeat,
        task: b.task,
        skipIfOpen: !!b.skipIfOpen,
        enabled: true,
        nextAt: Date.now() + H,
        runs: 0,
        createdAt: Date.now(),
        createdBy: 'Phone',
      };
      list = [...list, made];
      return { status: 201, body: made };
    });
    backend.routes.set(`${BASE}/preview`, () => ({
      status: 200,
      body: { next: [Date.now() + H, Date.now() + 25 * H, Date.now() + 49 * H], zone: null },
    }));
    backend.routes.set(`${BASE}/${weekly.id}/run`, () => {
      const r: Routine = {
        ...list[0],
        runs: 4,
        lastTask: 21,
        last: { at: Date.now(), due: Date.now(), outcome: 'filed', task: 21 },
      };
      list = [r, ...list.slice(1)];
      return { status: 200, body: { routine: r, task: 21 } };
    });
    for (const r of [weekly, missed]) {
      backend.routes.set(`${BASE}/${r.id}`, (method, body) => {
        if (method === 'DELETE') {
          list = list.filter((x) => x.id !== r.id);
          return { status: 200, body: { routines: list } };
        }
        const p = body as Partial<Routine>;
        const now = list.find((x) => x.id === r.id)!;
        const next: Routine = { ...now, ...p };
        list = list.map((x) => (x.id === r.id ? next : x));
        return { status: 200, body: next };
      });
    }
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
    vi.restoreAllMocks();
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async (team: TeamView) => {
    fixture = TestBed.createComponent(TeamRoutinesComponent);
    fixture.componentRef.setInput('team', team);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const settle = async (ms = 0) => {
      if (ms) await new Promise((r) => setTimeout(r, ms));
      await flush();
      fixture.detectChanges();
    };
    const item = (id: string) => el.querySelector<HTMLElement>(`[data-routine="${id}"]`)!;
    const act = (id: string, what: string) =>
      item(id).querySelector<HTMLButtonElement>(`[data-act="${what}"]`)!;
    return { el, settle, item, act };
  };

  it('lists what each routine files, for whom, when and how its last run went', async () => {
    asDesktop();
    const opened: number[] = [];
    const { el, item } = await render(teamWith([weekly, missed]));
    fixture.componentInstance.openTask.subscribe((n) => opened.push(n));
    expect(backend.calls).toContain(`GET ${BASE}`);
    const w = text(item(weekly.id));
    expect(w).toContain('Update the dependencies');
    expect(w).toContain('for Backend');
    expect(w).toContain('Every Mon at');
    expect(w).toMatch(/Next .+ \(in 1 day|Next .+ \(in 2\d h/);
    expect(w).toContain('skipped while its last task is open');
    expect(w).toContain('Filed task 7');
    const m = text(item(missed.id));
    expect(m).toContain('the lead gives it');
    expect(m).toContain('Off');
    expect(m).toContain('Missed: the team or Mother Claude wasn’t running then');
    expect(item(missed.id).querySelector('[data-outcome=missed]')!.classList).toContain('bad');
    expect(text(item(missed.id).querySelector('[data-act=toggle]'))).toBe('Turn on');
    item(weekly.id).querySelector<HTMLButtonElement>('.link')!.click();
    expect(opened).toEqual([7]);
    expect(el.querySelector('.warn-line')).toBeNull();
  });

  it("shows a routine's last runs with each filed task's cost, read again after a run", async () => {
    asDesktop();
    let reads = 0;
    backend.routes.set(`${BASE}/${weekly.id}/history`, () => {
      reads += 1;
      const at = (h: number) => Date.now() - h * H;
      return {
        status: 200,
        body: {
          runs: [
            {
              at: at(2),
              due: at(2),
              outcome: 'filed',
              task: 7,
              title: 'Update the dependencies',
              status: 'done',
              cost: { tasks: 1, costUsd: 1.25 },
            },
            { at: at(170), due: at(170), outcome: 'skipped', task: 3 },
            { at: at(338), due: at(338), outcome: 'failed', detail: 'No role of kind checker' },
          ],
          total: { tasks: 1, costUsd: 1.25 },
          pending: 1,
        },
      };
    });
    const opened: number[] = [];
    const { item, act, settle } = await render(teamWith([weekly, missed]));
    fixture.componentInstance.openTask.subscribe((n) => opened.push(n));
    expect(act(weekly.id, 'history').getAttribute('aria-expanded')).toBe('false');
    act(weekly.id, 'history').click();
    await settle();
    await settle();
    expect(act(weekly.id, 'history').getAttribute('aria-expanded')).toBe('true');
    const rows = [...item(weekly.id).querySelectorAll('mc-routine-history li')];
    expect(rows.map((r) => r.getAttribute('data-outcome'))).toEqual(['filed', 'skipped', 'failed']);
    expect(text(rows[0])).toContain('Filed task 7');
    expect(text(rows[0])).toContain('Update the dependencies');
    expect(text(rows[0])).toContain('Done');
    expect(text(rows[0])).toContain('$1.25');
    expect(text(rows[1])).toContain('Skipped: task 3 it filed last is still open');
    expect(rows[2].classList).toContain('bad');
    expect(text(rows[2])).toContain('Not filed: No role of kind checker');
    expect(text(item(weekly.id).querySelector('mc-routine-history .total'))).toBe(
      'Est. $1.25 for the tasks it filed. 1 task end is still being read.',
    );
    rows[0].querySelector<HTMLButtonElement>('button.link')!.click();
    expect(opened).toEqual([7]);
    // Filed again, it reads its history again.
    act(weekly.id, 'file').click();
    await settle();
    await settle();
    expect(reads).toBe(2);
    act(weekly.id, 'history').click();
    await settle();
    expect(item(weekly.id).querySelector('mc-routine-history')).toBeNull();
  });

  it('files now, turns one off, and removes one once asked', async () => {
    asDesktop();
    const { item, act, settle } = await render(teamWith([weekly, missed]));
    act(weekly.id, 'file').click();
    await settle();
    expect(backend.calls).toContain(`POST ${BASE}/${weekly.id}/run`);
    expect(text(item(weekly.id))).toContain('Filed task 21');

    act(weekly.id, 'toggle').click();
    await settle();
    expect(backend.bodyOf(`PATCH ${BASE}/${weekly.id}`)).toEqual({ enabled: false });
    expect(text(act(weekly.id, 'toggle'))).toBe('Turn on');

    const ask = vi.spyOn(window, 'confirm').mockReturnValue(false);
    act(missed.id, 'remove').click();
    await settle();
    expect(ask).toHaveBeenCalledWith(
      'Remove the routine “Read the overnight error reports”? The tasks it filed stay on the board.',
    );
    expect(backend.calls).not.toContain(`DELETE ${BASE}/${missed.id}`);
    ask.mockReturnValue(true);
    act(missed.id, 'remove').click();
    await settle();
    expect(backend.calls).toContain(`DELETE ${BASE}/${missed.id}`);
    expect(item(missed.id)).toBeNull();
  });

  it('adds a routine for any role of a kind, every week, checked by the team’s computer', async () => {
    asDesktop();
    const { el, settle } = await render(teamWith([]));
    // Nothing to read while the team has none.
    expect(backend.calls).not.toContain(`GET ${BASE}`);
    expect(text(el)).toContain('Nothing is filed on a schedule.');
    el.querySelector<HTMLButtonElement>('button[name=new-routine]')!.click();
    await settle();
    const sheet = el.querySelector<HTMLElement>('mc-routine-sheet')!;
    expect(text(sheet.querySelector('.title'))).toBe('New routine');
    const save = () => sheet.querySelector<HTMLButtonElement>('button[type=submit]')!;
    expect(save().disabled).toBe(true);

    const title = sheet.querySelector<HTMLInputElement>('input[name=title]')!;
    title.value = 'Triage the new tickets';
    title.dispatchEvent(new Event('input'));
    const whom = sheet.querySelector<HTMLSelectElement>('select[name=role]')!;
    // The roles that are not the lead, any role of a kind, the lead to give.
    expect([...whom.options].map((o) => o.text.trim())).toEqual([
      'Backend',
      'QA',
      'Any checker',
      'The lead gives it',
    ]);
    whom.value = 'kind:checker';
    whom.dispatchEvent(new Event('change'));
    const skip = sheet.querySelector<HTMLInputElement>('input[name=skip-if-open]')!;
    skip.click();
    sheet.querySelector<HTMLButtonElement>('[data-kind=weekly]')!.click();
    await settle();
    expect(save().disabled).toBe(true);
    await settle(350);
    expect(backend.bodyOf(`POST ${BASE}/preview`)).toEqual({
      repeat: { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' },
    });
    expect(text(sheet.querySelector('.preview .when'))).toMatch(/^Next: .+ · .+ · .+$/);
    expect(save().disabled).toBe(false);
    save().click();
    await settle();
    expect(backend.bodyOf(`POST ${BASE}`)).toEqual({
      repeat: { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' },
      task: { title: 'Triage the new tickets', priority: 2, kind: 'checker' },
      skipIfOpen: true,
    });
    const made = el.querySelector<HTMLElement>('[data-routine="rt_00000000000a"]')!;
    expect(text(made)).toContain('for any checker');
    expect(text(made)).toContain('Weekdays at');
  });

  it('changes a routine from what it files, its times kept unless changed', async () => {
    asDesktop();
    const { el, act, settle } = await render(teamWith([weekly]));
    act(weekly.id, 'edit').click();
    await settle();
    const sheet = el.querySelector<HTMLElement>('mc-routine-sheet')!;
    expect(text(sheet.querySelector('.title'))).toBe('Change the routine');
    const title = sheet.querySelector<HTMLInputElement>('input[name=title]')!;
    expect(title.value).toBe('Update the dependencies');
    expect(sheet.querySelector<HTMLSelectElement>('select[name=role]')!.value).toBe('backend');
    expect(sheet.querySelector<HTMLInputElement>('input[name=skip-if-open]')!.checked).toBe(true);
    expect(sheet.querySelector('[data-kind=weekly]')!.getAttribute('aria-pressed')).toBe('true');
    title.value = 'Update the dependencies, and the lock file';
    title.dispatchEvent(new Event('input'));
    await settle(350);
    sheet.querySelector<HTMLButtonElement>('button[type=submit]')!.click();
    await settle();
    // Its model stays; its times are not sent (they would count from now).
    expect(backend.bodyOf(`PATCH ${BASE}/${weekly.id}`)).toEqual({
      task: {
        title: 'Update the dependencies, and the lock file',
        goal: 'Bump the minor versions.',
        role: 'backend',
        priority: 3,
        model: { model: 'sonnet' },
      },
      skipIfOpen: true,
    });
    expect(text(el.querySelector(`[data-routine="${weekly.id}"]`))).toContain(
      'Update the dependencies, and the lock file',
    );
  });

  it('keeps routines to the dangerous right when a role runs without permission prompts', async () => {
    const { el, act } = await render(
      teamWith(
        [weekly],
        [
          role({ id: 'lead', title: 'Lead', lead: true }),
          role({ permissionMode: 'bypassPermissions' }),
        ],
      ),
    );
    expect(text(el.querySelector('.warn-line'))).toContain(
      'only the desktop app, or a device you granted dangerous actions, may add, change or file its routines.',
    );
    expect(el.querySelector<HTMLButtonElement>('button[name=new-routine]')!.disabled).toBe(true);
    for (const what of ['file', 'toggle', 'edit']) {
      expect(act(weekly.id, what).disabled).toBe(true);
    }
    // Removing one asks for no right.
    expect(act(weekly.id, 'remove').disabled).toBe(false);
  });
});
