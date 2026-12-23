import { Subject } from 'rxjs';

import type { ApiService } from './api.service';
import { StreamFrame, UiEvent } from './models';
import { LiveStream } from './live-stream';
import type { RealtimeService } from './realtime.service';
import { TranscriptStore, spliceTail } from './transcript-store';

const e = (id: string): UiEvent => ({ id, role: 'assistant', kind: 'text', text: id });
const ids = (list: UiEvent[]) => list.map((x) => x.id);

describe('spliceTail', () => {
  it('keeps older history and appends what the page adds', () => {
    const prev = ['1', '2', '3', '4'].map(e);
    const page = ['3', '4', '5', '6'].map(e);
    expect(ids(spliceTail(prev, page))).toEqual(['1', '2', '3', '4', '5', '6']);
  });

  it('keeps live events the page does not have yet, after the page', () => {
    const prev = ['1', '2', '3', '9'].map(e);
    const page = ['2', '3', '4'].map(e);
    expect(ids(spliceTail(prev, page))).toEqual(['1', '2', '3', '4', '9']);
  });

  it('lets the page win when it reaches further back', () => {
    const prev = ['5', '6'].map(e);
    const page = ['3', '4', '5', '6', '7'].map(e);
    expect(ids(spliceTail(prev, page))).toEqual(['3', '4', '5', '6', '7']);
  });

  it('replaces known events with the page copy', () => {
    const prev = [e('1'), { ...e('2'), text: 'old' }];
    const page = [e('1'), { ...e('2'), text: 'new' }];
    expect(spliceTail(prev, page)[1].text).toBe('new');
  });
});

describe('a ChatGPT conversation that was read anew', () => {
  const realtime = () => {
    const none = new Subject<never>();
    const stream$ = new Subject<StreamFrame>();
    return {
      transcript$: none,
      transcriptReset$: none,
      refetch$: none,
      pollTick$: none,
      stream$,
      subscribe: () => () => undefined,
    };
  };

  it('starts over from its end when our place in it is gone', async () => {
    const asked: (string | undefined)[] = [];
    let reading = 1;
    const api = {
      getTranscript: async (_: string, q: { before?: string }) => {
        asked.push(q.before);
        if (q.before && !q.before.startsWith(`${reading}.`)) {
          return { events: [], tail: `${reading}.9`, reset: true };
        }
        return q.before
          ? { events: ['1', '2'].map(e), tail: `${reading}.9` }
          : { events: ['3', '4'].map(e), before: `${reading}.2`, tail: `${reading}.9` };
      },
    };
    const store = new TranscriptStore(
      api as unknown as ApiService,
      realtime() as unknown as RealtimeService,
      's1',
    );
    await vi.waitFor(() => expect(ids(store.events())).toEqual(['3', '4']));
    reading = 2;
    await store.loadEarlier();
    expect(ids(store.events())).toEqual(['3', '4']);
    expect(store.hasEarlier()).toBe(true);
    await store.loadEarlier();
    expect(ids(store.events())).toEqual(['1', '2', '3', '4']);
    expect(asked).toEqual([undefined, '1.2', undefined, '2.2']);
    store.destroy();
  });

  it('drops the answer that was cut off when its turn ends', async () => {
    const rt = realtime();
    const zone = { runOutsideAngular: (f: () => void) => f(), run: (f: () => void) => f() };
    const live = new LiveStream(rt as unknown as RealtimeService, 's1', zone as never);
    const frame = (f: Partial<StreamFrame>) =>
      rt.stream$.next({ t: 'stream', session: 's1', kind: 'text', ...f } as StreamFrame);
    frame({ messageId: 'm1', delta: 'Half an ans' });
    await vi.waitFor(() => expect(live.bubbles()).toHaveLength(1));
    frame({ kind: 'status', status: 'turn_end' });
    expect(live.bubbles()).toEqual([]);
    live.destroy();
  });
});
