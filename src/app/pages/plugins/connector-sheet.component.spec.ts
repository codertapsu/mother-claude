import { buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { SITE, button, openPlugins, words } from './plugins.testing';

describe('ConnectorSheetComponent', () => {
  afterEach(() => {
    vi.useRealTimers();
    setActiveMock(null);
  });

  it('adds a connector and signs in to it', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    const { backend, el, dialog, add, press, settle } = await openPlugins();
    const later = async (ms: number) => {
      vi.advanceTimersByTime(ms);
      await settle();
    };
    await add('notion');
    expect(words(dialog())).toContain('Add Notion');
    expect(words(dialog())).toContain('what Claude sends it leaves this computer');
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/connectors')).toEqual({ id: 'notion', scope: 'user' });
    expect(words(dialog())).toContain('Notion is added.');

    // Claude Code opens the service's page; its address is there to copy.
    await press(dialog(), 'Sign in');
    const signIn = 'POST /plugins/connectors/sign-in';
    expect(backend.bodyOf(signIn)).toEqual({ name: 'notion', scope: 'user' });
    expect(words(dialog())).toContain('Asking the service for its page…');
    await later(1000);
    expect(words(dialog())).toContain('Sign in on the page that opened in your browser');
    expect(words(dialog())).toContain('Copy its address into your browser.');

    // Stopped, it is stopped there too, and nobody looks any more.
    await press(dialog(), 'Stop');
    expect(backend.calls.at(-1)).toBe('DELETE /plugins/connectors/sign-in');
    const calls = backend.calls.length;
    await later(5000);
    expect(backend.calls.length).toBe(calls);

    // The window closed meanwhile: it goes on, and opened again shows how it
    // stands.
    await press(dialog(), 'Sign in');
    await later(1000);
    (dialog().querySelector('button.close, .x, [aria-label="Close"]') as HTMLElement).click();
    await settle();
    const row = () => el.querySelector('.connector[data-name="notion"]')!;
    await press(row(), 'Sign in…');
    expect(words(dialog())).toContain('Sign in on the page that opened in your browser');
    await later(6000);
    expect(words(dialog())).toContain('You are signed in: Notion is ready.');
    await press(dialog(), 'Done');

    await press(row(), 'Check');
    expect(words(row())).toContain('Connected');
    expect(words(el.querySelector('.offer'))).toContain('Added');
    await press(row(), 'Remove…');
    await press(row(), 'Remove');
    expect(backend.bodyOf('POST /plugins/connectors/remove')).toEqual({
      name: 'notion',
      scope: 'user',
    });
    expect(row()).toBeNull();
  });

  it('says why a sign-in failed, and ends another one that is still open', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    let other = true;
    const signIn = { run: 'si_9', name: 'linear', scope: 'user', state: 'starting' };
    const { backend, el, dialog, press, settle } = await openPlugins({
      routes: {
        '/plugins/connectors/sign-in': (method) => {
          if (method === 'DELETE') other = false;
          if (method === 'POST' && other) {
            const error = { code: 'sign_in_running', message: 'A sign-in to slack is still open.' };
            return { status: 409, body: { error } };
          }
          if (method === 'POST') return { status: 200, body: signIn };
          const failed = { ...signIn, state: 'failed', error: 'OAuth error: access_denied' };
          return { status: 200, body: { signIn: other ? null : failed } };
        },
      },
    });
    await press(el.querySelector('.connector[data-name="linear"]')!, 'Sign in…');
    await press(dialog(), 'Sign in');
    expect(words(dialog())).toContain('A sign-in to slack is still open.');
    await press(dialog(), 'End the other sign-in');
    expect(backend.calls).toContain('DELETE /plugins/connectors/sign-in');
    expect(words(dialog())).toContain('Asking the service for its page…');
    vi.advanceTimersByTime(1000);
    await settle();
    expect(words(dialog())).toContain('OAuth error: access_denied');
    expect(button(dialog(), 'Try again')).toBeDefined();
    expect(button(dialog(), 'End the other sign-in')).toBeUndefined();
  });

  it('asks for the address and the OAuth client a connector needs', async () => {
    const { backend, dialog, add, press, type } = await openPlugins();
    const field = (name: string) => dialog().querySelector(`input[name="${name}"]`);
    await add('snowflake');
    type(field('url'), 'https://org.example.com/mcp');
    type(field('client'), 'me');
    // This service gives every client a secret.
    expect(button(dialog(), 'Add it')!.disabled).toBe(true);
    type(field('secret'), 's3cret');
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/connectors')).toEqual({
      id: 'snowflake',
      scope: 'user',
      url: 'https://org.example.com/mcp',
      clientId: 'me',
      clientSecret: 's3cret',
    });
    await press(dialog(), 'Later');
    // What was typed is not there for the next one.
    await add('n8n');
    expect((field('secret') as HTMLInputElement).value).toBe('');
    type(field('url'), 'https://n8n.example.com/mcp-server/http');
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/connectors')).toEqual({
      id: 'n8n',
      scope: 'user',
      url: 'https://n8n.example.com/mcp-server/http',
    });
  });

  it('sends one that is only for the Claude apps to claude.ai', async () => {
    const { dialog, add } = await openPlugins();
    await add('airtable');
    expect(button(dialog(), 'Add it')).toBeUndefined();
    const link = dialog().querySelector('a.btn') as HTMLAnchorElement;
    expect(link.href).toBe('https://claude.ai/directory/airtable');
  });

  it('adds one for a project of another account, and shows that project', async () => {
    const accounts = buildAccounts(Date.now(), true);
    const other = accounts.accounts.find((a) => a.kind === 'directory' && a.id !== 'default')!;
    const { backend, el, dialog, add, press, pick, settle } = await openPlugins({ accounts });
    await pick(el.querySelector('.account select'), other.id);
    await add('excalidraw');
    // Whose sessions get it, said by name.
    expect(words(dialog())).toContain(`Every session of ${other.name}, in every project.`);
    (dialog().querySelector('input[value="local"]') as HTMLInputElement).click();
    await settle();
    expect(button(dialog(), 'Add it')!.disabled).toBe(true);
    await pick(dialog().querySelector('.field select'), SITE);
    await press(dialog(), 'Add it');
    expect(backend.bodyOf('POST /plugins/connectors')).toEqual({
      id: 'excalidraw',
      scope: 'local',
      project: SITE,
      account: other.id,
    });
    // It needs no sign-in: the window is closed, the project's list shows it.
    expect(dialog()).toBeNull();
    const project = encodeURIComponent(SITE);
    expect(backend.urls).toContain(`/plugins?account=${other.id}&project=${project}`);
    expect(words(el.querySelector('.connector[data-name="excalidraw"]'))).toContain(
      'This project, only you',
    );
  });
});
