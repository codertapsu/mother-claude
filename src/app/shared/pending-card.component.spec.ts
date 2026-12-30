import { WritableSignal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, flush, useFakeServer } from '../core/mock/fake-server.testing';
import { setActiveMock } from '../core/mock/mock-api';
import { PendingItem } from '../core/models';
import { NoticeService } from '../core/notice.service';
import { PendingResolution, PendingService } from '../core/pending.service';
import { useLanguage } from '../core/i18n/i18n';
import { PendingCardComponent, pendingTitle } from './pending-card.component';

interface Reply {
  status: number;
  body: unknown;
}

const item: PendingItem = {
  id: 'req-1',
  sessionId: 's1',
  kind: 'permission',
  source: 'owned',
  toolName: 'Bash',
  title: 'Allow Bash?',
  input: { command: 'rm -rf build' },
  suggestions: [],
  dangerous: false,
  answerable: true,
  createdAt: Date.now(),
};

/** The server's echo of an answer, as a `pendingResolved` frame records it. */
const echo = (): PendingResolution => ({
  id: item.id,
  session: item.sessionId,
  outcome: 'denied',
  by: { kind: 'device', name: 'Phone' },
  at: Date.now(),
  mine: false,
});

describe('PendingCardComponent', () => {
  let backend: FakeBackend;
  let answer: (r: Reply) => void;

  beforeEach(() => {
    backend = new FakeBackend();
    backend.routes.set('/sessions/s1/respond', () => new Promise<Reply>((r) => (answer = r)));
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => setActiveMock(null));

  it('shows every file ChatGPT wants to change, each with its diff', () => {
    const hunk = (line: string) => [{ oldStart: 0, newStart: 1, lines: [line] }];
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      toolName: 'Edit',
      title: 'ChatGPT wants to change 2 files',
      input: {
        file_path: '/w/a.md',
        files: ['/w/a.md', '/w/b.md'],
        changes: [
          { path: '/w/a.md', hunks: hunk('+one') },
          { path: '/w/b.md', hunks: hunk('-two') },
        ],
        description: 'They belong together.',
      },
    } satisfies PendingItem);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const said = el.textContent?.replace(/\s+/g, ' ') ?? '';
    for (const there of ['/w/a.md', 'one', '/w/b.md', 'two', 'They belong together.'])
      expect(said).toContain(there);
    expect(el.querySelectorAll('mc-diff-view').length).toBe(2);
  });

  it('says when a role without permission prompts is told no', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', item);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.declines')).toBeNull();
    const at = new Date();
    at.setHours(23, 58, 0, 0);
    fixture.componentRef.setInput('item', { ...item, declinesAt: at.getTime() });
    fixture.detectChanges();
    expect(el.querySelector('.declines')?.textContent).toMatch(/nobody answers by .*58/);
  });

  it('shows where a file is moved, and that lines are left out', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      toolName: 'Edit',
      title: 'ChatGPT wants to change a file',
      input: {
        files: ['/w/a.sh', '/w/bin/a.sh'],
        changes: [{ path: '/w/a.sh', to: '/w/bin/a.sh', hunks: [], more: 312 }],
      },
    } satisfies PendingItem);
    fixture.detectChanges();
    const said = (fixture.nativeElement as HTMLElement).textContent?.replace(/\s+/g, ' ') ?? '';
    expect(said).toContain('/w/a.sh Moved to /w/bin/a.sh');
    expect(said.split('/w/bin/a.sh').length).toBe(2);
    expect(said).toContain('And 312 more lines that are not shown here.');
  });

  it('says what a command of ChatGPT brings with it, and lets nobody allow it at a glance', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    const command = {
      ...item,
      source: 'chatgpt',
      toolName: 'Bash',
      title: 'ChatGPT wants to run a command',
      detail: 'make install\nIn /elsewhere\nIt may also change files in /opt',
      input: {
        command: 'make install',
        cwd: '/elsewhere',
        access: { write: ['/opt'], read: [], never: ['/opt/keys'], network: true },
      },
    } satisfies PendingItem;
    fixture.componentRef.setInput('item', command);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const text = () => el.textContent?.replace(/\s+/g, ' ') ?? '';
    for (const there of [
      'make install',
      'It runs in another folder: /elsewhere',
      'Change files in /opt',
      'But never /opt/keys',
      'Use the network',
    ])
      expect(text()).toContain(there);
    const buttons = () => [...el.querySelectorAll('button')].map((b) => b.textContent?.trim());
    fixture.componentRef.setInput('compact', true);
    fixture.detectChanges();
    expect(buttons()).not.toContain('Allow');
    fixture.componentRef.setInput('item', { ...command, detail: 'make install' });
    fixture.detectChanges();
    expect(buttons()).toContain('Allow');
  });

  it('spells out the access ChatGPT asks for', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      toolName: 'Access',
      title: 'ChatGPT asks for more access for this answer',
      input: { write: ['/other'], read: ['/notes'], network: true, description: null },
    } satisfies PendingItem);
    fixture.detectChanges();
    const said = (fixture.nativeElement as HTMLElement).textContent?.replace(/\s+/g, ' ') ?? '';
    for (const there of ['Change files in /other', 'Read /notes', 'Use the network'])
      expect(said).toContain(there);
  });

  it('says what an app of ChatGPT asks, beside what it would send', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      toolName: 'mcp__codex_apps__issue_create',
      title: 'ChatGPT wants to use GitHub',
      detail: 'Create the issue in shop/app?',
      input: { title: 'Colour labels' },
    } satisfies PendingItem);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('Create the issue in shop/app?');
    [...el.querySelectorAll('button')].find((b) => b.textContent?.includes('Arguments'))!.click();
    fixture.detectChanges();
    expect(el.textContent).toContain('Colour labels');
  });

  it('shows the question of a form without fields: a plain yes or no', () => {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      kind: 'elicitation',
      toolName: undefined,
      title: 'db asks',
      detail: 'Drop table users?',
      // Claude's forms say it in the detail alone.
      input: { mcpServerName: 'db', mode: 'form', requestedSchema: null },
    } satisfies PendingItem);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.qtext')?.textContent).toBe('Drop table users?');
    const accept = [...el.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.textContent?.includes('Accept'),
    );
    expect(accept).toBeTruthy();
  });

  it("names ChatGPT in its cards, in the reader's language", async () => {
    try {
      await useLanguage('vi');
      expect(pendingTitle('ChatGPT wants to change 3 files')).toBe('ChatGPT muốn sửa 3 tệp');
      expect(pendingTitle('ChatGPT wants to reach docs.rs')).toBe('ChatGPT muốn truy cập docs.rs');
      expect(pendingTitle('ChatGPT wants to read a web page')).toBe(
        'ChatGPT muốn đọc một trang web',
      );
      expect(pendingTitle('ChatGPT wants to type into a command that runs')).toBe(
        'ChatGPT muốn nhập vào một lệnh đang chạy',
      );
      expect(pendingTitle('ChatGPT wants to use GitHub')).toBe('ChatGPT muốn dùng GitHub');
      expect(pendingTitle('Claude wants to use Bash')).toBe('Claude muốn dùng Bash');
    } finally {
      await useLanguage('en');
    }
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', {
      ...item,
      source: 'chatgpt',
      kind: 'question',
      title: 'Which tone?',
      questions: [{ question: 'Which tone?', options: [], multiSelect: false }],
    } satisfies PendingItem);
    fixture.detectChanges();
    expect((fixture.nativeElement as HTMLElement).querySelector('.title')?.textContent).toContain(
      'ChatGPT has a question',
    );
  });

  /** Deny with a note, and let the echo land before the HTTP response. */
  async function denyWithEchoFirst() {
    const fixture = TestBed.createComponent(PendingCardComponent);
    fixture.componentRef.setInput('item', item);
    fixture.detectChanges();
    const card = fixture.componentInstance as unknown as {
      feedback: WritableSignal<string>;
      denyWithFeedback(): Promise<void>;
    };
    const info = vi.spyOn(TestBed.inject(NoticeService), 'info');
    card.feedback.set('use the clean script instead');
    const sent = card.denyWithFeedback();
    await flush();
    const pendings = TestBed.inject(PendingService) as unknown as {
      noteResolved(r: PendingResolution): void;
    };
    pendings.noteResolved(echo());
    fixture.componentRef.setInput('gone', true);
    fixture.detectChanges();
    return { fixture, info, sent };
  }

  it('does not report its own answer as settled elsewhere', async () => {
    const { fixture, info, sent } = await denyWithEchoFirst();
    const text = () => (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(info).not.toHaveBeenCalled();
    expect(text()).not.toContain('Send your note as a message instead');

    answer({ status: 200, body: {} });
    await sent;
    await flush();
    fixture.detectChanges();
    expect(info).not.toHaveBeenCalled();
    expect(text()).toContain('Denied with feedback');
    expect(text()).not.toContain('Send your note as a message instead');
  });

  it('still says so when someone else really answered first', async () => {
    const { fixture, info, sent } = await denyWithEchoFirst();
    answer({ status: 409, body: { error: { code: 'already_decided', message: 'Already' } } });
    await sent;
    await flush();
    fixture.detectChanges();
    expect(info).toHaveBeenCalledWith("Denied on Phone. Your note wasn't sent.");
  });

  it('heads a question with how many there are, and shows its text once', () => {
    const question = 'Which database should the analytics service use?';
    const fixture = TestBed.createComponent(PendingCardComponent);
    // A preview as the server sends it: titled with the first question.
    fixture.componentRef.setInput('item', {
      id: 'q1',
      sessionId: 's1',
      kind: 'question',
      title: question,
      detail: question,
      dangerous: false,
      answerable: true,
      createdAt: Date.now(),
      questionCount: 2,
    });
    fixture.componentRef.setInput('compact', true);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.title')?.textContent?.trim()).toBe('Claude has 2 questions');
    expect(el.textContent?.split(question).length).toBe(2);

    // Only the generic title: nothing repeats it below the heading.
    fixture.componentRef.setInput('item', {
      id: 'q2',
      sessionId: 's1',
      kind: 'question',
      title: 'Claude has a question for you.',
      dangerous: false,
      answerable: true,
      createdAt: Date.now(),
    });
    fixture.detectChanges();
    expect(el.querySelector('.title')?.textContent?.trim()).toBe('Claude has a question');
    expect(el.querySelector('.qtext')).toBeNull();
  });
});

describe('pendingTitle', () => {
  it("shows the server's own titles in the language shown, others as they came", async () => {
    const titles = [
      'Claude has a question',
      'Claude has a question for you.',
      'Claude wants to use Bash.',
      'Claude wants to use mcp__github__create_pr',
      'Allow WebFetch?',
      'Which database should the analytics service use?',
      '',
    ];
    expect(titles.map(pendingTitle)).toEqual([
      'Claude has a question',
      'Claude has a question',
      'Claude wants to use Bash',
      'Claude wants to use mcp__github__create_pr',
      'Allow WebFetch?',
      'Which database should the analytics service use?',
      '',
    ]);
    try {
      await useLanguage('vi');
      expect(titles.map(pendingTitle)).toEqual([
        'Claude có một câu hỏi',
        'Claude có một câu hỏi',
        'Claude muốn dùng Bash',
        'Claude muốn dùng mcp__github__create_pr',
        'Cho phép WebFetch?',
        'Which database should the analytics service use?',
        '',
      ]);
    } finally {
      await useLanguage('en');
    }
  });
});
