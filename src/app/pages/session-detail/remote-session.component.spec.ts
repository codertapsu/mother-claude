import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { MachinesService } from '../../core/machines.service';
import {
  FakeBackend,
  FakeSocket,
  asDesktop,
  flush,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import {
  PEER_ID,
  goLive,
  pairedMachines,
  remote,
  remoteList,
  remoteSession,
} from '../../core/mock/remote.testing';
import { NoticeService } from '../../core/notice.service';
import { RealtimeService } from '../../core/realtime.service';
import { machinesView, peer } from '../machines/machines.testing';
import { RemoteSessionComponent } from './remote-session.component';
import { SessionContext } from './session-context';
import { SessionDetailComponent } from './session-detail.component';

@Component({ template: '' })
class BlankComponent {}

const PROXY = `/machines/${PEER_ID}/proxy`;

describe("another computer's session page (/session/:id/on/:machine)", () => {
  let backend: FakeBackend;
  let harness: RouterTestingHarness;
  let socket: FakeSocket;

  beforeEach(async () => {
    backend = new FakeBackend();
    useFakeServer(backend, [
      provideRouter([
        { path: 'session/:id/on/:machine', component: RemoteSessionComponent },
        { path: 'session/:id', component: BlankComponent },
        { path: '', component: BlankComponent },
      ]),
    ]);
    pairedMachines();
    socket = await goLive(backend);
    socket.frame({ t: 'sessions', full: true, sessions: [], seq: 1 });
    remoteList(socket, PEER_ID, [remoteSession('r1', { title: 'Fix tray icon' })]);
    backend.routes.set(`${PROXY}/sessions/r1`, () => ({
      status: 200,
      body: { ...remoteSession('r1', { title: 'Fix tray icon' }), pendingDetail: [] },
    }));
    backend.routes.set(`${PROXY}/sessions/r1/transcript`, () => ({
      status: 200,
      body: {
        events: [{ id: 'e1:0', role: 'assistant', kind: 'text', text: 'Looking at tray.rs' }],
        tail: '7',
      },
    }));
    harness = await RouterTestingHarness.create();
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      harness.detectChanges();
    }
  };
  const open = async (query = '') => {
    await harness.navigateByUrl(`/session/r1/on/${PEER_ID}${query}`);
    await settle();
    return harness.routeNativeElement as HTMLElement;
  };
  const ctx = () =>
    harness
      .routeDebugElement!.query(By.directive(SessionDetailComponent))
      .injector.get(SessionContext);

  it('reads it through the proxy and follows it live with its computer', async () => {
    const el = await open();
    expect(backend.calls).toContain(`GET ${PROXY}/sessions/r1`);
    expect(backend.calls).toContain(`GET ${PROXY}/sessions/r1/transcript`);
    expect(backend.calls.filter((c) => c.startsWith('GET /sessions'))).toEqual([]);
    expect(socket.sent).toContainEqual({ t: 'sub', session: 'r1', machine: PEER_ID });
    expect(socket.sent.filter((f) => f.t === 'sub' && !('machine' in f))).toEqual([]);

    expect(text(el.querySelector('mc-machine-banner'))).toBe(
      'Runs on DESKTOP-PC — you drive it from here.',
    );
    expect(text(el.querySelector('mc-session-header .mchip'))).toBe('DESKTOP-PC');
    expect(text(el.querySelector('mc-transcript'))).toContain('Looking at tray.rs');

    // Its frames reach the page; this computer's own never do.
    remote(socket, PEER_ID, {
      t: 'transcript',
      session: 'r1',
      events: [{ id: 'e2:0', role: 'assistant', kind: 'text', text: 'Built the icon.' }],
      tail: '8',
    });
    socket.frame({
      t: 'transcript',
      session: 'r1',
      events: [{ id: 'x:0', role: 'assistant', kind: 'text', text: 'Not this one' }],
      tail: '9',
    });
    harness.detectChanges();
    expect(text(el.querySelector('mc-transcript'))).toContain('Built the icon.');
    expect(text(el.querySelector('mc-transcript'))).not.toContain('Not this one');
  });

  it('sends through the proxy, and says what the computer refused', async () => {
    backend.routes.set(`${PROXY}/sessions/r1/message`, () => ({
      status: 403,
      body: {
        error: {
          code: 'grant_missing',
          message: 'This computer has not given yours the "control" permission.',
          grant: 'control',
        },
      },
    }));
    await open();
    const sent = await ctx().send('Ship it');
    expect(sent).toBeNull();
    expect(backend.bodyOf(`POST ${PROXY}/sessions/r1/message`)).toEqual({ text: 'Ship it' });
    expect(
      TestBed.inject(NoticeService)
        .toasts()
        .map((t) => t.text),
    ).toContain('Not sent: DESKTOP-PC lets this computer watch its sessions, not drive them.');
  });

  it('leaves out what only that computer does, saying so in one line', async () => {
    const el = await open();
    (el.querySelector('[aria-label="Session menu"]') as HTMLButtonElement).click();
    harness.detectChanges();
    const menu = text(document.querySelector('mc-sheet .menu'));
    expect(menu).toContain(
      'Switching its account, moving, copying and deleting it are done on DESKTOP-PC.',
    );
    expect(menu).not.toContain('Delete…');
    expect(menu).not.toContain('Move or copy');
    // Its project's settings are that computer's.
    expect(menu).not.toContain('Project settings…');
    expect(menu).toContain('Rename…');
  });

  it("says when it went offline, and holds sending until it's back", async () => {
    const since = new Date().setHours(14, 32, 0, 0);
    const el = await open();
    remote(socket, PEER_ID, { t: 'offline', since });
    harness.detectChanges();
    expect(text(el.querySelector('mc-machine-banner'))).toContain('DESKTOP-PC went offline at');
    expect(text(el.querySelector('mc-composer .blocked'))).toBe(
      'Sending waits until DESKTOP-PC is back.',
    );
    expect(el.querySelector('mc-composer textarea')).toBeNull();
    expect(ctx().canAct()).toBe(false);

    remote(socket, PEER_ID, { t: 'online' });
    harness.detectChanges();
    expect(ctx().canAct()).toBe(true);
    expect(el.querySelector('mc-composer textarea')).not.toBeNull();
  });

  describe('its skills', () => {
    const SKILLS = `${PROXY}/sessions/r1/skills`;
    let own: string[];

    const row = (name: string, command: string) => ({
      name,
      command,
      description: `What ${name} is for`,
      files: 1,
      bytes: 9,
    });
    const reads = () => backend.calls.filter((c) => c === `GET ${SKILLS}`).length;
    const section = (el: HTMLElement) => el.querySelector('mc-session-skills')!;

    beforeEach(() => {
      own = ['draft'];
      backend.routes.set(SKILLS, () => ({
        status: 200,
        body: {
          own: {
            can: true,
            loading: { state: 'loaded' },
            skills: own.map((n) => ({ ...row(n, `/session:${n}`), loaded: true })),
          },
          everywhere: {
            place: { level: 'everywhere', account: 'default' },
            accountName: 'Default',
            skills: [row('notes', '/notes')],
          },
        },
      }));
    });

    it('shows the ones it has there, and reads them again when they change there', async () => {
      const el = await open('?tab=info');
      expect(text(section(el))).toContain('/session:draft');
      // This computer's own list says nothing about that computer's.
      expect(text(section(el))).not.toContain('All skills…');

      own = ['draft', 'review'];
      const before = reads();
      socket.frame({ t: 'skills' });
      await settle();
      expect(reads()).toBe(before);

      remote(socket, PEER_ID, { t: 'skills' });
      await settle();
      expect(reads()).toBe(before + 1);
      expect(text(section(el))).toContain('/session:review');
    });

    it('names that computer where one of them applies', async () => {
      backend.routes.set(`${PROXY}/skills/skill`, () => ({
        status: 200,
        body: { ...row('notes', '/notes'), text: 'Take notes.', files: [], notes: [], rev: 'r1' },
      }));
      const el = await open('?tab=info');
      section(el).querySelector<HTMLElement>('[data-skill="notes"] button')!.click();
      await settle();
      const sheet = section(el).querySelector('mc-skill-sheet')!;
      expect(text(sheet)).toContain('It works in every session on DESKTOP-PC.');
      expect(text(sheet)).toContain('Take notes.');

      // Where it can be taken back later: this page has no list of changes.
      asDesktop();
      await settle();
      const remove = [...sheet.querySelectorAll('button')].find((b) => text(b) === 'Remove…')!;
      remove.click();
      await settle();
      expect(text(sheet)).toContain(
        'Remove notes? You can undo it for a week, on the Skills page of DESKTOP-PC.',
      );
    });

    it('offers to change them only while that computer allows dangerous actions', async () => {
      const el = await open('?tab=info');
      const add = () =>
        [...section(el).querySelectorAll('button')].some((b) => text(b).startsWith('Add a skill'));
      expect(add()).toBe(false);

      asDesktop();
      const allow = (yes: boolean) => {
        const p = peer();
        const theirGrants = { ...p.grants, dangerous: { lan: yes, internet: yes } };
        TestBed.inject(MachinesService).apply(
          machinesView({ enabled: true, peers: [{ ...p, theirGrants }] }),
        );
      };
      allow(false);
      await settle();
      expect(add()).toBe(false);
      allow(true);
      await settle();
      expect(add()).toBe(true);
    });

    it('says when the Mother Claude there is too old to show them', async () => {
      backend.routes.set(SKILLS, () => ({
        status: 404,
        body: {
          error: { code: 'not_found', message: 'No such route for another computer.' },
        },
      }));
      const el = await open('?tab=info');
      expect(text(section(el))).toContain(
        'DESKTOP-PC needs a newer Mother Claude to show its skills here.',
      );
    });
  });
});
