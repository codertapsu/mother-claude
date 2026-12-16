import { EXPIRY_WARN_MS } from '../core/accounts';
import { accountFixture } from '../core/mock/fixtures';
import { expiryLine, signInLine } from './accounts';

describe('shared/accounts', () => {
  // 1 July 2026, noon: a year's end in December is the same year.
  const now = new Date(2026, 6, 1, 12, 0).getTime();
  const DAY = 24 * 3_600_000;

  it('says Claude refuses an account in its own words, red', () => {
    const a = accountFixture({
      id: 'acc_0123456789ab',
      email: 'me@example.test',
      subscription: 'max',
      refused: {
        kind: 'oauth_org_not_allowed',
        message: "Claude Code can't use your Claude subscription",
        at: now,
      },
    });
    expect(signInLine(a)).toEqual({
      text: "Claude refuses its turns: Claude Code can't use your Claude subscription",
      tone: 'red',
    });
    // What is wrong with the sign-in itself comes first.
    expect(signInLine({ ...a, attention: 'signedOut' }).text).toBe('Signed out');
  });

  it('says when a browser sign-in ends: quiet while far, amber within a week, red once passed', () => {
    const at = (offset: number) =>
      accountFixture({ id: 'a', expires: { at: now + offset, from: 'claudeCode' } });
    expect(expiryLine(accountFixture({ id: 'a' }), now)).toBeNull();
    expect(expiryLine(at(27 * DAY), now)).toEqual({
      text: 'Signed in until Jul 28',
      tone: 'muted',
    });
    const soon = expiryLine(at(2 * DAY + 4 * 3_600_000), now)!;
    expect(soon.tone).toBe('amber');
    expect(soon.text).toMatch(/^Its sign-in ends in 2d 4h: sign in again before Fri /);
    expect(expiryLine(at(EXPIRY_WARN_MS + 60_000), now)?.tone).toBe('muted');
    expect(expiryLine(at(-DAY), now)).toEqual({
      text: 'Its sign-in ended Jun 30: sign in again',
      tone: 'red',
    });
  });

  it("says a token's end: about a year from when it was made, at the latest from when it was saved", () => {
    const year = 365 * DAY;
    const made = accountFixture({
      id: 't',
      kind: 'token',
      expires: { at: now - DAY + year, from: 'tokenMade' },
    });
    expect(expiryLine(made, now)).toEqual({
      text: 'Its token lasts until about Jun 30, 2027',
      tone: 'muted',
    });
    const saved = { ...made, expires: { at: now + 3 * DAY, from: 'tokenSaved' as const } };
    expect(expiryLine(saved, now)?.text).toMatch(
      /^Its token ends in 3d at the latest: get a new one before /,
    );
    const ended = { ...made, expires: { at: now - DAY, from: 'tokenMade' as const } };
    expect(expiryLine(ended, now)).toEqual({
      text: 'Its token ended about Jun 30: get a new one',
      tone: 'red',
    });
  });
});
