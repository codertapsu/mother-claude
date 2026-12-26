import { TestBed } from '@angular/core/testing';

import { ApiError, ApiService } from './api.service';
import { FakeBackend, useFakeServer } from './mock/fake-server.testing';
import { setActiveMock } from './mock/mock-api';

describe('ApiService', () => {
  let backend: FakeBackend;
  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend);
  });
  afterEach(() => setActiveMock(null));

  it('takes the error in an answer that began before anybody knew of it for one', async () => {
    const error = { code: 'confirm_command', message: 'Read it', command: 'npx x', sha256: 'ab' };
    const change = { plugin: 'x@m' };
    // Refused at once, or after the minute a window waits for a word
    // (`server/late.rs`): the same to who asked.
    for (const [status, body] of [
      [409, { error }],
      [200, { lateError: { status: 409, error } }],
    ] as const) {
      backend.routes.set('/plugins/install', () => ({ status, body }));
      const e = await TestBed.inject(ApiService)
        .installPlugin(change)
        .then(
          () => null,
          (e: unknown) => e as ApiError,
        );
      expect(e).toBeInstanceOf(ApiError);
      expect([e!.status, e!.code, e!.message]).toEqual([409, 'confirm_command', 'Read it']);
      expect(e!.extra).toMatchObject({ command: 'npx x', sha256: 'ab' });
    }
    backend.routes.set('/plugins/install', () => ({ status: 200, body: { ok: true } }));
    await expect(TestBed.inject(ApiService).installPlugin(change)).resolves.toEqual({ ok: true });
  });
});
