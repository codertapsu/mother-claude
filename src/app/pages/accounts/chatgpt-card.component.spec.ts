import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import {
  FakeBackend,
  asDesktop,
  asPhoneOf,
  flush,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { chatGptPlan, normalizeChatGpt, safeOpenAiUrl } from '../../core/chatgpt';
import { ChatGptService } from '../../core/chatgpt.service';
import { FolderPickerService } from '../../core/folder-picker.service';
import { hostOsSignal } from '../../core/i18n/i18n';
import { setActiveMock } from '../../core/mock/mock-api';
import { PEER_ID, pairedMachines } from '../../core/mock/remote.testing';
import { ChatGptCardComponent } from './chatgpt-card.component';

const NOW = Date.now();
const H = 3_600_000;

const base = { minVersion: '0.180.0', version: '0.180.0', place: 'app', refreshing: false };
const READY = {
  ...base,
  enabled: true,
  state: 'ready',
  images: true,
  account: { email: 'someone@example.com', plan: 'plus' },
  usage: {
    available: true,
    windows: [
      { key: 'five_hour', label: '5 hours', pct: 12, resetsAt: NOW + 2 * H },
      { key: 'seven_day', label: 'Weekly', pct: 97, resetsAt: NOW + 90 * H },
    ],
    fetchedAt: NOW - 120_000,
    refreshing: false,
  },
};

/** ChatGPT on Accounts (docs/CHATGPT.md): each of its states, what the
 * desktop can do about it, and what a phone reads instead. */
describe('ChatGptCardComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ChatGptCardComponent>;
  let view: object;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    hostOsSignal.set('macos');
    view = { ...base, enabled: false, state: 'off' };
    backend.routes.set('/chatgpt', (method, body) => {
      if (method === 'PUT')
        view = (body as { enabled: boolean }).enabled
          ? READY
          : { ...base, enabled: false, state: 'off' };
      return { status: 200, body: view };
    });
    backend.routes.set('/chatgpt/refresh', () => ({ status: 200, body: view }));
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
    hostOsSignal.set(undefined);
  });

  const el = () => fixture.nativeElement as HTMLElement;
  const text = () => (el().textContent ?? '').replace(/\s+/g, ' ').trim();
  const button = (label: string) =>
    [...el().querySelectorAll('button')].find((b) => b.textContent?.trim().includes(label));
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    fixture = TestBed.createComponent(ChatGptCardComponent);
    fixture.detectChanges();
    await settle();
  };

  it('says what it does and is turned on with one click', async () => {
    asDesktop();
    await render();
    expect(text()).toContain('What it reads goes to OpenAI.');
    expect(text()).toContain('Codex 0.180.0, from the ChatGPT app');
    button('Use ChatGPT')!.click();
    await settle();
    expect(backend.bodyOf('PUT /chatgpt')).toEqual({ enabled: true });
    expect(text()).toContain('ChatGPT Plus');
    expect(text()).toContain('someone@example.com');
    const meters = [...el().querySelectorAll('mc-plan-meter')];
    expect(meters.map((m) => m.getAttribute('aria-label'))).toEqual(['5 hours', 'Weekly']);
    expect(meters[1].getAttribute('data-tone')).not.toBe(meters[0].getAttribute('data-tone'));
    button('Turn off')!.click();
    await settle();
    expect(button('Use ChatGPT')).toBeTruthy();
  });

  it('tells a phone where to turn it on', async () => {
    asPhoneOf('macos');
    await render();
    expect(button('Use ChatGPT')).toBeUndefined();
    expect(text()).toContain('Turn it on in Mother Claude on the Mac.');
  });

  it('says how to get it when it is not there', async () => {
    asDesktop();
    view = { ...base, version: undefined, enabled: false, state: 'missing' };
    await render();
    expect(text()).toContain('ChatGPT is not on this Mac.');
    const link = el().querySelector('a')!;
    expect(link.href).toBe('https://chatgpt.com/download');
    expect(link.rel).toBe('noopener');
    view = READY;
    button('Look for it again')!.click();
    await settle();
    expect(text()).toContain('ChatGPT Plus');
  });

  it('says why one that is too old or does not start is not used', async () => {
    asDesktop();
    view = { ...base, enabled: false, state: 'tooOld', error: 'Update the ChatGPT app.' };
    await render();
    expect(el().querySelector('[role=alert]')?.textContent).toContain('Update the ChatGPT app.');
    expect(button('Turn off')).toBeUndefined();
    view = { ...base, enabled: true, state: 'failed', error: 'Codex did not start.' };
    button('Look for it again')!.click();
    await settle();
    expect(text()).toContain('Codex did not start.');
    expect(button('Turn off')).toBeTruthy();
  });

  it('signs in through the browser', async () => {
    asDesktop();
    view = { ...base, enabled: true, state: 'signedOut' };
    const link = 'https://auth.openai.com/oauth/authorize?state=x';
    backend.routes.set('/chatgpt/sign-in', (method) => {
      view = {
        ...base,
        enabled: true,
        state: 'signedOut',
        signIn: { state: method === 'POST' ? 'waiting' : 'cancelled', startedAt: NOW, link },
      };
      return { status: 202, body: {} };
    });
    backend.routes.set('/chatgpt/sign-in/open', () => ({ status: 200, body: {} }));
    await render();
    button('Sign in')!.click();
    await settle();
    expect(text()).toContain('Finish signing in to ChatGPT in your browser.');
    button('Open the page again')!.click();
    await settle();
    expect(backend.bodyOf('POST /chatgpt/sign-in/open')).toEqual({ browser: 'default' });
    button('Cancel')!.click();
    await settle();
    expect(backend.calls).toContain('DELETE /chatgpt/sign-in');
    expect(button('Sign in')).toBeTruthy();
    // One that failed says why.
    view = {
      ...base,
      enabled: true,
      state: 'signedOut',
      signIn: { state: 'failed', startedAt: NOW, error: 'refused' },
    };
    await TestBed.inject(ChatGptService).load();
    await settle();
    expect(text()).toContain('Signing in did not work: refused');
  });

  it('shows nothing on an older server', async () => {
    asDesktop();
    backend.routes.delete('/chatgpt');
    await render();
    expect(text()).toBe('');
  });

  it('says whose ChatGPT is used where this computer has none', async () => {
    view = { ...base, enabled: false, state: 'missing' };
    pairedMachines();
    const windows = [
      { key: 'five_hour', label: '5 hours', pct: 7 },
      { key: 'seven_day', label: 'Weekly', pct: 5 },
    ];
    const chatgpt = { state: 'ready', plan: 'plus', usedUp: false, windows };
    backend.routes.set('/machines/resources', () => ({
      status: 200,
      body: { here: {}, machines: [{ machine: PEER_ID, has: { chatgpt } }] },
    }));
    await render();
    const there = el().querySelector('.there');
    expect(there?.textContent).toContain('You use the ChatGPT on DESKTOP-PC');
    expect(there?.textContent).toContain('ChatGPT Plus · 5 hours 7 %, week 5 %');
    // How to have one here is still said.
    expect(text()).toContain('ChatGPT is not on this Mac');
  });

  it('lets the desktop choose the folder for conversations about no project', async () => {
    view = { ...READY, folder: '/Users/me/Mother Claude' };
    asDesktop();
    const picker = TestBed.inject(FolderPickerService);
    vi.spyOn(picker, 'available').mockReturnValue(true);
    vi.spyOn(picker, 'pick').mockResolvedValue('/Users/me/Talks');
    await render();
    expect(text()).toContain('Conversations about no project work in');
    let sent: unknown;
    backend.routes.set('/chatgpt', (method, body) => {
      if (method === 'PUT') {
        sent = body;
        view = { ...READY, ...(body as object) };
      }
      return { status: 200, body: view };
    });
    button('Change…')!.click();
    await settle();
    expect(sent).toEqual({ folder: '/Users/me/Talks' });
    expect(el().querySelector('.folder')?.textContent).toContain('Talks');
  });
});

describe("ChatGPT's view", () => {
  it('is read tolerantly', () => {
    expect(normalizeChatGpt(null)).toBeNull();
    expect(normalizeChatGpt({ state: 'something new' })).toBeNull();
    const v = normalizeChatGpt({
      state: 'ready',
      enabled: 1,
      account: { plan: 7 },
      usage: { windows: [{ key: 'a' }, { key: 'b', pct: 3 }, null] },
      signIn: { state: 'waiting', link: 'https://evil.example/openai.com' },
    })!;
    expect(v.enabled).toBe(false);
    expect(v.account).toEqual({});
    expect(v.usage?.windows).toEqual([{ key: 'b', label: 'b', pct: 3 }]);
    expect(v.signIn?.link).toBeUndefined();
  });

  it("opens only OpenAI's own pages", () => {
    expect(safeOpenAiUrl('https://auth.openai.com/x')).toBe('https://auth.openai.com/x');
    expect(safeOpenAiUrl('https://chatgpt.com/')).toBe('https://chatgpt.com/');
    for (const bad of [
      'http://auth.openai.com/x',
      'https://openai.com.evil.example/',
      'https://notopenai.com/',
      'https://user:pw@openai.com/',
      'javascript:alert(1)',
      7,
    ]) {
      expect(safeOpenAiUrl(bad)).toBeUndefined();
    }
  });

  it('names the plans', () => {
    expect(chatGptPlan('plus')).toBe('Plus');
    expect(chatGptPlan('prolite')).toBe('Pro Lite');
    expect(chatGptPlan('self_serve_business')).toBe('Self serve business');
    expect(chatGptPlan(undefined)).toBe('');
  });
});
