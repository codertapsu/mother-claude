import { Component, signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { PEER_ID, pairedMachines, remoteSession } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { ChatGptPageComponent } from './chatgpt-page.component';

@Component({ template: '' })
class BlankComponent {}

/** The ChatGPT page: say it, and the conversation starts. */
describe('ChatGptPageComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ChatGptPageComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [
      provideRouter([
        { path: 'session/:id', component: BlankComponent },
        { path: 'session/:id/on/:machine', component: BlankComponent },
      ]),
    ]);
    asDesktop();
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const chatGpt = (state: string, more: object = {}) =>
    backend.routes.set('/chatgpt', () => ({
      status: 200,
      body: {
        enabled: state === 'ready',
        state,
        minVersion: '0.180.0',
        refreshing: false,
        ...(state === 'ready' ? { account: { plan: 'plus' }, folder: '/Users/me/MC' } : {}),
        ...more,
      },
    }));
  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    fixture = TestBed.createComponent(ChatGptPageComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const say = async (el: HTMLElement, words: string) => {
    const box = el.querySelector('textarea')!;
    box.value = words;
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    el.querySelector<HTMLButtonElement>('button[type=submit]')!.click();
    await settle();
  };

  it('starts one here at once, about no project', async () => {
    chatGpt('ready');
    backend.routes.set('/sessions', () => ({ status: 201, body: { id: 'gpt-1' } }));
    const el = await render();
    expect(text(el.querySelector('.on'))).toBe('On this computer · ChatGPT Plus');
    expect(el.querySelector<HTMLButtonElement>('button[type=submit]')!.disabled).toBe(true);
    await say(el, 'Name my app');
    expect(backend.bodyOf('POST /sessions')).toEqual({
      cwd: '',
      prompt: 'Name my app',
      assistant: 'chatgpt',
    });
    expect(TestBed.inject(Router).url).toBe('/session/gpt-1');
  });

  it('starts it on the computer that has ChatGPT', async () => {
    chatGpt('missing');
    pairedMachines();
    const chatgpt = { state: 'ready', plan: 'plus', usedUp: false };
    backend.routes.set('/machines/resources', () => ({
      status: 200,
      body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt } }] },
    }));
    const proxy = `/machines/${PEER_ID}/proxy`;
    backend.routes.set(`${proxy}/sessions`, () => ({ status: 201, body: { id: 'gpt-2' } }));
    const el = await render();
    expect(text(el.querySelector('.on'))).toBe('On DESKTOP-PC · ChatGPT Plus');
    await say(el, 'Name my app');
    expect(backend.bodyOf(`POST ${proxy}/sessions`)).toMatchObject({ assistant: 'chatgpt' });
    expect(TestBed.inject(Router).url).toBe(`/session/gpt-2/on/${PEER_ID}`);
  });

  const tonight = new Date().setHours(23, 59, 0, 0);
  it.each([
    // (An older computer does not say until when, nor does OpenAI always.)
    [undefined, /^This ChatGPT plan is used up for now\.$/],
    [tonight, /^This ChatGPT plan is used up until .*59.*\.$/],
  ])('says that its plan is used up, and until when (%s)', async (usedUpUntil, words) => {
    chatGpt('missing');
    pairedMachines();
    const chatgpt = { state: 'ready', plan: 'plus', usedUp: true, usedUpUntil };
    backend.routes.set('/machines/resources', () => ({
      status: 200,
      body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt } }] },
    }));
    const el = await render();
    expect(text(el.querySelector('.notice.warn'))).toMatch(words);
    // Nobody knows whether Claude goes on there.
    const box = el.querySelector('textarea')!;
    box.value = 'Name my app';
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(el.querySelector<HTMLButtonElement>('button[type=submit]')!.disabled).toBe(true);
  });

  it('starts one that Claude goes on with while its plan is used up', async () => {
    const fallback = {
      on: true,
      model: 'opus',
      effort: 'max',
      permissionMode: 'bypassPermissions',
    };
    chatGpt('ready', { usedUp: true, usedUpUntil: tonight, fallback });
    backend.routes.set('/sessions', () => ({ status: 201, body: { id: 'gpt-1' } }));
    const el = await render();
    expect(text(el.querySelector('.notice.warn'))).toMatch(
      /^This ChatGPT plan is used up until .*59.*: Claude goes on with what you start now\. Pictures wait\.$/,
    );
    await say(el, 'Name my app');
    expect(backend.bodyOf('POST /sessions')).toMatchObject({ assistant: 'chatgpt' });
  });

  it('starts none while its plan is used up and everything waits for it', async () => {
    const fallback = { on: false, model: 'opus', permissionMode: 'default' };
    chatGpt('ready', { usedUp: true, fallback });
    const el = await render();
    expect(text(el.querySelector('.notice.warn'))).toBe('This ChatGPT plan is used up for now.');
    await say(el, 'Name my app');
    expect(backend.calls).not.toContain('POST /sessions');
  });

  it('says what it takes where there is none, and lists only its own conversations', async () => {
    chatGpt('missing');
    const sessions = [remoteSession('claude-1'), remoteSession('gpt-1', { assistant: 'chatgpt' })];
    const realtime = TestBed.inject(RealtimeService);
    Object.defineProperty(realtime, 'sessions', { value: signal(sessions) });
    const el = await render();
    expect(el.querySelector('form')).toBeNull();
    expect(text(el.querySelector('mc-chatgpt-card'))).toContain('ChatGPT is not on this');
    expect(el.querySelectorAll('mc-session-card')).toHaveLength(1);
  });
});
