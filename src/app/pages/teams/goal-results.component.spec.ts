import { ComponentFixture, TestBed } from '@angular/core/testing';

import { ApiService } from '../../core/api.service';
import { FileSaverService, SavedFile, pictureBlob } from '../../core/file-saver.service';
import { desktopOs, revealLabel } from '../../core/delete-data';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { DeliverableView, TeamGoal, TeamTask, TeamView, resultsOf } from '../../core/teams';
import { GoalResultsComponent } from './goal-results.component';

const TEAM = 'tm_0123456789ab';
const PNG = 'iVBORw0KGgo=';

const team = {
  id: TEAM,
  roles: [
    { id: 'writer', title: 'Copywriter' },
    { id: 'designer', title: 'Designer' },
  ],
} as unknown as TeamView;

const goal = { id: 1, title: 'Campaign' } as unknown as TeamGoal;

const task = (id: number, role: string, files: string[], over: Partial<TeamTask> = {}): TeamTask =>
  ({
    id,
    title: `Task ${id}`,
    role,
    goalId: 1,
    status: 'done',
    updatedAt: id,
    endedAt: id,
    deliverables: files,
    result: { summary: 'Done.', delivered: files.map((path) => ({ path, state: 'ok' })) },
    ...over,
  }) as unknown as TeamTask;

const file = (
  t: number,
  n: number,
  path: string,
  over: Partial<DeliverableView>,
): DeliverableView => ({
  task: t,
  n,
  path,
  size: 8,
  from: 'folder',
  kind: 'text',
  format: 'plain',
  mime: 'text/plain',
  ...over,
});

describe("a goal's results", () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<GoalResultsComponent>;
  let saved: unknown[][];
  let went: SavedFile;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    saved = [];
    went = { kind: 'downloaded' };
    const saver = TestBed.inject(FileSaverService);
    vi.spyOn(saver, 'save').mockImplementation(async (...a) => (saved.push(a), went));
    vi.spyOn(saver, 'savePicture').mockImplementation(async (...a) => (saved.push(a), went));
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
    vi.restoreAllMocks();
  });

  const at = (t: number, n: number, body: unknown, status = 200) =>
    backend.routes.set(`/teams/${TEAM}/tasks/${t}/deliverables/${n}`, () => ({ status, body }));

  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };

  const render = async (tasks: TeamTask[]): Promise<HTMLElement> => {
    fixture = TestBed.createComponent(GoalResultsComponent);
    fixture.componentRef.setInput('team', team);
    fixture.componentRef.setInput('goal', goal);
    fixture.componentRef.setInput('tasks', tasks);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };

  const text = (el: Element | null) => (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const button = (el: Element, label: string) =>
    [...el.querySelectorAll('button')].find((b) => text(b) === label);
  const result = (el: Element, path: string) =>
    el.querySelector(`[data-result="${path}"]`) as HTMLElement;

  it('copies and saves a text, and names who wrote it', async () => {
    at(3, 1, file(3, 1, 'posts/one.txt', { text: 'Buy one.\n\n#shop' }));
    const el = await render([task(3, 'writer', ['posts/one.txt'])]);
    const one = result(el, 'posts/one.txt');
    expect(text(one.querySelector('.head'))).toContain('one.txt Copywriter · task #3');
    expect(one.querySelector('pre')?.textContent).toBe('Buy one.\n\n#shop');

    const copy = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined);
    button(one, 'Copy text')!.click();
    await settle();
    expect(copy).toHaveBeenCalledWith('Buy one.\n\n#shop');
    expect(button(one, 'Copied')).toBeDefined();

    button(one, 'Save as…')!.click();
    await settle();
    expect(saved).toEqual([['one.txt', 'Buy one.\n\n#shop', 'text/plain;charset=utf-8']]);
    // A phone has no Finder to show it in.
    expect(button(one, revealLabel(desktopOs(navigator.userAgent)))).toBeUndefined();
  });

  it('copies a picture as a picture, saves it, and shows it on the desktop', async () => {
    asDesktop();
    at(4, 1, file(4, 1, 'art/one.png', { kind: 'image', mime: 'image/png', data: PNG }));
    backend.routes.set(`/teams/${TEAM}/tasks/4/deliverables/1/reveal`, () => ({
      status: 200,
      body: {},
    }));
    const el = await render([task(4, 'designer', ['art/one.png'])]);
    const one = result(el, 'art/one.png');
    const copy = vi.spyOn(navigator.clipboard, 'write').mockResolvedValue(undefined);
    button(one, 'Copy picture')!.click();
    await settle();
    const item = copy.mock.calls[0][0][0] as ClipboardItem;
    expect(item.types).toEqual(['image/png']);

    went = { kind: 'saved', path: '/pictures/one.png' };
    button(one, 'Save as…')!.click();
    await settle();
    expect(saved).toEqual([['one.png', PNG, 'image/png']]);
    expect(text(one.querySelector('[role=status]'))).toBe('Saved to /pictures/one.png.');

    button(one, revealLabel(desktopOs(navigator.userAgent)))!.click();
    await settle();
    expect(backend.calls).toContain(`POST /teams/${TEAM}/tasks/4/deliverables/1/reveal`);
    expect(one.querySelector('.bad')).toBeNull();
  });

  it('says why a press did nothing, and still shows a file it does not read', async () => {
    asDesktop();
    const refused = { error: { code: 'deliverable_not_shown', message: 'It is a web page.' } };
    at(5, 1, refused, 415);
    const gone = { error: { code: 'not_delivered', message: 'It is in no folder here.' } };
    backend.routes.set(`/teams/${TEAM}/tasks/5/deliverables/1/reveal`, () => ({
      status: 409,
      body: gone,
    }));
    const el = await render([task(5, 'writer', ['site/index.html'])]);
    const one = result(el, 'site/index.html');
    expect(text(one.querySelector('[role=alert]'))).toBe('It is a web page.');
    expect(button(one, 'Save as…')).toBeUndefined();
    button(one, revealLabel(desktopOs(navigator.userAgent)))!.click();
    await settle();
    expect(text(one.querySelector('.bad'))).toBe('It is in no folder here.');
  });

  // No server plays a film here: what its player says of that is held back.
  const held: (() => void)[] = [];
  const holdPlayers = () => {
    const hold = (e: Event) => {
      if (e.target instanceof HTMLMediaElement && e.isTrusted) e.stopImmediatePropagation();
    };
    document.addEventListener('error', hold, true);
    held.push(() => document.removeEventListener('error', hold, true));
  };
  afterEach(() => held.splice(0).forEach((done) => done()));

  const film = (t: number, over: Partial<DeliverableView> = {}) =>
    file(t, 1, 'out/film.mp4', { kind: 'video', mime: 'video/mp4', size: 6 << 20, ...over });
  const opens = (t: number, coming = 0) => {
    const asked = { times: 0 };
    backend.routes.set(`/teams/${TEAM}/tasks/${t}/deliverables/1/open`, () => {
      const body =
        ++asked.times <= coming
          ? { coming: { have: 1, size: 4 } }
          : { url: `/api/media?ticket=mct_${asked.times}`, mime: 'video/mp4', size: 6 << 20 };
      return { status: 200, body };
    });
    return asked;
  };
  const player = (el: Element) => el.querySelector('video')?.getAttribute('src') ?? '';

  it('plays a film from an address of its own, and saves it from a new one', async () => {
    holdPlayers();
    at(7, 1, film(7));
    const asked = opens(7);
    const el = await render([task(7, 'designer', ['out/film.mp4'])]);
    const one = result(el, 'out/film.mp4');
    expect(player(one)).toContain('/api/media?ticket=mct_1');
    // Text is what is copied; a film is not.
    expect(button(one, 'Copy picture')).toBeUndefined();
    const save = vi
      .spyOn(TestBed.inject(FileSaverService), 'saveMedia')
      .mockResolvedValue({ kind: 'saved', path: '/films/film.mp4' });
    button(one, 'Save as…')!.click();
    await settle();
    const [name, address] = save.mock.calls[0];
    expect(name).toBe('film.mp4');
    expect([address.url, asked.times]).toEqual(['/api/media?ticket=mct_2', 2]);
    expect(address.src.endsWith(address.url)).toBe(true);
    expect(text(one.querySelector('.acts [role=status]'))).toBe('Saved to /films/film.mp4.');
    // Its address ended while it was paused: it goes on where it was, with a
    // new one.
    const fails = async (at: number) => {
      const v = one.querySelector('video')!;
      Object.defineProperty(v, 'currentTime', { value: at, configurable: true });
      v.dispatchEvent(new Event('timeupdate'));
      v.dispatchEvent(new Event('error'));
      await settle();
    };
    await fails(83.4);
    expect(player(one)).toMatch(/ticket=mct_3$/);
    const next = one.querySelector('video')!;
    next.dispatchEvent(new Event('loadedmetadata'));
    expect(next.currentTime).toBe(83.4);
    // It got on: what ends then is that address, not the player's reading.
    await fails(95);
    expect(player(one)).toMatch(/ticket=mct_4$/);
    // Not reached for a moment: said so, and it goes on there when asked.
    backend.routes.set(`/teams/${TEAM}/tasks/7/deliverables/1/open`, () => ({
      status: 500,
      body: { error: { code: 'internal', message: 'Later.' } },
    }));
    one.querySelector('video')!.dispatchEvent(new Event('loadedmetadata'));
    await fails(120);
    expect(text(one.querySelector('.notice.warn'))).toContain('Later.');
    opens(7);
    button(one, 'Try again')!.click();
    await settle();
    const last = one.querySelector('video')!;
    last.dispatchEvent(new Event('loadedmetadata'));
    expect(last.currentTime).toBe(120);
  });

  it('goes on playing while the task changes, unless the file did', async () => {
    holdPlayers();
    at(7, 1, film(7, { sha256: 'aa' }));
    const asked = opens(7);
    const t = task(7, 'designer', ['out/film.mp4']);
    const el = await render([t]);
    const v = result(el, 'out/film.mp4').querySelector('video');
    fixture.componentRef.setInput('tasks', [{ ...t, updatedAt: 99 }]);
    await settle();
    expect(result(el, 'out/film.mp4').querySelector('video')).toBe(v);
    expect(asked.times).toBe(1);
    at(7, 1, film(7, { sha256: 'bb', changedSince: true }));
    fixture.componentRef.setInput('tasks', [{ ...t, updatedAt: 100 }]);
    await settle();
    expect(asked.times).toBe(2);
    expect(player(result(el, 'out/film.mp4'))).toContain('mct_2');
  });

  it('brings a film of another computer once it is asked for, and stops asking when closed', async () => {
    holdPlayers();
    at(7, 1, film(7, { elsewhere: 'WIN-BOX' }));
    const asked = opens(7, 1);
    const el = await render([task(7, 'designer', ['out/film.mp4'])]);
    const one = result(el, 'out/film.mp4');
    expect(text(one.querySelector('.away span'))).toBe(
      'It is on WIN-BOX: bring it here to play it.',
    );
    expect(asked.times, 'nothing is brought by looking at the page').toBe(0);
    button(one, 'Bring it here')!.click();
    await settle();
    expect(text(one.querySelector('[role=status]'))).toBe(
      'On its way from the other computer: 25 %',
    );
    await vi.waitFor(async () => {
      await settle();
      expect(player(one)).toContain('/api/media?ticket=mct_2');
    }, 3000);
    // Closed while it is on its way: nobody asks any more.
    at(8, 1, film(8, { elsewhere: 'WIN-BOX' }));
    const again = opens(8, 99);
    fixture.componentRef.setInput('tasks', [task(8, 'designer', ['out/film.mp4'])]);
    await settle();
    button(result(el, 'out/film.mp4'), 'Bring it here')!.click();
    await settle();
    fixture.destroy();
    await new Promise((go) => setTimeout(go, 1200));
    expect(again.times).toBe(1);
  });

  it('goes on saving a file on its way while the task changes, and through a failure', async () => {
    at(9, 1, file(9, 1, 'out/site.zip', { kind: 'file', why: 'No.', elsewhere: 'WIN-BOX' }));
    const answers = [
      { status: 200, body: { coming: { have: 1, size: 2 } } },
      { status: 409, body: { error: { code: 'deliverable_elsewhere', message: 'Away.' } } },
      { status: 200, body: { url: '/api/media?ticket=mct_9', size: 2 } },
    ];
    let asked = 0;
    const path = `/teams/${TEAM}/tasks/9/deliverables/1/open`;
    backend.routes.set(path, () => answers[Math.min(asked++, answers.length - 1)]);
    const save = vi
      .spyOn(TestBed.inject(FileSaverService), 'saveMedia')
      .mockResolvedValue({ kind: 'downloaded' });
    const t = task(9, 'designer', ['out/site.zip']);
    const el = await render([t]);
    button(result(el, 'out/site.zip'), 'Save as…')!.click();
    await settle();
    expect(text(result(el, 'out/site.zip').querySelector('.acts [role=status]'))).toBe(
      'On its way from the other computer: 50 %',
    );
    fixture.componentRef.setInput('tasks', [{ ...t, updatedAt: 99 }]);
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(1), 6000);
    expect(asked).toBe(3);
    // One that cannot be fetched says why, and is tried again when asked.
    at(9, 1, film(9, { elsewhere: 'WIN-BOX' }));
    asked = 1;
    fixture.componentRef.setInput('tasks', [{ ...t, updatedAt: 100 }]);
    await settle();
    const one = result(el, 'out/site.zip');
    button(one, 'Bring it here')!.click();
    await settle();
    expect(text(one.querySelector('.notice.warn'))).toBe('Away.');
    holdPlayers();
    button(one, 'Try again')!.click();
    await settle();
    expect(player(one)).toContain('mct_9');
  }, 15_000);

  it('gives a file up that never gets any further', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] });
    try {
      let asked = 0;
      // Whole each time, and never what was announced: fetched from the
      // beginning again.
      const failed = { error: { code: 'deliverable_elsewhere', message: 'Not whole.' } };
      backend.routes.set(`/teams/${TEAM}/tasks/9/deliverables/1/open`, () =>
        asked++ % 2
          ? { status: 409, body: failed }
          : { status: 200, body: { coming: { have: 4, size: 4 } } },
      );
      const ends = TestBed.inject(ApiService)
        .openTaskDeliverable(TEAM, 9, 1)
        .then(
          () => 'opened',
          (e: Error) => e.message,
        );
      for (let i = 0; i < 20; i++) await vi.advanceTimersByTimeAsync(20_000);
      expect([await ends, asked]).toEqual(['Not whole.', 10]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('reads a film whole when its player cannot, and says when neither plays', async () => {
    at(8, 1, file(8, 1, 'out/voice.wav', { kind: 'audio', mime: 'audio/wav', size: 100 }));
    let opened = 0;
    backend.routes.set(`/teams/${TEAM}/tasks/8/deliverables/1/open`, () => ({
      status: 200,
      body: { url: `/api/media?ticket=mct_${++opened}`, mime: 'audio/wav', size: 100 },
    }));
    // (The pretend server's answer is no sound: nothing plays it.)
    backend.routes.set('/media', () => ({ status: 200, body: 'no sound' }));
    const el = await render([task(8, 'designer', ['out/voice.wav'])]);
    const one = result(el, 'out/voice.wav');
    await vi.waitFor(async () => {
      await settle();
      expect(text(one.querySelector('.notice.warn'))).toBe(
        'It cannot be played here: save it, and open it in a player.',
      );
    }, 5000);
    expect(opened).toBe(2);
    expect(backend.calls.filter((c) => c === 'GET /media').length).toBe(1);
    expect(button(one, 'Save as…')).toBeDefined();
  });

  it('names a file it does not show, why, and saves it all the same', async () => {
    const why = 'site/index.html is a web page: save it.';
    at(9, 1, file(9, 1, 'site/index.html', { kind: 'file', why, size: 12 }));
    const el = await render([task(9, 'writer', ['site/index.html'])]);
    const one = result(el, 'site/index.html');
    expect(text(one.querySelector('.view'))).toContain(why);
    expect(one.querySelector('iframe, video, img')).toBeNull();
    expect(button(one, 'Copy text')).toBeUndefined();
    expect(button(one, 'Save as…')).toBeDefined();
  });

  it('opens the first few and reads the others when asked', async () => {
    const files = Array.from({ length: 8 }, (_, i) => `posts/${i + 1}.txt`);
    files.forEach((path, i) => at(6, i + 1, file(6, i + 1, path, { text: path })));
    const el = await render([task(6, 'writer', files)]);
    expect(el.querySelectorAll('mc-deliverable-view').length).toBe(6);
    const last = result(el, 'posts/8.txt');
    button(last, 'Read')!.click();
    await settle();
    expect(last.querySelector('pre')?.textContent).toBe('posts/8.txt');
    button(last, 'Hide')!.click();
    await settle();
    expect(last.querySelector('pre')).toBeNull();
  });

  it('keeps the newest of a file delivered twice, and none that was not found', () => {
    const missing = task(9, 'writer', ['posts/none.txt'], {
      result: { summary: '', delivered: [{ path: 'posts/none.txt', state: 'missing' }] },
    });
    const all = resultsOf(1, [
      task(7, 'writer', ['posts/one.txt', 'posts/two.txt']),
      task(8, 'writer', ['posts/one.txt']),
      missing,
      task(10, 'writer', ['other.txt'], { goalId: 2 }),
    ]);
    expect(all.map((r) => [r.task.id, r.item.path]).sort()).toEqual([
      [7, 'posts/two.txt'],
      [8, 'posts/one.txt'],
    ]);
  });

  it('leaves what was accepted standing when a rewrite of it was given up', () => {
    const files = ['posts/one.txt'];
    const accepted = task(7, 'writer', files, { status: 'done' });
    for (const status of ['cancelled', 'failed'] as const) {
      const all = resultsOf(1, [accepted, task(8, 'writer', files, { status })]);
      expect(all.map((r) => r.task.id)).toEqual([7]);
    }
  });

  it("reads a picture's bytes from what the server sends", () => {
    const blob = pictureBlob(PNG, 'image/png');
    expect([blob.size, blob.type]).toEqual([8, 'image/png']);
  });
});
