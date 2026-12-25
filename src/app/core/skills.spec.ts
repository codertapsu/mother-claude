import {
  SkillChange,
  changeText,
  loadingText,
  normalizeLook,
  normalizeSentFiles,
  normalizeSessionSkills,
  normalizeSkills,
  noteText,
  placeQuery,
  placeText,
  samePlace,
  skillNameFrom,
  skillNameProblem,
} from './skills';

describe('skills', () => {
  it('makes a name out of what a person types', () => {
    expect(skillNameFrom('  Release Notes!')).toBe('release-notes-');
    expect(skillNameFrom('PDF_Forms 2')).toBe('pdf-forms-2');
    expect(skillNameFrom('--x')).toBe('x');
    expect(skillNameFrom('Ghi chú đặc biệt')).toBe('ghi-chu-dac-biet');
    // As it is typed: the space comes before the next word.
    expect(skillNameFrom('release ')).toBe('release-');
    expect(skillNameProblem('release-')).toBe('');
    expect(skillNameFrom('a'.repeat(80))).toHaveLength(64);
    expect(skillNameProblem('release-notes')).toBe('');
    for (const bad of ['', '-', 'Release', '-a', 'a b', 'a--b', 'a'.repeat(65)]) {
      expect(skillNameProblem(bad), bad).not.toBe('');
    }
  });

  it('reads what the server says field by field', () => {
    const v = normalizeSkills({
      everywhere: [
        {
          place: { level: 'everywhere', account: 'default' },
          accountName: 'Default',
          skills: [{ name: 'pdf', command: '/pdf', byItself: false, files: 3 }, { nope: 1 }],
          synced: 2,
        },
      ],
      projects: [{ place: { level: 'project', project: '/w/shop' }, skills: [] }, 'x'],
      sessions: [{ place: { level: 'session' }, skills: [] }],
      changes: [
        { id: 'c1', name: 'pdf', at: 5, what: 'moved', place: { level: 'everywhere' } },
        { id: 'c2' },
      ],
    });
    expect(v.everywhere[0].skills).toHaveLength(1);
    expect(v.everywhere[0].skills[0]).toMatchObject({
      byItself: false,
      byHand: true,
      description: '',
    });
    expect(v.everywhere[0].synced).toBe(2);
    expect(v.projects.map((p) => p.name)).toEqual(['shop']);
    expect(v.sessions).toEqual([]);
    expect(v.changes.map((c) => c.what)).toEqual(['moved']);
    expect(normalizeSkills(null)).toEqual({
      everywhere: [],
      projects: [],
      folders: [],
      sessions: [],
      changes: [],
    });

    const own = normalizeSessionSkills(
      { own: { can: false, why: 'No.', loading: { state: 'odd' }, skills: [] } },
      's1',
    );
    expect(own).toMatchObject({ can: false, why: 'No.', loading: null, project: null });
    expect(own.own.place).toEqual({ level: 'session', session: 's1' });

    const look = normalizeLook({
      name: 'pdf',
      command: '/pdf',
      text: 'x',
      files: [{ path: 'SKILL.md', bytes: 1, text: true }, {}],
      notes: [{ about: 'runs', items: ['date', 1] }, { about: 'later' }],
    });
    expect(look.files).toHaveLength(1);
    expect(look.notes).toEqual([{ about: 'runs', items: ['date'] }]);
    expect(normalizeSentFiles({ files: [{ path: 'a', data: 'eA==', exec: true }, {}] })).toEqual([
      { path: 'a', data: 'eA==', exec: true },
    ]);
  });

  it('names a place in a request and tells two apart', () => {
    expect(placeQuery({ level: 'project', project: '/w/a b' }, { name: 'pdf' })).toBe(
      'level=project&project=%2Fw%2Fa+b&name=pdf',
    );
    expect(placeQuery({ level: 'everywhere' })).toBe('level=everywhere');
    const everywhere = { level: 'everywhere' } as const;
    expect(samePlace(everywhere, { level: 'everywhere', account: 'default' })).toBe(true);
    expect(samePlace(everywhere, { level: 'everywhere', account: 'acc_1' })).toBe(false);
    expect(samePlace({ level: 'session', session: 'a' }, { level: 'session', session: 'b' })).toBe(
      false,
    );
  });

  it('says in plain words what a skill could do and what happened', () => {
    expect(noteText({ about: 'runs', items: [] })).toContain('Runs these commands by itself');
    expect(loadingText({ state: 'afterTurn' })).toContain('once it has finished');
    expect(loadingText({ state: 'failed', error: 'no' })).toContain('no');
    const change = (what: SkillChange['what'], level: string) =>
      changeText({
        id: 'c',
        at: 0,
        what,
        name: 'x',
        place: { level, session: 's', project: '/p' } as unknown as SkillChange['place'],
      });
    expect(change('moved', 'everywhere')).toBe('Made available everywhere');
    expect(change('added', 'session')).toBe('Added to a session');
    expect(change('copied', 'project')).toBe('Copied to a project');
    expect(placeText({ level: 'project', project: 'C:\\dev\\shop' })).toBe(
      'in every session of the project shop',
    );
  });
});
