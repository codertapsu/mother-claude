import { Component, signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap, provideRouter } from '@angular/router';

import { ChatGptService } from '../../core/chatgpt.service';
import { FolderChoiceService } from '../../core/folder-choice.service';
import { MachinesService } from '../../core/machines.service';
import {
  FakeBackend,
  asDesktop,
  flush,
  serveAccounts,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { PEER_ID, remoteSession } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { machinesView, peer } from '../machines/machines.testing';
import { ChatGptAppSheetComponent } from './chatgpt-app-sheet.component';
import { NewSessionComponent } from './new-session.component';

@Component({ template: '' })
class BlankComponent {}

const text = (el: Element | null | undefined) =>
  (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

/** Type the first message. */
function write(el: HTMLElement, words: string): void {
  const box = el.querySelector('textarea')!;
  box.value = words;
  box.dispatchEvent(new Event('input'));
}

describe('NewSessionComponent with ChatGPT', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<NewSessionComponent>;
  let state: string;

  const setUp = (params: Record<string, string> = {}) => {
    backend = new FakeBackend();
    useFakeServer(backend, [
      provideRouter([
        { path: 'session/:id', component: BlankComponent },
        { path: '', component: BlankComponent },
      ]),
      {
        provide: ActivatedRoute,
        useValue: { snapshot: { queryParamMap: convertToParamMap(params) } },
      },
    ]);
    serveAccounts(backend, buildAccounts(Date.now(), true));
    backend.routes.set('/projects', () => ({
      status: 200,
      body: { projects: [{ name: 'site', path: '/Users/me/dev/site', lastActivityAt: 1 }] },
    }));
    backend.routes.set('/chatgpt', () => ({
      status: 200,
      body: { enabled: state !== 'off', state, minVersion: '0.180.0', refreshing: false },
    }));
    backend.routes.set('/chatgpt/models', () => ({
      status: 200,
      body: {
        models: [
          { id: 'gpt-6.3-astra', name: 'GPT-6.3-Astra', isDefault: true, efforts: [{ id: 'low' }] },
        ],
      },
    }));
    backend.routes.set('/sessions', () => ({ status: 201, body: { id: 'gpt-1' } }));
  };
  const render = async () => {
    fixture = TestBed.createComponent(NewSessionComponent);
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await flush();
    }
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const heads = (el: HTMLElement) => [...el.querySelectorAll('section.card > h2')].map(text);
  const start = (el: HTMLElement) => el.querySelector('.actions .btn.primary') as HTMLButtonElement;

  beforeEach(() => (state = 'ready'));
  afterEach(() => setActiveMock(null));

  it('is as before where ChatGPT is not', async () => {
    state = 'missing';
    setUp();
    const el = await render();
    expect(heads(el)).toEqual(['Project', 'Account', 'Options']);
    start(el).click();
    await flush();
    expect('assistant' in (backend.bodyOf('POST /sessions') as object)).toBe(false);
  });

  it('never starts Claude in place of a ChatGPT that is not there', async () => {
    state = 'missing';
    setUp({ assistant: 'chatgpt' });
    const el = await render();
    expect(text(el.querySelector('mc-chatgpt-card'))).toContain('ChatGPT is not on this');
    write(el, 'A post, please');
    fixture.detectChanges();
    expect(start(el).disabled).toBe(true);
    // Claude is a choice to make.
    [...el.querySelectorAll<HTMLButtonElement>('.who')][0].click();
    fixture.detectChanges();
    expect(start(el).disabled).toBe(false);
  });

  it('keeps what was chosen for each while you look at the other', async () => {
    setUp({ assistant: 'chatgpt' });
    const el = await render();
    const access = () =>
      [...el.querySelectorAll('mc-chatgpt-options select')].pop() as HTMLSelectElement;
    access().value = 'read';
    access().dispatchEvent(new Event('change'));
    const who = [...el.querySelectorAll<HTMLButtonElement>('.who')];
    who[0].click();
    fixture.detectChanges();
    expect(el.querySelector<HTMLElement>('mc-chatgpt-options')!.hidden).toBe(true);
    who[1].click();
    fixture.detectChanges();
    expect(el.querySelector<HTMLElement>('mc-launch-options')!.hidden).toBe(true);
    expect(access().value).toBe('read');
  });

  it('asks for the models again once ChatGPT is ready', async () => {
    state = 'off';
    setUp({ assistant: 'chatgpt' });
    const models = backend.routes.get('/chatgpt/models')!;
    backend.routes.set('/chatgpt/models', () => ({ status: 409, body: {} }));
    const el = await render();
    const options = () => el.querySelector<HTMLSelectElement>('mc-chatgpt-options select')!.options;
    expect(options()).toHaveLength(1);
    backend.routes.set('/chatgpt/models', models);
    state = 'ready';
    await TestBed.inject(ChatGptService).load();
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    expect(options()).toHaveLength(2);
  });

  it('starts a ChatGPT conversation with its own options', async () => {
    setUp();
    const el = await render();
    expect(heads(el)[0]).toBe('Assistant');
    [...el.querySelectorAll<HTMLButtonElement>('.who')][1].click();
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    expect(heads(el)).toEqual(['Assistant', 'Project', 'Options']);
    // It begins with a message: nothing starts without one.
    expect(start(el).disabled).toBe(true);
    write(el, 'Write a post');
    fixture.detectChanges();
    expect(start(el).disabled).toBe(false);
    const [model, effort, access] = [...el.querySelectorAll('mc-chatgpt-options select')] as [
      HTMLSelectElement,
      HTMLSelectElement,
      HTMLSelectElement,
    ];
    expect(text(model.options[0])).toBe('Default — gpt-6.3-astra');
    // A device without the dangerous right.
    expect([...access.options].map((o) => o.disabled)).toEqual([false, false, true]);
    effort.value = 'low';
    effort.dispatchEvent(new Event('change'));
    access.value = 'read';
    access.dispatchEvent(new Event('change'));
    fixture.detectChanges();
    const went = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    start(el).click();
    await flush();
    expect(backend.bodyOf('POST /sessions')).toEqual({
      cwd: '/Users/me/dev/site',
      prompt: 'Write a post',
      assistant: 'chatgpt',
      effort: 'low',
      access: 'read',
    });
    expect(went).toHaveBeenCalledWith(['/session', 'gpt-1']);
  });

  it('tells ChatGPT which session to ask, and starts beside it', async () => {
    setUp({ assistant: 'chatgpt', about: 'claude-1' });
    const session = remoteSession('claude-1', { title: 'Shop', cwd: '/Users/me/dev/shop' });
    vi.spyOn(TestBed.inject(RealtimeService), 'session').mockReturnValue(signal(session));
    const el = await render();
    expect(text(el.querySelector('.about'))).toContain('About the session “Shop”');
    write(el, 'Write a post on what is new');
    fixture.detectChanges();
    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    start(el).click();
    await flush();
    const sent = backend.bodyOf('POST /sessions') as { cwd: string; prompt: string };
    expect(sent.cwd).toBe('/Users/me/dev/shop');
    expect(sent.prompt).toContain('the Claude session “Shop” (id claude-1)');
    expect(sent.prompt).toMatch(/session_ask .*\n\nWrite a post on what is new$/s);
    // It can be taken out again: only the words go.
    el.querySelector<HTMLButtonElement>('.about button')!.click();
    fixture.detectChanges();
    expect(el.querySelector('.about')).toBeNull();
    start(el).click();
    await flush();
    expect((backend.bodyOf('POST /sessions') as { prompt: string }).prompt).toBe(
      'Write a post on what is new',
    );
  });

  it("asks a session's own computer for one that is in no list, by the name that computer has", async () => {
    setUp({ assistant: 'chatgpt', about: 'old-1', on: PEER_ID });
    TestBed.inject(MachinesService).apply(
      machinesView({
        enabled: true,
        peers: [peer({ name: 'The PC upstairs', ownName: 'DESKTOP-PC' })],
      }),
    );
    // Used last week: only its computer still knows it.
    const old = remoteSession('old-1', { title: 'Shop', cwd: 'D:\\dev\\shop' });
    backend.routes.set(`/machines/${PEER_ID}/proxy/sessions/old-1`, () => ({
      status: 200,
      body: old,
    }));
    const el = await render();
    expect(text(el.querySelector('.about'))).toContain('About the session “Shop”');
    write(el, 'What is new?');
    fixture.detectChanges();
    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    start(el).click();
    await flush();
    const { prompt } = backend.bodyOf('POST /sessions') as { prompt: string };
    expect(prompt).toContain('“Shop” (id old-1) on the computer DESKTOP-PC');
    expect(prompt).not.toContain('upstairs');
  });

  it('says what it needs while it is not ready, and starts nothing', async () => {
    state = 'off';
    setUp({ assistant: 'chatgpt' });
    asDesktop();
    const el = await render();
    expect(text(el.querySelector('mc-chatgpt-card'))).toContain('Use ChatGPT');
    expect(start(el).disabled).toBe(true);
    expect(el.querySelector('.bring')).toBeNull();
  });
});

describe('ChatGptAppSheetComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ChatGptAppSheetComponent>;
  const NEW = '01a2a2ff-6ce1-7232-b145-765a21c1fc48';
  const HERE = '01a2a2ff-6ce1-7232-b145-765a21c1fc49';
  const AWAY = '01a2a2ff-6ce1-7232-b145-765a21c1fc50';

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    backend.routes.set('/chatgpt/conversations', (_method, _body, url) => ({
      status: 200,
      body: url?.searchParams.get('after')
        ? { conversations: [{ id: AWAY, name: 'Old', cwd: '/gone', updatedAt: 1 }] }
        : {
            conversations: [
              { id: NEW, name: 'Names', cwd: '/w/site', updatedAt: 2, folderHere: true },
              { id: HERE, name: 'FAQ', cwd: '/w/docs', here: true, folderHere: true },
            ],
            next: 'c2',
          },
    }));
  });
  afterEach(() => setActiveMock(null));

  const render = async () => {
    fixture = TestBed.createComponent(ChatGptAppSheetComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const rows = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>('.conv')];

  it('brings one in and opens it; one that is here just opens', async () => {
    backend.routes.set(`/chatgpt/conversations/${NEW}/bring`, () => ({
      status: 201,
      body: { id: NEW },
    }));
    const went = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const el = await render();
    expect(rows(el).map((r) => text(r.querySelector('.cname')))).toEqual(['Names', 'FAQ']);
    expect(text(rows(el)[1])).toContain('In your list');
    rows(el)[0].click();
    await flush();
    expect(backend.calls).toContain(`POST /chatgpt/conversations/${NEW}/bring`);
    expect(went).toHaveBeenLastCalledWith(['/session', NEW]);
    fixture.detectChanges();
    rows(el)[1].click();
    await flush();
    expect(backend.calls).not.toContain(`POST /chatgpt/conversations/${HERE}/bring`);
    expect(went).toHaveBeenLastCalledWith(['/session', HERE]);
  });

  it('asks where it works when its folder is not here', async () => {
    let folder: unknown;
    backend.routes.set(`/chatgpt/conversations/${NEW}/bring`, (_method, body) => {
      folder = (body as { folder?: string }).folder;
      return folder
        ? { status: 201, body: { id: NEW } }
        : {
            status: 409,
            body: { error: { code: 'folder_elsewhere', message: 'Where?', recorded: '/w/site' } },
          };
    });
    const ask = vi
      .spyOn(TestBed.inject(FolderChoiceService), 'ask')
      .mockResolvedValue('/Users/me/dev/site');
    const went = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const el = await render();
    rows(el)[0].click();
    await flush();
    await flush();
    expect(ask.mock.calls[0][0].recorded).toBe('/w/site');
    expect(folder).toBe('/Users/me/dev/site');
    expect(went).toHaveBeenCalledWith(['/session', NEW]);
  });

  it('says why one could not be brought in, and stays open', async () => {
    backend.routes.set(`/chatgpt/conversations/${NEW}/bring`, () => ({
      status: 403,
      body: { error: { code: 'untrusted_cwd', message: 'This folder is not trusted yet.' } },
    }));
    const el = await render();
    const closed = vi.fn();
    fixture.componentInstance.closed.subscribe(closed);
    rows(el)[0].click();
    await flush();
    fixture.detectChanges();
    expect(text(el.querySelector('.notice.error'))).toContain('not trusted yet');
    expect(rows(el)[0].disabled).toBe(false);
    expect(closed).not.toHaveBeenCalled();
  });

  it('shows the next page after the first, and searches', async () => {
    const el = await render();
    el.querySelector<HTMLButtonElement>('mc-sheet .btn.small')?.click();
    await flush();
    fixture.detectChanges();
    expect(rows(el).map((r) => text(r.querySelector('.cname')))).toEqual(['Names', 'FAQ', 'Old']);
    const box = el.querySelector('input[type="search"]') as HTMLInputElement;
    box.value = 'faq';
    box.dispatchEvent(new Event('input'));
    await new Promise((r) => setTimeout(r, 350));
    await flush();
    expect(backend.urls.at(-1)).toBe('/chatgpt/conversations?q=faq');
  });
});
