import { ComponentFixture, TestBed } from '@angular/core/testing';

import { FakeBackend, flush, useFakeServer } from '../core/mock/fake-server.testing';
import { MOCK_MODELS } from '../core/mock/fixtures';
import { setActiveMock } from '../core/mock/mock-api';
import { ModelSelectComponent } from './model-select.component';

describe('ModelSelectComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<ModelSelectComponent>;
  let picked: string[];

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, []);
    backend.routes.set('/defaults', () => ({
      status: 200,
      body: { models: MOCK_MODELS, modelsRead: true },
    }));
    backend.routes.set('/chatgpt', () => ({
      status: 200,
      body: { enabled: true, state: 'ready', minVersion: '0', refreshing: false },
    }));
    const model = { name: '', description: '', efforts: [], defaultEffort: '', seesPictures: true };
    backend.routes.set('/chatgpt/models', () => ({
      status: 200,
      body: { models: [{ ...model, id: 'gpt-6.3-astra', isDefault: true }] },
    }));
  });
  afterEach(() => setActiveMock(null));

  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = (inputs: Record<string, unknown>) => {
    fixture = TestBed.createComponent(ModelSelectComponent);
    picked = [];
    fixture.componentInstance.picked.subscribe((v) => picked.push(v));
    for (const [k, v] of Object.entries(inputs)) fixture.componentRef.setInput(k, v);
    fixture.detectChanges();
  };
  const select = () =>
    (fixture.nativeElement as HTMLElement).querySelector('select') as HTMLSelectElement;
  const options = () => [...select().options].map((o) => o.text);

  it('offers the models Claude Code lists, by id, and never a field to type in', async () => {
    render({ value: 'opus', none: 'Default', name: 'model-writer', label: 'Model for Writer' });
    // While they are read, what is chosen is there.
    expect(select().value).toBe('opus');
    expect(options()).toEqual(['Default', 'opus', 'Reading the models…']);
    await settle();
    expect(options().slice(0, 3)).toEqual(['Default', 'claude-opus-5-6', 'claude-fable-5-2']);
    expect(options()).not.toContain('Reading the models…');
    expect(select().value).toBe('opus');
    expect(select().selectedOptions[0].text).toBe('Newest Opus (claude-opus-5-6)');
    expect(select().name).toBe('model-writer');
    expect(select().getAttribute('aria-label')).toBe('Model for Writer');
    expect((fixture.nativeElement as HTMLElement).querySelector('input')).toBeNull();

    select().value = 'claude-sonnet-5-6';
    select().dispatchEvent(new Event('change'));
    fixture.componentRef.setInput('value', 'claude-sonnet-5-6');
    await settle();
    expect(picked).toEqual(['claude-sonnet-5-6']);
    expect(select().value).toBe('claude-sonnet-5-6');
  });

  it('says when what it speaks for differs, and can still give the choice back', async () => {
    render({ value: '', none: 'Each role’s own', mixed: 'Different' });
    await settle();
    expect(select().selectedOptions[0].text).toBe('Different');
    expect(select().selectedOptions[0].disabled).toBe(true);
    expect(options().slice(0, 2)).toEqual(['Different', 'Each role’s own']);
    fixture.componentRef.setInput('mixed', '');
    await settle();
    expect(select().selectedOptions[0].text).toBe('Each role’s own');
  });

  it("follows the account it runs under, and ChatGPT's plan", async () => {
    backend.routes.set('/defaults', (_m, _b, url) => ({
      status: 200,
      body: {
        models: [{ value: `claude-${url?.searchParams.get('account') ?? 'own'}`, label: 'x' }],
        modelsRead: true,
      },
    }));
    render({ value: '', none: 'Default' });
    await settle();
    expect(options()).toEqual(['Default', 'claude-own']);
    fixture.componentRef.setInput('account', 'acc_1');
    await settle();
    expect(options()).toEqual(['Default', 'claude-acc_1']);
    fixture.componentRef.setInput('assistant', 'chatgpt');
    await settle();
    expect(options()).toEqual(['Default', 'gpt-6.3-astra']);
    expect(select().value).toBe('');
  });

  it('marks one that is not offered, and needs a choice without a "none"', async () => {
    render({ value: 'claude-opus-4-9' });
    await settle();
    expect(select().selectedOptions[0].text).toBe('claude-opus-4-9 (not offered)');
    expect([...select().options].some((o) => !o.value)).toBe(false);
    fixture.componentRef.setInput('disabled', true);
    fixture.detectChanges();
    expect(select().disabled).toBe(true);
  });
});
