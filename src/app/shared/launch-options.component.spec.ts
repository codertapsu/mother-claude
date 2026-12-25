import { ComponentFixture, TestBed } from '@angular/core/testing';

import { FakeBackend, flush, useFakeServer } from '../core/mock/fake-server.testing';
import { MOCK_MODELS } from '../core/mock/fixtures';
import { setActiveMock } from '../core/mock/mock-api';
import { LaunchOptionsComponent } from './launch-options.component';

describe('LaunchOptionsComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<LaunchOptionsComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    backend.routes.set('/defaults', (_m, _b, url) => ({
      status: 200,
      body: {
        model: 'opus',
        effort: 'high',
        // Another account has fewer, and its Opus takes less effort.
        models: url?.searchParams.get('account')
          ? MOCK_MODELS.slice(0, 5).map((m) => ({ ...m, efforts: ['low', 'medium', 'high'] }))
          : MOCK_MODELS,
        modelsRead: true,
      },
    }));
    fixture = TestBed.createComponent(LaunchOptionsComponent);
  });
  afterEach(() => setActiveMock(null));

  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const field = (name: string) =>
    (fixture.nativeElement as HTMLElement).querySelector(
      `select[name="${name}"]`,
    ) as HTMLSelectElement;
  const choose = async (name: string, value: string) => {
    field(name).value = value;
    field(name).dispatchEvent(new Event('change'));
    await settle();
  };
  const efforts = () => [...field('effort').options].map((o) => o.value).filter(Boolean);

  it('says which model the default is, and sends only what is chosen', async () => {
    await settle();
    expect(field('model').options[0].text).toBe('Default — claude-opus-5-6');
    // The label around the dropdown names the select inside it.
    expect(field('model').labels?.[0].textContent).toContain('Model');
    expect(fixture.componentInstance.value()).toEqual({});
    expect((fixture.nativeElement as HTMLElement).querySelector('input')).toBeNull();
    await choose('model', 'claude-opus-4-6');
    await choose('effort', 'max');
    expect(fixture.componentInstance.value()).toEqual({ model: 'claude-opus-4-6', effort: 'max' });
  });

  it('offers the efforts the model takes, and drops one it does not', async () => {
    await settle();
    await choose('effort', 'xhigh');
    await choose('model', 'claude-opus-4-6');
    expect(efforts()).toEqual(['low', 'medium', 'high', 'max']);
    expect(fixture.componentInstance.value()).toEqual({ model: 'claude-opus-4-6' });
    await choose('model', 'claude-haiku-4-5-20251001');
    expect(field('effort').disabled).toBe(true);
    expect(field('effort').title).toBe('This model has no effort levels.');
  });

  it("forgets a model the other account's list does not have", async () => {
    await settle();
    await choose('model', 'claude-sonnet-5-6');
    fixture.componentRef.setInput('account', 'acc_1');
    await settle();
    expect(field('model').value).toBe('');
    expect(fixture.componentInstance.value()).toEqual({});
    await choose('model', 'claude-opus-5-6');
    fixture.componentRef.setInput('account', '');
    await settle();
    expect(fixture.componentInstance.value()).toEqual({ model: 'claude-opus-5-6' });
    // An effort chosen for the default model goes too, never sent unseen.
    await choose('model', '');
    await choose('effort', 'max');
    fixture.componentRef.setInput('account', 'acc_1');
    await settle();
    expect(field('effort').value).toBe('');
    expect(fixture.componentInstance.value()).toEqual({});
  });
});
