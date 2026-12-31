import { Type } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import {
  FakeBackend,
  asDesktop,
  flush,
  serveAccounts,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { chatGptCaps, chatGptSession } from '../../core/mock/mock-chatgpt';
import { SessionDetail, SessionSummary } from '../../core/models';
import { NoticeService } from '../../core/notice.service';
import { RealtimeService } from '../../core/realtime.service';
import { resetClock } from '../../shared/util';
import { ComposerComponent } from './composer.component';
import { SessionChipsComponent } from './session-chips.component';
import { SessionContext } from './session-context';
import { SessionHeaderComponent } from './session-header.component';
import { WentOnBannerComponent } from './went-on-banner.component';

const ID = '01a2a2ff-6ce1-7232-b145-765a21c1fc48';

/** The session page's parts for a ChatGPT conversation (docs/CHATGPT.md). */
describe('A ChatGPT conversation on its page', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([]), SessionContext]);
    serveAccounts(backend, buildAccounts(Date.now(), true));
    backend.routes.set('/chatgpt/models', () => ({
      status: 200,
      body: {
        models: [
          {
            id: 'gpt-6.3-astra',
            name: 'GPT-6.3-Astra',
            isDefault: true,
            efforts: [{ id: 'low' }, { id: 'high' }, { id: 'ultra' }],
          },
          { id: 'gpt-6-luna', name: 'GPT-6-Luna', efforts: [{ id: 'minimal' }, { id: 'low' }] },
        ],
      },
    }));
    for (const path of ['access', 'model', 'effort', 'rm', 'stop']) {
      backend.routes.set(`/sessions/${ID}/${path}`, () => ({ status: 200, body: { ok: true } }));
    }
    (
      TestBed.inject(RealtimeService) as unknown as { connectionS: { set(v: string): void } }
    ).connectionS.set('limited');
  });
  afterEach(() => setActiveMock(null));

  const open = (over: Partial<SessionSummary> = {}) => {
    const ctx = TestBed.inject(SessionContext);
    ctx.id.set(ID);
    ctx.detail.set({
      ...chatGptSession(Date.now(), { id: ID, title: 'A post', ...over }),
    } as SessionDetail);
    return ctx;
  };
  const show = async <T>(type: Type<T>) => {
    const fixture = TestBed.createComponent(type);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  };
  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const options = (s: HTMLSelectElement | null) =>
    [...(s?.options ?? [])].filter((o) => o.value).map((o) => o.value);
  const pick = async (s: HTMLSelectElement | null, value: string) => {
    if (!s) throw new Error('no such picker');
    s.value = value;
    s.dispatchEvent(new Event('change'));
    await flush();
  };

  it("has ChatGPT's own models and efforts, and what it may do", async () => {
    asDesktop();
    open();
    const { el, fixture } = await show(SessionChipsComponent);
    const picker = (label: string) =>
      el.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`);
    expect(options(picker('Model'))).toEqual(['gpt-6.3-astra', 'gpt-6-luna']);
    expect(options(picker('Effort'))).toEqual(['low', 'high', 'ultra']);
    expect(options(picker('What ChatGPT may do'))).toEqual(['read', 'folder', 'full']);
    expect(picker('Permission mode')).toBeNull();
    expect(text(el)).not.toMatch(/Ultracode|Thinking/);
    expect(text(el)).toContain('Work in this folder');

    await pick(picker('What ChatGPT may do'), 'read');
    expect(backend.bodyOf(`POST /sessions/${ID}/access`)).toEqual({ access: 'read' });
    await pick(picker('Model'), 'gpt-6-luna');
    expect(backend.bodyOf(`POST /sessions/${ID}/model`)).toEqual({ model: 'gpt-6-luna' });

    // Another model's efforts are its own; a closed one's settings change too.
    open({ model: { id: 'gpt-6-luna', label: 'GPT-6-Luna' }, live: false, status: 'ended' });
    fixture.detectChanges();
    expect(options(picker('Effort'))).toEqual(['minimal', 'low']);
    await pick(picker('Effort'), 'minimal');
    expect(backend.bodyOf(`POST /sessions/${ID}/effort`)).toEqual({ effort: 'minimal' });
  });

  it('offers full access only where dangerous actions are allowed', async () => {
    open({ access: 'full', permissionMode: 'bypassPermissions' });
    const { el } = await show(SessionChipsComponent);
    const full = el.querySelector<HTMLOptionElement>('option[value="full"]');
    expect(full?.disabled).toBe(true);
    expect(el.querySelector('.pick.danger')?.textContent).toContain('Full access');
  });

  it('shows whose files it changes while it is a role of a team, and no choice', async () => {
    asDesktop();
    open({ access: 'read', accessFixed: true });
    const { el } = await show(SessionChipsComponent);
    expect(el.querySelector('select[aria-label="What ChatGPT may do"]')).toBeNull();
    expect(text(el.querySelector('[data-role="access-fixed"]'))).toBe('Its role’s files');
    // Its model stays to be chosen.
    expect(el.querySelector('select[aria-label="Model"]')).not.toBeNull();
  });

  it("has a menu without Claude Code's actions", async () => {
    asDesktop();
    open();
    const router = TestBed.inject(Router);
    const went = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    backend.routes.set(`/sessions/${ID}/continue`, () => ({
      status: 201,
      body: { id: 'copy', forked: true },
    }));
    const { el, fixture } = await show(SessionHeaderComponent);
    expect(text(el.querySelector('.nameline'))).toContain('ChatGPT');
    const act = async (name: string) => {
      el.querySelector<HTMLButtonElement>('[aria-label="Session menu"]')?.click();
      fixture.detectChanges();
      el.querySelector<HTMLButtonElement>(`[data-act="${name}"]`)?.click();
      await flush();
      fixture.detectChanges();
    };
    el.querySelector<HTMLButtonElement>('[aria-label="Session menu"]')?.click();
    fixture.detectChanges();
    const menu = text(el.querySelector('.menu'));
    for (const there of ['Go on in a copy', 'Take it out of this list', 'Close it here', 'Rename…'])
      expect(menu).toContain(there);
    for (const gone of ['Delete…', 'Move or copy', 'Pause', 'claude --resume', 'Switch account'])
      expect(menu).not.toContain(gone);

    await act('copy');
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({ fork: true });
    expect(went).toHaveBeenCalledWith(['/session', 'copy']);
    await act('close');
    expect(backend.calls).toContain(`POST /sessions/${ID}/stop`);
    await act('forget');
    expect(backend.calls).toContain(`POST /sessions/${ID}/rm`);
    expect(went).toHaveBeenCalledWith(['/']);
  });

  it('says where Claude went on with it, and opens that when something is said', async () => {
    const until = new Date().setHours(23, 58, 0, 0);
    const now = { session: 'claudes', at: 1, until, now: true };
    open({ control: chatGptCaps(), wentOn: now });
    const banner = await show(WentOnBannerComponent);
    expect(text(banner.el.querySelector('span'))).toBe(
      `ChatGPT’s plan is used up until ${resetClock(until)}. Claude goes on with this conversation, and what you write here goes there.`.replace(
        /\s/g,
        ' ',
      ),
    );
    expect(banner.el.querySelector('a')?.getAttribute('href')).toBe('/session/claudes');
    // Once what is said is ChatGPT's again, it only says where that was.
    open({ wentOn: { ...now, now: false } });
    banner.fixture.detectChanges();
    expect(text(banner.el)).toContain('Claude went on with this conversation while');
    open({ control: chatGptCaps() });
    banner.fixture.detectChanges();
    expect(text(banner.el)).toBe('');

    const { el, fixture } = await show(ComposerComponent);
    const went = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    backend.routes.set(`/sessions/${ID}/message`, () => ({
      status: 200,
      body: { delivery: 'sent', messageId: 'm', session: 'claudes' },
    }));
    const box = el.querySelector('textarea') as HTMLTextAreaElement;
    expect(box.placeholder).toBe('Message ChatGPT…');
    open({ control: chatGptCaps(), wentOn: now });
    fixture.detectChanges();
    expect(box.placeholder).toBe('Message Claude…');
    box.value = 'And a title';
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    el.querySelector<HTMLButtonElement>('.send')?.click();
    await flush();
    expect(went).toHaveBeenCalledWith(['/session', 'claudes']);
  });

  it('writes to ChatGPT, and offers a copy when its app has it open', async () => {
    open({ control: chatGptCaps() });
    const { el, fixture } = await show(ComposerComponent);
    const box = el.querySelector('textarea') as HTMLTextAreaElement;
    expect(box.placeholder).toBe('Message ChatGPT…');
    backend.routes.set(`/sessions/${ID}/message`, () => ({
      status: 409,
      body: { error: { code: 'chatgpt_open_elsewhere', message: 'open in the app' } },
    }));
    box.value = 'Make it shorter';
    box.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    el.querySelector<HTMLButtonElement>('.send')?.click();
    await flush();
    const toast = TestBed.inject(NoticeService).toasts().at(-1);
    expect(toast?.title).toBe('Not sent');
    expect(toast?.action?.label).toBe('Go on in a copy');

    const went = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    backend.routes.set(`/sessions/${ID}/continue`, () => ({
      status: 201,
      body: { id: 'copy', forked: true },
    }));
    toast?.action?.run();
    await flush();
    expect(backend.bodyOf(`POST /sessions/${ID}/continue`)).toEqual({
      prompt: 'Make it shorter',
      fork: true,
    });
    expect(went).toHaveBeenCalledWith(['/session', 'copy']);
  });
});
