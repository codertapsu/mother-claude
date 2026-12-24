import { ComponentFixture, TestBed } from '@angular/core/testing';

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
