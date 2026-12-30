import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { useLanguage } from '../core/i18n/i18n';
import { FakeBackend, asDesktop, flush, me, useFakeServer } from '../core/mock/fake-server.testing';
import { setActiveMock } from '../core/mock/mock-api';
import { GrantOffer, PendingItem } from '../core/models';
import { RealtimeService } from '../core/realtime.service';
import { sessionTalkDetail, sessionTalkInput } from '../core/session-talk';
import { PendingCardComponent, pendingTitle } from './pending-card.component';

const OTHER = 'f6a178a5-8c73-41cc-a6b9-908469891531';

/** What Mother Claude can remember of the answer: talking to sessions. */
const offer: GrantOffer = {
  kind: 'sessions',
  session: 's1',
  sessionName: 'Docs writer',
  project: '/Users/me/dev/app',
  projectName: 'app',
};

/** A message to another session, as `mcp::sessions::approve` raises it. */
const send = (over: Partial<PendingItem> = {}): PendingItem => ({
  id: 'req-send',
  sessionId: 's1',
  kind: 'permission',
  source: 'session',
  toolName: 'session_send',
  title: 'Message the session “Video dubbing” on DESKTOP-PC',
  detail: '“Docs writer” sends: Please check the French subtitles.',
  input: {
    action: 'send',
    session: OTHER,
    sessionName: 'Video dubbing',
    sessionProject: 'multilingual-dubbed-video',
    folder: 'D:\\development\\projects\\multilingual-dubbed-video',
    computer: 'DESKTOP-PC',
    machine: '0123456789abcdef0123456789abcdef',
    here: false,
    live: true,
    status: 'idle',
    permissionMode: 'default',
    message: 'Please check the French subtitles.',
    from: 'Docs writer',
    fromSession: 's1',
    project: '/Users/me/dev/app',
    projectName: 'app',
  },
  suggestions: [],
  dangerous: false,
  answerable: true,
  createdAt: Date.now(),
  grant: offer,
  ...over,
});

describe('PendingCardComponent: a session working with another', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    backend.routes.set('/sessions/s1/respond', () => ({ status: 200, body: { ok: true } }));
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const buttons = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>('button')];
  const button = (el: HTMLElement, label: string) =>
    buttons(el).find((b) => text(b).startsWith(label));
  const render = (item: PendingItem) => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', item);
    fixture.detectChanges();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  };
  const goLive = async () => {
    const rt = TestBed.inject(RealtimeService);
    await rt.start();
    backend.last.open();
    backend.last.frame({ t: 'hello', v: 2, me: me(), serverTime: Date.now() });
    await flush();
  };
  const choices = (el: HTMLElement) =>
    [...el.querySelectorAll<HTMLButtonElement>('mc-remember-panel .choice')].map((b) => ({
      label: text(b.querySelector('.clabel')),
      enabled: !b.disabled,
    }));

  it('names the session, where it is, and the message', () => {
    const { el } = render(send());
    expect(text(el.querySelector('.title'))).toBe(
      'Message the session “Video dubbing” on DESKTOP-PC?',
    );
    const body = text(el.querySelector('mc-session-talk-action'));
    expect(body).toContain('Video dubbing');
    expect(body).toContain('running');
    expect(body).toContain(OTHER);
    expect(body).toContain('multilingual-dubbed-video');
    expect(body).toContain('DESKTOP-PC');
    expect(body).toContain('Please check the French subtitles.');
    expect(body).toContain('saying which session sent it');
    expect(text(el)).toContain('another session');
  });

  it('words a read, a question and a start', () => {
    let el = render(
      send({
        id: 'req-read',
        toolName: 'session_read',
        input: { ...(send().input as object), action: 'read', message: undefined, last: 5 },
      }),
    ).el;
    expect(text(el.querySelector('.title'))).toBe(
      'Read the session “Video dubbing” on DESKTOP-PC?',
    );
    expect(text(el.querySelector('mc-session-talk-action'))).toContain('Its last 5 messages');
    el = render(
      send({
        id: 'req-ask',
        input: { ...(send().input as object), action: 'ask', here: true, live: false },
      }),
    ).el;
    expect(text(el.querySelector('.title'))).toBe('Ask the session “Video dubbing”?');
    const body = text(el.querySelector('mc-session-talk-action'));
    expect(body).toContain('this session waits for the answer');
    expect(body).toContain('It is not running');
    const later = send({
      id: 'req-ask-later',
      input: { ...(send().input as object), action: 'ask', later: true },
    });
    expect(text(render(later).el.querySelector('mc-session-talk-action'))).toContain(
      'the answer comes to this session by itself, as a message',
    );
    el = render(
      send({
        id: 'req-start',
        input: {
          action: 'start',
          sessionProject: 'app',
          folder: '/Users/me/dev/app',
          computer: 'Studio',
          here: true,
          message: 'Write the release notes.',
        },
      }),
    ).el;
    expect(text(el.querySelector('.title'))).toBe('Start a session in app?');
    expect(text(el.querySelector('mc-session-talk-action'))).toContain('Write the release notes.');
  });

  it('remembers talking to sessions from this session for anyone, wider with the dangerous right', async () => {
    await goLive();
    let { el, fixture } = render(send());
    button(el, 'Allow for…')!.click();
    fixture.detectChanges();
    expect(choices(el)).toEqual([
      { label: 'From this session', enabled: true },
      { label: 'From app', enabled: false },
      // It applies where the asking session runs: this computer.
      { label: 'From every session on this computer', enabled: false },
    ]);
    expect(button(el, 'Only matching…')).toBeUndefined();
    button(el, 'From this session')!.click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf('POST /sessions/s1/respond')).toEqual({
      requestId: 'req-send',
      decision: 'allow',
      remember: { scope: 'session' },
    });
    fixture.destroy();

    asDesktop();
    ({ el, fixture } = render(send({ id: 'req-send-2' })));
    button(el, 'Allow for…')!.click();
    fixture.detectChanges();
    expect(choices(el).every((c) => c.enabled)).toBe(true);
  });

  it('marks a message to a session without prompts dangerous, remembered only saying so', async () => {
    await goLive();
    const dangerous = (id: string) =>
      send({
        id,
        dangerous: true,
        dangerousReason: '“Video dubbing” runs without permission prompts (bypassPermissions).',
        input: { ...(send().input as object), permissionMode: 'bypassPermissions' },
        grant: { ...offer, ungated: true },
      });
    // A phone without the dangerous right: neither answer.
    let { el, fixture } = render(dangerous('req-d1'));
    expect(text(el)).toContain('dangerous');
    expect(text(el)).toContain('runs without permission prompts');
    expect(button(el, 'Allow once')?.disabled).toBe(true);
    expect(button(el, 'Allow for…')?.disabled).toBe(true);
    expect(el.querySelector('mc-session-talk-action .warn')).not.toBeNull();
    fixture.destroy();

    // This computer: every choice says sessions without prompts are in it.
    asDesktop();
    ({ el, fixture } = render(dangerous('req-d2')));
    expect(button(el, 'Allow once')?.disabled).toBe(false);
    button(el, 'Allow for…')!.click();
    fixture.detectChanges();
    expect(choices(el).every((c) => c.enabled)).toBe(true);
    const hints = [...el.querySelectorAll('mc-remember-panel .choice .chint')].map((h) => text(h));
    expect(
      hints.every((h) => h.endsWith('Includes sessions that run without permission prompts.')),
    ).toBe(true);
    expect(text(el.querySelector('mc-remember-panel .foot'))).toContain(
      'Talking to sessions that run without permission prompts is dangerous',
    );
    button(el, 'From every session on this computer')!.click();
    await flush();
    expect(backend.bodyOf('POST /sessions/s1/respond')).toEqual({
      requestId: 'req-d2',
      decision: 'allow',
      remember: { scope: 'computer' },
    });
  });

  it('remembers these two sessions, both ways, with the session it talks to', async () => {
    await goLive();
    const here = (id: string, ungated = false) =>
      send({
        id,
        title: 'Message the session “Video dubbing”',
        input: { ...(send().input as object), here: true, computer: 'Studio' },
        grant: {
          ...offer,
          with: { id: OTHER, name: 'Video dubbing', ...(ungated ? { ungated } : {}) },
        },
      });
    let { el, fixture } = render(here('req-w1'));
    button(el, 'Allow for…')!.click();
    fixture.detectChanges();
    expect(choices(el)).toEqual([
      { label: 'With “Video dubbing” only', enabled: true },
      { label: 'From this session', enabled: true },
      { label: 'From app', enabled: false },
      { label: 'From every session on this computer', enabled: false },
    ]);
    button(el, 'With “Video dubbing” only')!.click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf('POST /sessions/s1/respond')).toEqual({
      requestId: 'req-w1',
      decision: 'allow',
      remember: { scope: 'session', patterns: [OTHER] },
    });
    fixture.destroy();

    // This session runs without permission prompts: what comes back is
    // dangerous, so *these two* waits for the dangerous right.
    ({ el, fixture } = render(here('req-w2', true)));
    button(el, 'Allow for…')!.click();
    fixture.detectChanges();
    expect(choices(el)[0]).toEqual({ label: 'With “Video dubbing” only', enabled: false });
    expect(choices(el)[1].enabled).toBe(true);
    expect(text(el.querySelector('mc-remember-panel .why'))).toContain(
      'with sessions that run without permission prompts',
    );
  });

  it('says whose words go where between Claude and ChatGPT', () => {
    const body = (el: HTMLElement) => text(el.querySelector('mc-session-talk-action'));
    const input = send().input as object;
    const cases: [object, string, string][] = [
      [
        { action: 'ask', here: true, assistant: 'chatgpt' },
        'Ask the ChatGPT conversation “Video dubbing”?',
        'It goes to ChatGPT (OpenAI).',
      ],
      [
        { action: 'read', assistant: 'chatgpt' },
        'Read the ChatGPT conversation “Video dubbing” on DESKTOP-PC?',
        'What was said there goes to Claude (Anthropic).',
      ],
      [
        { action: 'read', here: true, fromAssistant: 'chatgpt', tools: true },
        'Read the session “Video dubbing”?',
        'What was said there goes to ChatGPT (OpenAI).',
      ],
      [
        { action: 'ask', here: true, fromAssistant: 'chatgpt' },
        'Ask the session “Video dubbing”?',
        'What Claude says there goes to ChatGPT (OpenAI).',
      ],
      [
        { action: 'send', here: true, fromAssistant: 'chatgpt' },
        'Message the session “Video dubbing”?',
        'What ChatGPT says goes to Claude (Anthropic).',
      ],
      [
        { action: 'start', here: true, assistant: 'chatgpt', sessionProject: 'app' },
        'Start a ChatGPT conversation in app?',
        'It goes to ChatGPT (OpenAI).',
      ],
      [
        { action: 'list', here: true, fromAssistant: 'chatgpt' },
        'Show ChatGPT which sessions you have?',
        'Their names go to ChatGPT (OpenAI).',
      ],
    ];
    cases.forEach(([over, title, leaves], n) => {
      const { el, fixture } = render(send({ id: `req-x${n}`, input: { ...input, ...over } }));
      expect(text(el.querySelector('.title'))).toBe(title);
      expect(text(el.querySelector('.leaves'))).toBe(leaves);
      fixture.destroy();
    });
    // A picture: what it shows and where it goes, no session.
    const picture = render(
      send({
        id: 'req-picture',
        toolName: 'image_create',
        title: 'Make a picture with ChatGPT',
        input: {
          action: 'picture',
          assistant: 'chatgpt',
          here: true,
          folder: '/Users/me/dev/app/pictures',
          message: 'A rocket over Hanoi\n\nIt is shown: logo.png',
        },
      }),
    ).el;
    expect(text(picture.querySelector('.title'))).toBe('Have ChatGPT make a picture?');
    expect(text(picture.querySelector('.leaves'))).toBe('It goes to ChatGPT (OpenAI).');
    expect(body(picture)).toContain('/Users/me/dev/app/pictures');
    expect(body(picture)).toContain('It is shown: logo.png');
    expect(body(picture)).toContain('It uses your ChatGPT plan');
    // Made by another computer's: whose plan it uses, and that it lands here.
    const there = render(
      send({
        id: 'req-picture-there',
        toolName: 'image_create',
        title: 'Make a picture with ChatGPT on Studio',
        input: {
          action: 'picture',
          assistant: 'chatgpt',
          here: false,
          computer: 'Studio',
          folder: '/Users/me/dev/app/pictures',
          message: 'A rocket over Hanoi',
        },
      }),
    ).el;
    expect(text(there.querySelector('.title'))).toBe('Have ChatGPT on Studio make a picture?');
    expect(body(there)).toContain('on this computer');
    expect(body(there)).toContain('the ChatGPT plan signed in on Studio');
    expect(pendingTitle('Make a picture with ChatGPT on Studio')).toBe(
      'Have ChatGPT on Studio make a picture?',
    );

    // The list names no session, and what is in them is asked about apart.
    const { el } = render(
      send({ id: 'req-list', input: { action: 'list', fromAssistant: 'chatgpt' } }),
    );
    expect(body(el)).toContain('each of those is asked about');
    expect(body(el)).not.toContain('Session ');
    // Two of one kind: nothing leaves for another company.
    for (const over of [{}, { assistant: 'chatgpt', fromAssistant: 'chatgpt' }]) {
      const { el } = render(send({ id: 'req-same', input: { ...input, ...over } }));
      expect(el.querySelector('.leaves')).toBeNull();
    }
  });

  it("reads the server's title and detail in the language shown", async () => {
    expect(pendingTitle('Ask the session “Video dubbing”')).toBe(
      'Ask the session “Video dubbing”?',
    );
    expect(pendingTitle('Start a session in app on DESKTOP-PC')).toBe(
      'Start a session in app on DESKTOP-PC?',
    );
    expect(sessionTalkDetail('“Docs writer” wants to read its last 10 messages.')).toBe(
      '“Docs writer” wants to read its last 10 messages.',
    );
    try {
      await useLanguage('vi');
      expect(pendingTitle('Message the session “Video dubbing” on DESKTOP-PC')).toBe(
        'Nhắn cho phiên “Video dubbing” trên DESKTOP-PC?',
      );
      expect(sessionTalkDetail('“Docs writer” sends: hi')).toBe('“Docs writer” gửi: hi');
      expect(pendingTitle('Ask the ChatGPT conversation “Launch”')).toBe(
        'Hỏi cuộc trò chuyện ChatGPT “Launch”?',
      );
      expect(pendingTitle('Make a picture with ChatGPT')).toBe('Để ChatGPT tạo một hình ảnh?');
      expect(pendingTitle('See which sessions you have')).toBe(
        'Cho ChatGPT xem bạn có những phiên nào?',
      );
      expect(
        sessionTalkDetail(
          'What Claude says there goes to ChatGPT (OpenAI). “Launch” asks, and waits for the answer: hi',
        ),
      ).toBe(
        'Lời của Claude ở đó được gửi cho ChatGPT (OpenAI). “Launch” hỏi, và chờ câu trả lời: hi',
      );
    } finally {
      await useLanguage('en');
    }
    expect(pendingTitle('Start a ChatGPT conversation in app on DESKTOP-PC')).toBe(
      'Start a ChatGPT conversation in app on DESKTOP-PC?',
    );
    expect(sessionTalkDetail('Something else.')).toBe('Something else.');
    expect(sessionTalkInput({ action: 'dance' })).toBeNull();
    expect(sessionTalkInput(null)).toBeNull();
  });
});
