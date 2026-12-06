// Which of a lease's tab groups a new tab goes into. A lease has one group
// per window the session works in; a private (incognito, InPrivate) window
// is another profile, so a tab never moves between a private window and a
// normal one, and the extension never moves a tab between windows at all.
// Pure: unit-tested without a browser.

export interface GroupRef {
  groupId: number;
  /** In a private (incognito, InPrivate) window. */
  private: boolean;
}

/**
 * The group a new tab of the wanted kind joins: the first of `prefer` that
 * is one of the lease's groups of that kind (the tab that opened it, the
 * lease's active tab), else the newest group of that kind, else none (a new
 * group is made).
 */
export function groupFor(
  groups: readonly GroupRef[],
  wantPrivate: boolean,
  prefer: readonly (number | undefined)[],
): GroupRef | undefined {
  const ofKind = groups.filter((g) => g.private === wantPrivate);
  for (const id of prefer) {
    const hit = id === undefined ? undefined : ofKind.find((g) => g.groupId === id);
    if (hit) return hit;
  }
  return ofKind[ofKind.length - 1];
}

/**
 * Whether a new tab nobody chose a window kind for is private: as the
 * lease's active tab, else as its first group, else as the lease was opened
 * (`lease.open` with `private`), else a normal window.
 */
export function defaultPrivate(
  activeTabPrivate: boolean | undefined,
  groups: readonly GroupRef[],
  startsPrivate: boolean | undefined,
): boolean {
  if (activeTabPrivate !== undefined) return activeTabPrivate;
  const first = groups[0];
  if (first) return first.private;
  return startsPrivate === true;
}

/**
 * A group went away: it was the lease's last one and the user removed it
 * (closed its tabs, ungrouped it) — that is a Stop. A group that went with
 * its window, one the extension removed itself, or one of several is not.
 */
export function removalIsStop(opts: {
  expected: boolean;
  windowClosed: boolean;
  groupsLeft: number;
}): boolean {
  return !opts.expected && !opts.windowClosed && opts.groupsLeft === 0;
}
