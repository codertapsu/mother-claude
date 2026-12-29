import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import type { MockInstance } from 'vitest';

import { AuthService } from './auth.service';
import { hostOsSignal } from './i18n/i18n';
import { FakeBackend, flush, me, useFakeServer } from './mock/fake-server.testing';
import { setActiveMock } from './mock/mock-api';
import type { RestartStop, SessionSummary } from './models';
import { NoticeService } from './notice.service';
import { RealtimeService } from './realtime.service';
import { MAX_KEEP_DAYS, normalizeRestarts, restartText } from './restarts';
import { RestartsService } from './restarts.service';

@Component({ template: '' })
class BlankComponent {}

const ID = '7c1f3a52-9d0e-4b8a-a6f1-2e5d4c3b2a10';
const PEER = 'm_peer';

describe('normalizeRestarts', () => {
  it('reads what the server says, and stays sane on anything else', () => {
    expect(normalizeRestarts({ keepDays: 30, maxKeepDays: 365, count: 2 })).toEqual({
      keepDays: 30,
      maxKeepDays: 365,
      count: 2,
    });
    // No days: kept until continued or dismissed.
    expect(normalizeRestarts({ maxKeepDays: 365, count: 0 }).keepDays).toBeNull();
    expect(normalizeRestarts({ keepDays: 0 }).keepDays).toBeNull();
    expect(normalizeRestarts({ keepDays: 'soon' }).keepDays).toBeNull();
    expect(normalizeRestarts({ keepDays: 7.9 }).keepDays).toBe(7);
    expect(normalizeRestarts(null)).toEqual({
      keepDays: null,
      maxKeepDays: MAX_KEEP_DAYS,
      count: 0,
    });
  });
});

describe('restartText', () => {
  afterEach(() => hostOsSignal.set(undefined));

  const at = Date.now() - 60_000;
  it('says whether the computer or Mother Claude restarted, and where', () => {
    hostOsSignal.set('macos');
    expect(restartText({ at, cause: 'computer' })).toBe('Stopped when your Mac restarted');
    expect(restartText({ at, cause: 'app' })).toBe('Stopped when Mother Claude closed');
    expect(restartText({ at, cause: 'computer' }, 'studio-pc')).toBe(
      'Stopped when studio-pc restarted',
    );
    expect(restartText({ at, cause: 'app' }, 'studio-pc')).toBe(
      'Stopped when Mother Claude on studio-pc closed',
    );
    hostOsSignal.set('windows');
    expect(restartText({ at, cause: 'computer' })).toBe('Stopped when your PC restarted');
  });
});

describe('RestartsService', () => {
  let backend: FakeBackend;
  let restarts: RestartsService;
  let errors: MockInstance;

  const stopped = (restart: Partial<RestartStop> = {}, id = ID): SessionSummary =>
    ({
      id,
      live: false,
      restart: { at: Date.now() - 3_600_000, cause: 'computer', ...restart },
    }) as SessionSummary;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([{ path: 'session/:id', component: BlankComponent }])]);
    restarts = TestBed.inject(RestartsService);
    errors = vi.spyOn(TestBed.inject(NoticeService), 'error');
    backend.routes.set(`/sessions/${ID}/continue`, () => ({ status: 201, body: { id: ID } }));
  });

  afterEach(() => setActiveMock(null));

  it('continues a session as it ran and opens it', async () => {
    await restarts.continueSession(
      stopped({ model: 'claude-opus-5-5', effort: 'high', permissionMode: 'acceptEdits' }),
      null,
    );
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({
      model: 'claude-opus-5-5',
      effort: 'high',
      permissionMode: 'acceptEdits',
    });
    expect(TestBed.inject(Router).url).toBe(`/session/${ID}`);
    // What it does not know is left to the server.
    await restarts.continueSession(stopped(), null);
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({});
    // A role of a team goes on as its team has it.
    const role = { team: 'tm_a', label: 'shop', role: 'lead', title: 'Lead' };
    await restarts.continueSession(
      { ...stopped({ model: 'claude-opus-5-5', permissionMode: 'acceptEdits' }), role },
      null,
    );
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({});
  });

  it('keeps a mode without permission prompts only where this device may start one', async () => {
    const bypass = stopped({ model: 'claude-opus-5-5', permissionMode: 'bypassPermissions' });
    await restarts.continueSession(bypass, null);
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({ model: 'claude-opus-5-5' });

    TestBed.inject(AuthService).me.set(me({ allowDangerous: true }));
    await restarts.continueSession(bypass, null);
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({
      model: 'claude-opus-5-5',
      permissionMode: 'bypassPermissions',
    });
  });

  it('dismisses one here or on its computer', async () => {
    backend.routes.set(`/sessions/${ID}/restart`, () => ({
      status: 200,
      body: { dismissed: true },
    }));
    backend.routes.set(`/machines/${PEER}/proxy/sessions/pc-1/restart`, () => ({
      status: 200,
      body: { dismissed: true },
    }));
    await restarts.dismiss(stopped(), null);
    await restarts.dismiss(stopped({}, 'pc-1'), PEER);
    expect(backend.calls).toEqual([
      `DELETE /sessions/${ID}/restart`,
      `DELETE /machines/${PEER}/proxy/sessions/pc-1/restart`,
    ]);
    expect(restarts.busy().size).toBe(0);
    expect(errors).not.toHaveBeenCalled();
  });

  it('dismisses all of them at once only when every one here is shown', async () => {
    backend.routes.set('/restarts', () => ({ status: 200, body: { dismissed: 2 } }));
    for (const id of ['a', 'b']) {
      backend.routes.set(`/sessions/${id}/restart`, () => ({
        status: 200,
        body: { dismissed: true },
      }));
    }
    backend.routes.set(`/machines/${PEER}/proxy/sessions/pc-1/restart`, () => ({
      status: 200,
      body: { dismissed: true },
    }));
    const list = [
      { session: stopped({}, 'a'), machine: null },
      { session: stopped({}, 'b'), machine: null },
      { session: stopped({}, 'pc-1'), machine: PEER },
    ];
    await restarts.dismissAll(list, true);
    expect(backend.calls.sort()).toEqual(
      [`DELETE /machines/${PEER}/proxy/sessions/pc-1/restart`, 'DELETE /restarts'].sort(),
    );

    backend.calls.length = 0;
    await restarts.dismissAll(list, false);
    expect(backend.calls.sort()).toEqual(
      [
        `DELETE /machines/${PEER}/proxy/sessions/pc-1/restart`,
        'DELETE /sessions/a/restart',
        'DELETE /sessions/b/restart',
      ].sort(),
    );
    expect(restarts.busy().size).toBe(0);
    expect(errors).not.toHaveBeenCalled();
  });

  it('says once when some could not be dismissed, and dismisses the rest', async () => {
    backend.routes.set('/sessions/a/restart', () => ({
      status: 200,
      body: { dismissed: true },
    }));
    // b: no route, a 404.
    await restarts.dismissAll(
      [
        { session: stopped({}, 'a'), machine: null },
        { session: stopped({}, 'b'), machine: null },
      ],
      false,
    );
    expect(backend.calls.sort()).toEqual([
      'DELETE /sessions/a/restart',
      'DELETE /sessions/b/restart',
    ]);
    expect(errors).toHaveBeenCalledTimes(1);
    expect(restarts.busy().size).toBe(0);
  });

  it('reads and changes how long they stay, and reads again when told', async () => {
    let keepDays: number | null = null;
    backend.routes.set('/restarts', (method, body) => {
      if (method === 'PUT') keepDays = (body as { keepDays: number | null }).keepDays;
      return { status: 200, body: { keepDays, maxKeepDays: 365, count: 1 } };
    });
    expect((await restarts.load()).keepDays).toBeNull();
    expect((await restarts.setKeepDays(14)).keepDays).toBe(14);
    expect(backend.bodyOf('PUT /restarts')).toEqual({ keepDays: 14 });
    expect(restarts.view()?.keepDays).toBe(14);

    // Another device changed it: the frame reads it again.
    const rt = TestBed.inject(RealtimeService);
    await rt.start();
    try {
      const socket = backend.last;
      socket.open();
      socket.frame({ t: 'hello', v: 2, me: me(), serverTime: Date.now() });
      await flush();
      keepDays = 3;
      backend.calls.length = 0;
      socket.frame({ t: 'restarts' });
      await flush();
      expect(backend.calls.filter((c) => c.endsWith(' /restarts'))).toEqual(['GET /restarts']);
      expect(restarts.view()?.keepDays).toBe(3);
    } finally {
      rt.stop();
    }
  });
});
