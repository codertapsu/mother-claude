import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { decodeIncoming } from '../../src/shared/protocol.ts';
import { defaultPrivate, groupFor, removalIsStop } from '../../src/shared/windows.ts';

const normalA = { groupId: 1, private: false };
const privateB = { groupId: 2, private: true };
const normalC = { groupId: 3, private: false };

describe('a lease across windows', () => {
  it('puts a new tab in a group of the kind asked for, the preferred one first', () => {
    const groups = [normalA, privateB, normalC];
    assert.equal(groupFor(groups, false, [undefined, undefined]), normalC, 'the newest normal one');
    assert.equal(groupFor(groups, false, [1]), normalA, 'the opener’s group');
    assert.equal(groupFor(groups, true, [1, 2]), privateB, 'never a group of the other kind');
    assert.equal(groupFor(groups, true, [99]), privateB);
    assert.equal(groupFor([normalA], true, [1]), undefined, 'none: a new group is made');
    assert.equal(groupFor([], false, []), undefined);
  });

  it('opens a tab nobody chose a window kind for as the active tab, the first group or the lease', () => {
    assert.equal(defaultPrivate(true, [normalA], false), true, 'the active tab decides');
    assert.equal(defaultPrivate(false, [privateB], true), false);
    assert.equal(defaultPrivate(undefined, [privateB, normalA], false), true, 'the first group');
    assert.equal(defaultPrivate(undefined, [], true), true, 'opened for a private window');
    assert.equal(defaultPrivate(undefined, [], undefined), false, 'else a normal window');
  });

  it('stops the session only when the user removes its last group', () => {
    const stop = (expected: boolean, windowClosed: boolean, groupsLeft: number) =>
      removalIsStop({ expected, windowClosed, groupsLeft });
    assert.equal(stop(false, false, 0), true, 'its last group, closed by the user');
    assert.equal(stop(false, false, 1), false, 'one of several');
    assert.equal(stop(false, true, 0), false, 'it went with its window');
    assert.equal(stop(true, false, 0), false, 'the extension removed it');
  });

  it('reads private on lease.open, and only a true one', () => {
    const open = (extra: Record<string, unknown>) =>
      decodeIncoming(
        JSON.stringify({ type: 'lease.open', id: 'r1', lease: 'l_1', session: {}, ...extra }),
      );
    const yes = open({ private: true });
    assert.ok(yes.ok && yes.frame.type === 'lease.open' && yes.frame.private === true);
    for (const v of [false, 'true', 1]) {
      const no = open({ private: v });
      assert.ok(no.ok && no.frame.type === 'lease.open' && no.frame.private === undefined);
    }
  });
});
