import {
  BrowserLease,
  actNeedsDesktop,
  activityText,
  browserActionView,
  fileSize,
  leasesBySession,
  normalizeSessionBrowser,
  normalizeSite,
  outcomeBadge,
  sensitiveCategory,
  tabsByBrowser,
} from './browser';

const SENSITIVE = [
  { domain: 'paypal.com', category: 'payment' },
  { domain: 'accounts.google.com', category: 'identity' },
];

describe('browser helpers', () => {
  it('normalizes sites like the server', () => {
    expect(normalizeSite('*')).toBe('*');
    expect(normalizeSite('https://GitHub.com/issues?q=1')).toBe('https://github.com');
    expect(normalizeSite('github.com')).toBe('https://github.com');
    expect(normalizeSite('http://localhost:3000/')).toBe('http://localhost:3000');
    expect(normalizeSite('https://github.com:443')).toBe('https://github.com');
    expect(normalizeSite('https://*.Example.com')).toBe('https://*.example.com');
    expect(normalizeSite('https://*.com')).toBeNull();
    expect(normalizeSite('ftp://example.com')).toBeNull();
    expect(normalizeSite('not a site at all')).toBeNull();
  });

  it('says which sites only the desktop opens to acting', () => {
    expect(actNeedsDesktop('*', SENSITIVE)).toBe(true);
    expect(actNeedsDesktop('https://*.example.com', SENSITIVE)).toBe(true);
    expect(actNeedsDesktop('https://www.paypal.com', SENSITIVE)).toBe(true);
    expect(actNeedsDesktop('https://github.com', SENSITIVE)).toBe(false);
    expect(sensitiveCategory('https://accounts.google.com', SENSITIVE)).toBe('identity');
    expect(sensitiveCategory('https://notpaypal.com', SENSITIVE)).toBeUndefined();
  });

  it('describes activity without values', () => {
    expect(
      activityText({
        at: 1,
        session: 's',
        tool: 'browser_click',
        action: 'click',
        page: 'https://github.com/acme/app/pulls',
        outcome: 'ok',
      }),
    ).toBe('Clicked · github.com/acme/app/pulls');
    expect(activityText({ at: 1, session: 's', tool: 'lease.open', outcome: 'ok' })).toBe(
      'Started using the browser',
    );
    expect(outcomeBadge('refused')).toEqual({ label: 'refused', cls: 'warn' });
    expect(outcomeBadge('ok').cls).toBe('ok');
    expect(fileSize(2048)).toBe('2 KB');
    expect(fileSize(5 * 1024 * 1024)).toBe('5.0 MB');
    expect(fileSize(1.5 * 1024 * 1024 * 1024)).toBe('1.5 GB');
  });

  it('reads an approval input tolerantly', () => {
    const v = browserActionView({
      action: 'fill',
      url: 'https://x.test/login',
      fields: [{ ref: 'e1', name: 'Username', value: 'marcus' }, 'junk'],
      submit: true,
      reasons: ['It fills a form.', 3],
      future: { a: 1 },
    })!;
    expect(v.action).toBe('fill');
    expect(v.fields[0]).toEqual({ ref: 'e1', name: 'Username', value: 'marcus' });
    expect(v.submit).toBe(true);
    expect(v.reasons).toEqual(['It fills a form.']);
    expect(browserActionView(null)).toBeNull();
    expect(browserActionView({ url: 'x' })).toBeNull();
    expect(v.private).toBeUndefined();
    expect(browserActionView({ action: 'eval', browser: 'Edge', private: true })!.private).toBe(
      true,
    );
  });

  it("reads a session's browsers and tabs, from an older computer too", () => {
    const lease = (browser: string, name: string) => ({
      browser,
      browserName: name,
      color: 'blue',
      connected: true,
      openedAt: 1,
      lastUsed: 2,
    });
    const v = normalizeSessionBrowser({
      lease: lease('br_e', 'Edge'),
      leases: [lease('br_e', 'Edge'), lease('br_c', 'Chrome'), 'junk'],
      tabs: [
        {
          tabId: 100000,
          browser: 'br_e',
          browserName: 'Edge',
          url: 'https://a/',
          active: true,
          private: true,
        },
        { tabId: 7, browser: 'br_c', browserName: 'Chrome', url: 'https://b/', active: false },
        { tabId: 'x' },
      ],
      stop: null,
    });
    expect(v.leases.map((l) => l.browserName)).toEqual(['Edge', 'Chrome']);
    expect(v.lease?.browser).toBe('br_e');
    expect(v.tabs).toEqual([
      {
        tabId: 100000,
        browser: 'br_e',
        browserName: 'Edge',
        url: 'https://a/',
        active: true,
        private: true,
      },
      { tabId: 7, browser: 'br_c', browserName: 'Chrome', url: 'https://b/', active: false },
    ]);
    expect(tabsByBrowser(v).map((g) => [g.lease.browserName, g.tabs.map((t) => t.tabId)])).toEqual([
      ['Edge', [100000]],
      ['Chrome', [7]],
    ]);

    // An older Mother Claude: one lease, tabs without a browser.
    const old = normalizeSessionBrowser({
      lease: lease('br_c', 'Chrome'),
      tabs: [{ tabId: 7, url: 'https://b/', active: true }],
      stop: null,
    });
    expect(old.leases.length).toBe(1);
    expect(old.tabs[0]).toEqual({
      tabId: 7,
      browser: 'br_c',
      browserName: 'Chrome',
      url: 'https://b/',
      active: true,
    });
    expect(tabsByBrowser(old)[0].tabs.length).toBe(1);

    // Nothing: no lease, no tabs.
    const none = normalizeSessionBrowser({});
    expect([none.lease, none.leases, none.tabs, none.stop]).toEqual([null, [], [], null]);
  });

  it('puts a tab whose lease is gone under its own browser', () => {
    const v = normalizeSessionBrowser({
      leases: [],
      tabs: [{ tabId: 3, browser: 'br_x', browserName: 'Brave', url: 'https://c/', active: false }],
    });
    const groups = tabsByBrowser(v);
    expect(groups.length).toBe(1);
    expect(groups[0].lease.browserName).toBe('Brave');
    expect(groups[0].lease.connected).toBe(false);
  });

  it('groups the Browser page by session, the most recently used first', () => {
    const l = (id: string, session: string, browser: string, lastUsed: number): BrowserLease => ({
      id,
      session,
      title: session,
      browser,
      color: 'blue',
      openedAt: 0,
      lastUsed,
      connected: true,
    });
    const rows = leasesBySession([
      l('l1', 's1', 'chrome', 10),
      l('l2', 's2', 'chrome', 30),
      l('l3', 's1', 'edge', 50),
    ]);
    expect(rows.map((r) => [r.session, r.leases.map((x) => x.id)])).toEqual([
      ['s1', ['l3', 'l1']],
      ['s2', ['l2']],
    ]);
  });
});
