import { ComponentFixture, TestBed } from '@angular/core/testing';

import { hostOsSignal } from '../../core/i18n/i18n';
import { QuitView } from '../../core/machines';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { QuitSettingComponent } from './quit-setting.component';

/** *Ask before quitting* (`quit.rs`): on by default, the desktop's switch. */
describe('QuitSettingComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<QuitSettingComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    asDesktop();
  });

  afterEach(() => {
    fixture?.destroy();
    hostOsSignal.set(undefined);
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async (v: QuitView) => {
    let current = v;
    backend.routes.set('/app/quit', (method, body) => {
      if (method === 'PUT') current = { ask: (body as { ask: boolean }).ask };
      return { status: 200, body: current };
    });
    fixture = TestBed.createComponent(QuitSettingComponent);
    fixture.detectChanges();
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const box = (el: HTMLElement) => el.querySelector<HTMLInputElement>('input[data-switch="quit"]')!;

  it('is on by default, names the Mac’s keys, and the switch turns it off', async () => {
    hostOsSignal.set('macos');
    const el = await render({ ask: true });
    expect(text(el)).toContain('Ask before quitting');
    expect(text(el)).toContain('⌘Q, ⌘W or closing the window asks first');
    expect(box(el).checked).toBe(true);
    box(el).click();
    await settle();
    expect(backend.bodyOf('PUT /app/quit')).toEqual({ ask: false });
    expect(box(el).checked).toBe(false);
  });

  it('names the keys of a Windows desktop', async () => {
    hostOsSignal.set('windows');
    const el = await render({ ask: false });
    expect(text(el)).toContain('Closing the window or Alt+F4 asks first');
    expect(box(el).checked).toBe(false);
  });
});
