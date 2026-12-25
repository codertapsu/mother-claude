import { TestBed } from '@angular/core/testing';

import { DefaultsService } from './defaults.service';
import { FakeBackend, flush, useFakeServer } from './mock/fake-server.testing';
import { setActiveMock } from './mock/mock-api';

describe('DefaultsService', () => {
  let backend: FakeBackend;
  let service: DefaultsService;
  let read: boolean;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    service = TestBed.inject(DefaultsService);
    read = true;
    backend.routes.set('/defaults', (_m, _b, url) => {
      const account = url?.searchParams.get('account') ?? 'default';
      return { status: 200, body: { account, models: [], modelsRead: read } };
    });
  });
  afterEach(() => {
    vi.useRealTimers();
    setActiveMock(null);
  });

  it("reads each account's once, and shares it", async () => {
    expect(service.defaults()).toBeNull();
    const both = Promise.all([service.load(), service.load('default')]);
    expect(service.reading()()).toBe(true);
    await both;
    expect(service.reading()()).toBe(false);
    expect(service.defaults()?.account).toBe('default');
    expect((await service.load('acc_1'))?.account).toBe('acc_1');
    expect(service.of('acc_1')()?.account).toBe('acc_1');
    await service.load('acc_1');
    expect(backend.urls).toEqual(['/defaults', '/defaults?account=acc_1']);
  });

  it('reads them again when they are old, and offers what it knows meanwhile', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    await service.load();
    vi.setSystemTime(Date.now() + 4 * 60_000);
    await service.load();
    expect(backend.urls.length).toBe(1);
    vi.setSystemTime(Date.now() + 2 * 60_000);
    // (Answered at once: a form that opens never waits twice.)
    expect((await service.load())?.account).toBe('default');
    expect(service.reading()()).toBe(false);
    await flush();
    expect(backend.urls.length).toBe(2);
    // Claude Code could not say its models: asked again soon.
    read = false;
    vi.setSystemTime(Date.now() + 6 * 60_000);
    await service.load();
    await flush();
    expect(service.defaults()?.modelsRead).toBe(false);
    vi.setSystemTime(Date.now() + 20_000);
    await service.load();
    await flush();
    expect(backend.urls.length).toBe(4);
  });

  it('asks again after a failure', async () => {
    backend.routes.set('/defaults', () => ({ status: 500, body: {} }));
    expect(await service.load()).toBeNull();
    expect(service.reading()()).toBe(false);
    backend.routes.set('/defaults', () => ({ status: 200, body: { models: [] } }));
    expect(await service.load()).toEqual({ models: [] });
  });
});
