import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import {
  FakeBackend,
  asDesktop,
  asPhoneOf,
  flush,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { ChatGptFallback, normalizeChatGpt } from '../../core/chatgpt';
import { ChatGptService } from '../../core/chatgpt.service';
import { setActiveMock } from '../../core/mock/mock-api';
import { ChatGptFallbackComponent } from './chatgpt-fallback.component';

const READY = { enabled: true, state: 'ready', minVersion: '0.180.0', refreshing: false };
const DEFAULT: ChatGptFallback = {
  on: true,
  model: 'opus',
  effort: 'max',
  permissionMode: 'bypassPermissions',
};
const efforts = ['low', 'medium', 'high', 'max'];

/** How Claude goes on once ChatGPT's plan is used up, on Accounts. */
describe('ChatGptFallbackComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ChatGptFallbackComponent>;
  let view: Record<string, unknown>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    view = { ...READY, fallback: DEFAULT };
    backend.routes.set('/chatgpt', (method, body) => {
      if (method === 'PUT') view = { ...view, ...(body as object) };
      return { status: 200, body: view };
    });
    backend.routes.set('/defaults', () => ({
      status: 200,
      body: {
        account: 'default',
        model: 'opus',
        efforts,
        models: [
          { value: 'opus', label: 'Opus', newest: 'claude-opus-5-6', efforts },
          { value: 'haiku', label: 'Haiku', efforts: ['low'] },
        ],
      },
    }));
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const el = () => fixture.nativeElement as HTMLElement;
  const text = () => (el().textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    await TestBed.inject(ChatGptService)
      .refresh()
      .catch(() => undefined);
    TestBed.inject(ChatGptService).view.set(normalizeChatGpt(view));
    fixture = TestBed.createComponent(ChatGptFallbackComponent);
    fixture.detectChanges();
    await settle();
  };
  const select = (name: string) =>
    el().querySelector<HTMLSelectElement>(`select[name="${name}"]`) as HTMLSelectElement;
  const pick = async (s: HTMLSelectElement, value: string) => {
    s.value = value;
    s.dispatchEvent(new Event('change'));
    await settle();
  };
  const sent = () => (backend.bodyOf('PUT /chatgpt') as { fallback: ChatGptFallback }).fallback;

  it('shows what is set, and keeps each change at once', async () => {
    asDesktop();
    await render();
    expect(select('fallback-model').value).toBe('opus');
    expect(select('fallback-effort').value).toBe('max');
    const mode = select('fallback-mode');
    expect(mode.value).toBe('bypassPermissions');
    expect([...mode.options].map((o) => o.value)).not.toContain('plan');
    expect(text()).toContain('What was said goes to Anthropic then. Pictures wait.');

    await pick(mode, 'acceptEdits');
    expect(sent()).toEqual({ ...DEFAULT, permissionMode: 'acceptEdits' });
    // A model without that effort takes its own.
    await pick(select('fallback-model'), 'haiku');
    const own = { on: true, model: 'haiku', effort: null, permissionMode: 'acceptEdits' };
    expect(sent()).toEqual(own);
    expect(select('fallback-effort').value).toBe('');

    // Turned off, everything waits and there is nothing to choose.
    el().querySelector<HTMLInputElement>('input[type="checkbox"]')!.click();
    await settle();
    expect(sent().on).toBe(false);
    expect(select('fallback-mode')).toBeNull();
    expect(text()).toContain('Its roles in teams wait until there is room again');
  });

  it('is only read on a phone, and nowhere with an older server', async () => {
    asPhoneOf('macos');
    await render();
    expect(el().querySelector('select, input')).toBeNull();
    expect(text()).toContain('Claude goes on: claude-opus-5-6 · Max · Bypass permissions.');
    fixture.destroy();
    view = READY;
    await render();
    expect(text()).toBe('');
  });

  it('reads whether the plan is used up, and until when', () => {
    const v = normalizeChatGpt({ ...READY, usedUp: true, usedUpUntil: 5 });
    expect([v?.usedUp, v?.usedUpUntil]).toEqual([true, 5]);
    expect(normalizeChatGpt(READY)?.usedUp).toBeUndefined();
  });
});
