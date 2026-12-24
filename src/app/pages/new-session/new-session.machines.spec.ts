import { Component } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { ChatGptService } from '../../core/chatgpt.service';
import { MachinesService } from '../../core/machines.service';
import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { PEER2_ID, PEER_ID, pairedMachines } from '../../core/mock/remote.testing';
import { ResourcesService } from '../../core/resources.service';
import { machinesView, peer } from '../machines/machines.testing';
import { NewSessionComponent } from './new-session.component';

@Component({ template: '' })
class BlankComponent {}

const PROXY = `/machines/${PEER_ID}/proxy`;

describe('NewSessionComponent on another computer', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<NewSessionComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [
      provideRouter([
        { path: 'session/:id/on/:machine', component: BlankComponent },
        { path: 'session/:id', component: BlankComponent },
        { path: '', component: BlankComponent },
      ]),
    ]);
    backend.routes.set('/projects', () => ({
      status: 200,
      body: { projects: [{ name: 'api', path: '/Users/me/dev/api', lastActivityAt: 2 }] },
    }));
    backend.routes.set(`${PROXY}/projects`, () => ({
      status: 200,
      body: {
        projects: [
          {
            name: 'mother-claude',
            path: 'D:\\development\\projects\\mother-claude',
            lastActivityAt: 5,
          },
        ],
      },
    }));
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    fixture = TestBed.createComponent(NewSessionComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const wheres = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>('.where')];
  const startButton = (el: HTMLElement) =>
    el.querySelector('.actions .btn.primary') as HTMLButtonElement;

  it('starts it there, with its projects, through the proxy', async () => {
    pairedMachines();
    backend.routes.set(`${PROXY}/sessions`, () => ({ status: 201, body: { id: 'r-new' } }));
    const el = await render();
    expect(wheres(el).map((w) => text(w))).toEqual(['This computer', 'DESKTOP-PC']);
    expect(text(el.querySelector('.project .pname'))).toBe('api');

    wheres(el)[1].click();
    await settle();
    expect(backend.calls).toContain(`GET ${PROXY}/projects`);
    expect(text(el.querySelector('.project .pname'))).toBe('mother-claude');
    // Its one project is picked; it runs under that computer's account.
    expect(text(startButton(el))).toBe('Start on DESKTOP-PC');
    expect(text(el)).toContain('It starts on DESKTOP-PC, under its account for the folder');

    startButton(el).click();
    await settle();
    expect(backend.bodyOf(`POST ${PROXY}/sessions`)).toMatchObject({
      cwd: 'D:\\development\\projects\\mother-claude',
    });
    expect(backend.calls).not.toContain('POST /sessions');
    expect(TestBed.inject(Router).url).toBe(`/session/r-new/on/${PEER_ID}`);
  });

  it('says that a computer has no ChatGPT, instead of starting Claude there', async () => {
    pairedMachines();
    const at = (state: string) => () => ({
      status: 200,
      body: { enabled: state === 'ready', state, minVersion: '0.180.0', refreshing: false },
    });
    backend.routes.set('/chatgpt', at('ready'));
    backend.routes.set(`${PROXY}/chatgpt`, at('missing'));
    const el = await render();
    [...el.querySelectorAll<HTMLButtonElement>('.who')][1].click();
    const box = el.querySelector('textarea')!;
    box.value = 'Write a post';
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    wheres(el)
      .find((w) => text(w) === 'DESKTOP-PC')!
      .click();
    await settle();
    expect(text(el)).toContain('ChatGPT is not on DESKTOP-PC: choose Claude, or another computer.');
    expect(startButton(el).disabled).toBe(true);
  });

  /** ChatGPT here as `state` says, and ready on DESKTOP-PC. */
  const chatGptThere = (state: string) => {
    pairedMachines();
    const view = (s: string, folder?: string) => () => ({
      status: 200,
      body: { enabled: s === 'ready', state: s, minVersion: '0.180.0', refreshing: false, folder },
    });
    backend.routes.set('/chatgpt', view(state, '/Users/me/Mother Claude'));
    backend.routes.set(`${PROXY}/chatgpt`, view('ready', 'C:\\Users\\me\\Mother Claude'));
    backend.routes.set(`${PROXY}/chatgpt/models`, () => ({ status: 200, body: { models: [] } }));
    const ready = { state: 'ready', plan: 'plus', usedUp: false };
    backend.routes.set('/machines/resources', () => ({
      status: 200,
      body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt: ready } }] },
    }));
    backend.routes.set(`${PROXY}/sessions`, () => ({ status: 201, body: { id: 'gpt-new' } }));
  };
  const who = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>('.who')];
  const write = (el: HTMLElement, words: string) => {
    const box = el.querySelector('textarea')!;
    box.value = words;
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
  };

  it('starts ChatGPT on the computer that has it, about no project', async () => {
    chatGptThere('missing');
    const el = await render();
    // It can be chosen though this computer has none.
    expect(who(el).map((w) => text(w.querySelector('.wname')))).toEqual(['Claude', 'ChatGPT']);
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('This computer');
    who(el)[1].click();
    await settle();
    await settle();
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('DESKTOP-PC');
    expect(text(el)).toContain('ChatGPT is on DESKTOP-PC: it starts there');
    expect(text(el.querySelector('.project.on .pname'))).toBe('No project');
    write(el, 'Write a post');
    startButton(el).click();
    await settle();
    expect(backend.bodyOf(`POST ${PROXY}/sessions`)).toMatchObject({
      cwd: '',
      prompt: 'Write a post',
      assistant: 'chatgpt',
    });
    expect(TestBed.inject(Router).url).toBe(`/session/gpt-new/on/${PEER_ID}`);
  });

  it('starts Claude here again, and leaves a computer the person chose', async () => {
    chatGptThere('missing');
    const el = await render();
    who(el)[1].click();
    await settle();
    who(el)[0].click();
    await settle();
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('This computer');
    expect(el.querySelector('.project.none')).toBeNull();
    // This computer, said by the person: it stays, and says what it lacks.
    wheres(el)
      .find((w) => text(w) === 'This computer')!
      .click();
    who(el)[1].click();
    await settle();
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('This computer');
    expect(el.querySelector('mc-chatgpt-card')).not.toBeNull();
  });

  it("uses this computer's own ChatGPT first", async () => {
    chatGptThere('ready');
    const el = await render();
    who(el)[1].click();
    await settle();
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('This computer');
    expect(text(el.querySelector('.project.on .ppath'))).toContain('Mother Claude');
  });

  /** What DESKTOP-PC says of its ChatGPT from now on. */
  const saysNow = async (state: string, more: object = {}) => {
    backend.routes.set(`${PROXY}/chatgpt`, () => ({
      status: 200,
      body: { enabled: true, state, minVersion: '0.180.0', refreshing: false },
    }));
    const chatgpt = { state, plan: 'plus', usedUp: false };
    backend.routes.set('/machines/resources', () => ({
      status: 200,
      body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt }, ...more }] },
    }));
    await TestBed.inject(ResourcesService).load();
    await settle();
    await settle();
  };

  it('asks the other computer again when it says something else of its ChatGPT', async () => {
    chatGptThere('missing');
    const el = await render();
    who(el)[1].click();
    await settle();
    await settle();
    write(el, 'Write a post');
    expect(startButton(el).disabled).toBe(false);
    await saysNow('signedOut');
    // It was sent there: with none that is ready any more, it stays there
    // and says so.
    expect(startButton(el).disabled).toBe(true);
    // Picked by hand, it is asked each time.
    const asked = () => backend.calls.filter((c) => c === `GET ${PROXY}/chatgpt`).length;
    const at = (name: string) => wheres(el).find((w) => text(w) === name)!;
    at('This computer').click();
    await settle();
    const before = asked();
    at('DESKTOP-PC').click();
    await settle();
    expect(asked()).toBe(before + 1);
  });

  it('stays where the person chose a project, whoever has more of the plan left', async () => {
    chatGptThere('missing');
    const el = await render();
    who(el)[1].click();
    await settle();
    await settle();
    [...el.querySelectorAll<HTMLButtonElement>('.project')]
      .find((p) => text(p).includes('mother-claude'))!
      .click();
    await settle();
    // Its own is ready now, and comes first otherwise.
    const own = TestBed.inject(ChatGptService);
    own.view.set({ enabled: true, state: 'ready', minVersion: '0.180.0', refreshing: false });
    await settle();
    expect(text(el.querySelector('.where.on:not(.who)'))).toBe('DESKTOP-PC');
    expect(text(el.querySelector('.project.on .pname'))).toBe('mother-claude');
  });

  it('goes by the plan as it is now, and by nothing of a computer that is silent', async () => {
    chatGptThere('ready');
    const el = await render();
    const places = TestBed.inject(ChatGptPlacesService);
    who(el)[1].click();
    await settle();
    expect(places.best()?.machine).toBe('');
    const own = TestBed.inject(ChatGptService);
    own.view.update((v) => ({ ...v!, usedUp: true }));
    await settle();
    expect(places.best()?.machine).toBe(PEER_ID);
    await saysNow('ready', { silent: 'offThere' });
    expect(places.elsewhere()).toEqual([]);
    expect(places.best()?.machine).toBe('');
  });

  it('says what the other computer refused', async () => {
    pairedMachines();
    backend.routes.set(`${PROXY}/sessions`, () => ({
      status: 403,
      body: {
        error: {
          code: 'grant_missing',
          message: 'This computer has not given yours the "control" permission.',
          grant: 'control',
        },
      },
    }));
    const el = await render();
    wheres(el)[1].click();
    await settle();
    startButton(el).click();
    await settle();
    expect(text(el.querySelector('.notice.error'))).toBe(
      'Could not start the session: DESKTOP-PC lets this computer watch its sessions, not drive them.',
    );
  });

  it("can't pick an offline computer, or one that lets this one watch only", async () => {
    TestBed.inject(MachinesService).apply(
      machinesView({
        enabled: true,
        peers: [
          peer({ online: false }),
          peer({
            id: PEER2_ID,
            name: 'BUILD-BOX',
            path: 'lan',
            theirGrants: {
              view: { lan: true, internet: true },
              control: { lan: false, internet: false },
              move: { lan: false, internet: false },
              run: { lan: false, internet: false },
              dangerous: { lan: false, internet: false },
            },
          }),
        ],
      }),
    );
    const el = await render();
    const [, desktop, build] = wheres(el);
    expect(text(desktop)).toBe('DESKTOP-PC (offline)');
    expect(desktop.disabled).toBe(true);
    expect(text(build)).toBe('BUILD-BOX (watch only)');
    expect(build.disabled).toBe(true);
  });

  it('is this computer only while no other is paired', async () => {
    const el = await render();
    expect(wheres(el)).toEqual([]);
    expect(text(startButton(el))).toBe('Start session');
    expect(backend.calls.filter((c) => c.includes('/machines'))).toEqual([]);
  });
});
