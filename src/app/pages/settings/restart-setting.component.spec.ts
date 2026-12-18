import { ComponentFixture, TestBed } from '@angular/core/testing';
import type { MockInstance } from 'vitest';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { NoticeService } from '../../core/notice.service';
import { RestartSettingComponent } from './restart-setting.component';

describe('RestartSettingComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<RestartSettingComponent>;
  let successes: MockInstance;
  let keepDays: number | null;
  let refuse: boolean;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend);
    successes = vi.spyOn(TestBed.inject(NoticeService), 'success');
    keepDays = null;
    refuse = false;
    backend.routes.set('/restarts', (method, body) => {
      if (method === 'PUT') {
        if (refuse) {
          return {
            status: 403,
            body: { error: { code: 'forbidden', message: 'Only the desktop may change this.' } },
          };
        }
        keepDays = (body as { keepDays: number | null }).keepDays;
      }
      return { status: 200, body: { keepDays, maxKeepDays: 365, count: 2 } };
    });
  });

  afterEach(() => setActiveMock(null));

  const render = async () => {
    fixture = TestBed.createComponent(RestartSettingComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const toggle = async (el: HTMLElement, on: boolean) => {
    const box = el.querySelector<HTMLInputElement>('input[data-switch="restart-days"]')!;
    box.checked = on;
    box.dispatchEvent(new Event('change'));
    await flush();
    fixture.detectChanges();
  };
  const days = (el: HTMLElement) => el.querySelector<HTMLInputElement>('#restart-days')!;
  const type = async (el: HTMLElement, value: string) => {
    days(el).value = value;
    days(el).dispatchEvent(new Event('change'));
    await flush();
    fixture.detectChanges();
  };
  const puts = () => backend.calls.filter((c) => c === 'PUT /restarts').length;

  it('keeps them until continued or dismissed by default', async () => {
    const el = await render();
    const box = el.querySelector<HTMLInputElement>('input[data-switch="restart-days"]')!;
    expect(box.checked).toBe(false);
    expect(days(el).disabled).toBe(true);
    expect(days(el).value).toBe('30');
    expect(el.textContent).toContain('Off: they stay until you continue or dismiss them.');
  });

  it('turns the days on and off, and changes them', async () => {
    const el = await render();
    await toggle(el, true);
    expect(backend.bodyOf('PUT /restarts')).toEqual({ keepDays: 30 });
    expect(days(el).disabled).toBe(false);
    expect(successes).toHaveBeenLastCalledWith(
      'Sessions stopped by a restart leave the list after 30 days.',
    );

    await type(el, '1');
    expect(backend.bodyOf('PUT /restarts')).toEqual({ keepDays: 1 });
    expect(successes).toHaveBeenLastCalledWith(
      'Sessions stopped by a restart leave the list after a day.',
    );

    await toggle(el, false);
    expect(backend.bodyOf('PUT /restarts')).toEqual({ keepDays: null });
    expect(days(el).disabled).toBe(true);
    // The days chosen last are offered again.
    expect(days(el).value).toBe('1');
    expect(successes).toHaveBeenLastCalledWith(
      'Sessions stopped by a restart stay until you continue or dismiss them.',
    );
    expect(puts()).toBe(3);
  });

  it('refuses a number of days out of range without asking the server', async () => {
    keepDays = 30;
    const el = await render();
    for (const bad of ['0', '366', '2.5', '']) {
      await type(el, bad);
      expect(el.querySelector('[role="alert"]')?.textContent).toContain(
        'Choose a whole number of days from 1 to 365.',
      );
      expect(days(el).value).toBe('30');
    }
    expect(puts()).toBe(0);
    await type(el, '365');
    expect(backend.bodyOf('PUT /restarts')).toEqual({ keepDays: 365 });
    expect(el.querySelector('[role="alert"]')).toBeNull();
  });

  it('says why a change was refused, and shows what is kept', async () => {
    const el = await render();
    refuse = true;
    await toggle(el, true);
    expect(el.querySelector('[role="alert"]')?.textContent).toContain(
      'Only the desktop may change this.',
    );
    const box = el.querySelector<HTMLInputElement>('input[data-switch="restart-days"]')!;
    expect(box.checked).toBe(false);
    expect(successes).not.toHaveBeenCalled();
  });
});
