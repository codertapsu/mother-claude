import { Component } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import {
  PEER_ID,
  goLive,
  pairedMachines,
  remoteList,
  remoteSession,
} from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { ScheduledPrompt } from '../../core/schedules';
import { ScheduledPageComponent } from './scheduled-page.component';

@Component({ template: '' })
class BlankComponent {}

const M = 60_000;
const H = 60 * M;

const scheduled = (over: Partial<ScheduledPrompt> = {}): ScheduledPrompt => ({
  id: 'sch_000000000001',
  session: 'here-1',
  prompt: 'Run the whole test suite again',
  repeat: { kind: 'once', at: Date.now() + 2 * H },
  enabled: true,
  createdAt: Date.now() - H,
  createdBy: 'Mac',
  nextAt: Date.now() + 2 * H,
  runs: 0,
  ...over,
});

/** Sessions › Scheduled: every scheduled prompt, here and on the other
 * computers whose sessions show here, grouped, each one editable. */
describe('ScheduledPageComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ScheduledPageComponent>;
  let here: ScheduledPrompt[];
  let there: ScheduledPrompt[];

  beforeEach(() => {
    backend = new FakeBackend();
    here = [
      scheduled(),
      scheduled({
        id: 'sch_000000000002',
        prompt: 'Summarize what changed since yesterday',
        repeat: { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' },
        nextAt: Date.now() + 20 * H,
        enabled: false,
      }),
      scheduled({
        id: 'sch_000000000003',
        session: 'gone-1',
        sessionName: 'Old release',
        prompt: 'Check the release',
        nextAt: undefined,
        runs: 1,
        last: { at: Date.now() - 3 * H, due: Date.now() - 3 * H, outcome: 'continued' },
      }),
      scheduled({
        id: 'sch_000000000004',
        prompt: 'Look at the deploy',
        nextAt: Date.now() - M,
        waiting: { since: Date.now() - M, why: 'paused' },
      }),
    ];
    there = [
      scheduled({
        id: 'sch_00000000000a',
        session: 'pc-1',
        prompt: 'Build the Windows installer',
        nextAt: Date.now() + 30 * M,
      }),
      // A session this computer doesn't show: left out.
      scheduled({ id: 'sch_00000000000b', session: 'pc-hidden', prompt: 'Hidden' }),
    ];
    backend.routes.set('/schedules', () => ({
      status: 200,
      body: { schedules: here, zone: null },
    }));
    backend.routes.set(`/machines/${PEER_ID}/proxy/schedules`, () => ({
      status: 200,
      body: { schedules: there, zone: null },
    }));
    backend.routes.set('/sessions/here-1/schedules/sch_000000000002', (method, body) => {
      if (method === 'DELETE') {
        here = here.filter((s) => s.id !== 'sch_000000000002');
        return { status: 200, body: { schedules: here, zone: null } };
      }
      here = here.map((s) => (s.id === 'sch_000000000002' ? { ...s, ...(body as object) } : s));
      return { status: 200, body: here[1] };
    });
    backend.routes.set(
      `/machines/${PEER_ID}/proxy/sessions/pc-1/schedules/sch_00000000000a`,
      (_m, body) => {
        there = [{ ...there[0], ...(body as object) }, there[1]];
        return { status: 200, body: there[0] };
      },
    );
    backend.routes.set(`/machines/${PEER_ID}/proxy/sessions/pc-1/schedules/preview`, () => ({
      status: 200,
      body: { next: [Date.now() + H], zone: null },
    }));
    backend.routes.set('/sessions/here-1/schedules', (_m, body) => {
      const b = body as { prompt: string; repeat: ScheduledPrompt['repeat'] };
      const s = scheduled({ id: 'sch_000000000009', prompt: b.prompt, repeat: b.repeat });
      here = [...here, s];
      return { status: 201, body: s };
    });
    useFakeServer(backend, [
      provideRouter([
        { path: 'session/:id/on/:machine', component: BlankComponent },
        { path: 'session/:id', component: BlankComponent },
        { path: 'new', component: BlankComponent },
        { path: '**', component: BlankComponent },
      ]),
    ]);
  });

  afterEach(() => {
    fixture?.destroy();
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async () => {
    pairedMachines();
    const s = await goLive(backend);
    s.frame({
      t: 'sessions',
      full: true,
      sessions: [remoteSession('here-1', { title: 'API tests', projectName: 'api' })],
      seq: 1,
    });
    remoteList(s, PEER_ID, [remoteSession('pc-1', { title: 'Windows build', projectName: 'mc' })]);
    fixture = TestBed.createComponent(ScheduledPageComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const item = (el: HTMLElement, id: string) =>
    el.querySelector(`.item[data-id="${id}"]`) as HTMLElement;
  const button = (scope: Element, act: string) =>
    scope.querySelector(`button[data-act="${act}"]`) as HTMLButtonElement;

  it("lists every computer's prompts in their groups, each with its session", async () => {
    const el = await render();
    const groups = [...el.querySelectorAll<HTMLElement>('.group')];
    expect(groups.map((g) => g.dataset['group'])).toEqual(['due', 'next', 'paused', 'done']);
    const ids = (g: HTMLElement) =>
      [...g.querySelectorAll<HTMLElement>('.item')].map((i) => i.dataset['id']);
    expect(ids(groups[0])).toEqual(['sch_000000000004']);
    // Coming up: the soonest first, this computer's and the other's.
    expect(ids(groups[1])).toEqual(['sch_00000000000a', 'sch_000000000001']);
    expect(ids(groups[2])).toEqual(['sch_000000000002']);
    expect(ids(groups[3])).toEqual(['sch_000000000003']);
    // The other computer's session it doesn't show: not here.
    expect(item(el, 'sch_00000000000b')).toBeNull();

    // Due: it waits for the usage limit to reset.
    expect(text(item(el, 'sch_000000000004').querySelector('.state'))).toBe(
      'Due: waiting for the usage limit to reset',
    );
    // Each names its session, a link to its page; another computer's says
    // which computer.
    const mine = item(el, 'sch_000000000001');
    expect(text(mine.querySelector('.sname'))).toBe('API tests');
    expect(mine.querySelector('.sname')?.getAttribute('href')).toBe('/session/here-1');
    const theirs = item(el, 'sch_00000000000a');
    expect(text(theirs.querySelector('.sname'))).toBe('Windows build');
    expect(theirs.querySelector('.sname')?.getAttribute('href')).toBe(
      `/session/pc-1/on/${PEER_ID}`,
    );
    expect(text(theirs.querySelector('mc-chip'))).toBe('DESKTOP-PC');
    // An ended session's, by the name its computer gave it.
    const old = item(el, 'sch_000000000003');
    expect(text(old.querySelector('.sname'))).toBe('Old release');
    expect(text(old.querySelector('.last'))).toMatch(/^Continued the session that had ended · /);
  });

  it('pauses, resumes and removes one, on the computer that keeps it', async () => {
    const el = await render();
    const paused = item(el, 'sch_000000000002');
    expect(text(button(paused, 'toggle'))).toBe('Resume');
    button(paused, 'toggle').click();
    await settle();
    expect(backend.bodyOf('PATCH /sessions/here-1/schedules/sch_000000000002')).toEqual({
      enabled: true,
    });
    expect(item(el, 'sch_000000000002').closest('.group')?.getAttribute('data-group')).toBe('next');
    // Remove asks once more.
    button(item(el, 'sch_000000000002'), 'ask-remove').click();
    fixture.detectChanges();
    expect(text(item(el, 'sch_000000000002'))).toContain('Remove this scheduled prompt?');
    button(item(el, 'sch_000000000002'), 'remove').click();
    await settle();
    expect(backend.calls).toContain('DELETE /sessions/here-1/schedules/sch_000000000002');
    expect(item(el, 'sch_000000000002')).toBeNull();

    // Another computer's goes through its proxy.
    button(item(el, 'sch_00000000000a'), 'toggle').click();
    await settle();
    expect(
      backend.bodyOf(`PATCH /machines/${PEER_ID}/proxy/sessions/pc-1/schedules/sch_00000000000a`),
    ).toEqual({ enabled: false });
  });

  it("edits one in its form, asking the session's computer when it sends", async () => {
    const el = await render();
    button(item(el, 'sch_00000000000a'), 'edit').click();
    await settle();
    const form = el.querySelector('mc-schedule-form') as HTMLElement;
    const prompt = form.querySelector('textarea') as HTMLTextAreaElement;
    expect(prompt.value).toBe('Build the Windows installer');
    prompt.value = 'Build and sign the Windows installer';
    prompt.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    const save = [...form.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => text(b) === 'Save',
    ) as HTMLButtonElement;
    save.click();
    await settle();
    expect(
      backend.bodyOf(`PATCH /machines/${PEER_ID}/proxy/sessions/pc-1/schedules/sch_00000000000a`),
    ).toEqual(
      expect.objectContaining({
        prompt: 'Build and sign the Windows installer',
        repeat: expect.objectContaining({ kind: 'once' }),
      }),
    );
  });

  it('schedules a new one for a session chosen first', async () => {
    const el = await render();
    button(el, 'new').click();
    await settle();
    const select = el.querySelector('select[data-field="session"]') as HTMLSelectElement;
    const options = [...select.options].filter((o) => !o.disabled).map((o) => o.text);
    expect(options).toEqual(['API tests · api', 'Windows build · DESKTOP-PC']);
    // This computer's first, chosen to start with.
    expect(select.value).toBe('/here-1');
    const form = el.querySelector('mc-schedule-form') as HTMLElement;
    const prompt = form.querySelector('textarea') as HTMLTextAreaElement;
    prompt.value = 'Tell me which tests still fail';
    prompt.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    const go = [...form.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => text(b) === 'Schedule prompt',
    ) as HTMLButtonElement;
    go.click();
    await settle();
    expect(backend.bodyOf('POST /sessions/here-1/schedules')).toEqual(
      expect.objectContaining({ prompt: 'Tell me which tests still fail' }),
    );
    expect(item(el, 'sch_000000000009')).not.toBeNull();
  });

  it('says so when nothing is scheduled', async () => {
    here = [];
    there = [];
    const el = await render();
    expect(el.querySelector('.group')).toBeNull();
    expect(text(el.querySelector('.empty'))).toContain('No scheduled prompts yet.');
  });
});
