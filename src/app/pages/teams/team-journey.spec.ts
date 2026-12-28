import BUILTIN_TEMPLATES from '../../core/mock/builtin-templates.json';
import { TeamTemplate } from '../../core/teams';
import { teamJourney } from './team-journey';

/** The server's own built-ins (the mock's copy, pinned by a Rust test). */
const builtins = BUILTIN_TEMPLATES as unknown as TeamTemplate[];
const builtin = (id: string): TeamTemplate => {
  const t = builtins.find((x) => x.id === id);
  if (!t) throw new Error(`no built-in ${id}`);
  return t;
};
const ids = (t: TeamTemplate) => teamJourney(t).stations.map((s) => s.id);

describe('teamJourney', () => {
  it('walks every built-in from the brief to the finish, each beat at one of its stations', () => {
    expect(builtins.length).toBe(31);
    for (const t of builtins) {
      const j = teamJourney(t);
      const at = j.stations.map((s) => s.id);
      expect(at.slice(0, 4)).toEqual(['brief', 'plan', 'approve', 'work']);
      expect(at.slice(-2)).toEqual(['final', 'finish']);
      expect(new Set(at).size).toBe(at.length);
      const lanes = new Set(j.stations.find((s) => s.id === 'work')?.lanes?.map((l) => l.id));
      for (const b of j.beats) {
        expect(at).toContain(b.station);
        expect(b.caption.trim()).not.toBe('');
        for (const l of b.lanes ?? []) expect(lanes.has(l)).toBe(true);
      }
      // In order, but for what goes back: the last beat closes the goal.
      expect(j.beats[0].station).toBe('brief');
      expect(j.beats[j.beats.length - 1]).toEqual(
        expect.objectContaining({ station: 'finish', tone: 'done' }),
      );
      // Every built-in asks you to approve the plan.
      expect(j.stations[2]).toEqual(expect.objectContaining({ actor: 'you', who: 'You' }));
    }
  });

  it('end-to-end delivery: Mother Claude’s gate, the reviewer, a merge into main', () => {
    const j = teamJourney(builtin('end-to-end-delivery'));
    expect(j.stations.map((s) => s.id)).toEqual([
      'brief',
      'plan',
      'approve',
      'work',
      'gate',
      'review',
      'integrate',
      'final',
      'finish',
    ]);
    const work = j.stations[3];
    // The implementers share one lane; the reviewer reviews at its stage.
    expect(work.lanes?.map((l) => l.roles)).toEqual([['implementer-1', 'implementer-2']]);
    expect(work.lanes?.[0].detail).toContain('each in its own worktree');
    const gate = j.stations[4];
    expect(gate).toEqual(expect.objectContaining({ who: 'Mother Claude', actor: 'mc' }));
    expect(gate.text).toContain('npm test');
    expect(j.stations[5].stages?.map((s) => s.who)).toEqual(['Reviewer']);
    expect(j.stations[6].text).toBe(
      'Once a task is done, the lead merges it into team. What builds on it starts from there.',
    );
    expect(j.stations[8].text).toContain('The lead merges it into main.');
    // The gate fails, the task goes back, then passes.
    const tones = j.beats.map((b) => `${b.station}:${b.tone}`);
    expect(tones.slice(4, 7)).toEqual(['gate:back', 'work:back', 'gate:go']);
    expect(j.beats.find((b) => b.tone === 'back' && b.station === 'work')?.lanes).toEqual([
      'kind:implementer',
    ]);
    expect(j.beats[j.beats.length - 1].caption).toBe(
      'The lead merges into main and closes the goal with its report.',
    );
  });

  it('names the checks and their computers, and keeps a final stage out of the tasks', () => {
    const base = builtin('end-to-end-delivery');
    const t: TeamTemplate = {
      ...base,
      integration: {
        ...base.integration,
        checks: [
          { id: 'win', title: 'The tests on Windows', cmd: 'npm test', machine: 'os:windows' },
          { id: 'dmg', cmd: 'make dmg', whole: true },
          { id: 'msi', title: 'The installer', cmd: 'make msi', machine: 'PC', whole: true },
        ],
      },
      review: {
        stages: [...(base.review?.stages ?? []), { id: 'try', by: 'user', finalOnly: true }],
      },
    };
    const j = teamJourney(t);
    const at = (id: string) => j.stations.find((s) => s.id === id);
    expect(at('gate')?.text).toContain(
      'Then its checks: The tests on Windows (any Windows computer).',
    );
    expect(at('final')?.text).toContain(
      'Mother Claude first checks the whole change: make dmg; The installer (PC).',
    );
    // The tasks go through the reviewer alone; the goal through both.
    expect(at('review')?.stages?.map((s) => s.who)).toEqual(['Reviewer']);
    expect(at('final')?.who).toBe('Reviewer → You');
    // Without checks the words stay as they were.
    const plain = teamJourney(base).stations.find((s) => s.id === 'final');
    expect(plain?.text).not.toContain('first checks');
  });

  it('says which goals a stage of the final review alone is for', () => {
    // Who tries a game waits for one with something to try; the reviewer of
    // its code reads every goal.
    const final = (id: string) => teamJourney(builtin(id)).stations.find((s) => s.id === 'final');
    const game = final('game-studio');
    expect(game?.who).toBe('Reviewer → Playtester → Store and safety checker → The lead → You');
    expect(game?.stages?.map((s) => [s.who, s.only])).toEqual([
      ['Playtester', 'Only for a goal with such work: implementation, test, fix.'],
      ['Store and safety checker', 'Only for a goal with such work: implementation, test, fix.'],
    ]);
    // One without classes: every goal.
    const campaign = final('campaign-studio');
    expect(campaign?.stages?.map((s) => [s.who, s.only])).toEqual([['Brand reviewer', '']]);
    expect(teamJourney(builtin('campaign-studio')).stations.map((s) => s.id)).toContain('review');
  });

  it('software delivery: the lead runs the gate and merges; a read-only scout hands on', () => {
    const j = teamJourney(builtin('software-delivery'));
    expect(ids(builtin('software-delivery'))).not.toContain('gate');
    const work = j.stations.find((s) => s.id === 'work');
    expect(work?.lanes?.map((l) => l.id)).toEqual(['frontend', 'backend', 'scout']);
    expect(work?.lanes?.find((l) => l.id === 'scout')?.detail).toContain('changes nothing');
    expect(work?.handoffs).toEqual([
      'Scout → Frontend: what the code already does',
      'Scout → Backend & API: what the code already does',
    ]);
    const review = j.stations.find((s) => s.id === 'review');
    expect(review?.who).toBe('Reviewer → The lead');
    expect(review?.back).toContain('After 3 rounds');
    expect(j.stations.find((s) => s.id === 'integrate')?.text).toBe(
      'Once a task is done, the lead runs npm test on it and merges it into main. What builds on it starts from there.',
    );
    // The work starts with the scout and goes on to the frontend.
    const work1 = j.beats.filter((b) => b.station === 'work' && b.tone === 'go');
    expect(work1.map((b) => b.lanes)).toEqual([['scout'], ['frontend']]);
  });

  it('a marketing campaign: the flow, a checker, the lead reviews, the work stays in its folders', () => {
    const t = builtin('marketing-campaign');
    const j = teamJourney(t);
    expect(j.stations.map((s) => s.id)).toEqual([
      'brief',
      'plan',
      'approve',
      'work',
      'review',
      'final',
      'finish',
    ]);
    const path = j.beats.filter((b) => b.station === 'work' && b.tone === 'go');
    expect(path.map((b) => b.lanes?.[0])).toEqual(['researcher', 'copywriter', 'brand-reviewer']);
    expect(path[2].caption).toBe('Brand reviewer checks what Copywriter finished.');
    // Who runs each role, where that is ChatGPT.
    const lanes = j.stations.find((s) => s.id === 'work')?.lanes ?? [];
    const detail = (id: string) => lanes.find((l) => l.id === id)?.detail;
    expect(detail('designer')).toBe('ChatGPT');
    expect(detail('social')).toBe('ChatGPT, else Claude');
    expect(detail('researcher')).toBe('sonnet');
    // A send-back goes to the last role on the way that writes.
    expect(j.beats.find((b) => b.station === 'work' && b.tone === 'back')?.lanes).toEqual([
      'copywriter',
    ]);
    expect(j.stations.find((s) => s.id === 'review')?.who).toBe(t.roles.find((r) => r.lead)?.title);
    expect(j.stations[j.stations.length - 1].text).toMatch(
      /^The work stays in the team’s folders\./,
    );
  });

  it('across computers: where each role works, and the gate before the merge', () => {
    const j = teamJourney(builtin('across-computers'));
    const lanes = j.stations.find((s) => s.id === 'work')?.lanes ?? [];
    const detail = (id: string) => lanes.find((l) => l.id === id)?.detail ?? '';
    expect(detail('cross-check')).toContain('on any Windows computer');
    expect(detail('remote')).toContain('folder: On another computer');
    expect(detail('builder')).toContain('its own worktree');
    expect(j.stations.find((s) => s.id === 'integrate')?.title).toBe('Gate and merge');
  });

  it('mac and windows: checked on both, and tried on each by a tester at the end alone', () => {
    const j = teamJourney(builtin('mac-windows-delivery'));
    const at = (id: string) => j.stations.find((s) => s.id === id);
    // The testers only review: they take no lane of the work.
    expect(at('work')?.lanes?.map((l) => l.id)).toEqual(['kind:developer', 'windows-developer']);
    expect(at('gate')?.text).toContain('Then its checks: On Windows (any Windows computer).');
    expect(at('gate')?.text).toContain('Work that comes from another computer is checked');
    expect(at('gate')?.text).not.toContain('another team');
    expect(at('review')?.who).toBe('Reviewer → The lead');
    expect(at('final')?.who).toBe('Reviewer → Mac tester → Windows tester → The lead → You');
    expect(at('final')?.stages?.map((s) => s.who)).toEqual(['Mac tester', 'Windows tester']);
    expect(at('final')?.text).toMatch(/^Mother Claude first checks the whole change: .*Windows/);
    // Without a computer or a team beside it, nothing comes from elsewhere.
    const plain = teamJourney(builtin('end-to-end-delivery')).stations;
    expect(plain.find((s) => s.id === 'gate')?.text).not.toContain('the same way');
    expect(plain.find((s) => s.id === 'final')?.stages).toEqual([]);
  });

  it('a team that leads others: what they share first, then each its part, handed over', () => {
    const t = builtin('several-teams');
    const j = teamJourney(t);
    const at = (id: string) => j.stations.find((s) => s.id === id);
    const lanes = at('work')?.lanes ?? [];
    expect(lanes.map((l) => [l.id, !!l.team])).toEqual([
      ['contracts', false],
      ['teams', true],
    ]);
    expect(lanes[1].detail).toContain('the lead asks you for them, you start them');
    expect(at('work')?.text).toContain('A part for another team becomes a goal there');
    expect(at('gate')?.text).toContain('What another team hands over is checked the same way');
    const work = j.beats.filter((b) => b.station === 'work');
    expect(work.map((b) => [b.lanes, b.tone])).toEqual([
      [['contracts'], 'go'],
      [['teams'], 'go'],
      [['teams'], 'go'],
      [['teams'], 'back'],
      [['teams'], 'back'],
    ]);
    expect(work[0].caption).toBe(
      'First what the teams share: Contracts and shell writes it, and the lead merges it.',
    );
    expect(work[3].caption).toBe('The work goes back to that team, with the output.');

    // The ones a template names, each with its part; put together to be
    // checked when one has a repository of its own.
    const named: TeamTemplate = {
      ...t,
      teams: [
        { id: 'pay', title: 'Pay', template: 'module-team', mount: 'apps/pay' },
        {
          id: 'map',
          title: 'Map',
          template: 'module-team',
          owns: ['src/a/**', 'src/b/**', 'src/c/**', 'src/d/**'],
        },
      ],
    };
    const k = teamJourney(named);
    const beside = (k.stations.find((s) => s.id === 'work')?.lanes ?? []).filter((l) => l.team);
    expect(beside.map((l) => [l.id, l.title, l.detail])).toEqual([
      ['team:pay', 'Pay', 'a team of its own · apps/pay, a repository of its own'],
      ['team:map', 'Map', 'a team of its own · src/a/**, src/b/**, src/c/**, …'],
    ]);
    expect(k.stations.find((s) => s.id === 'final')?.text).toContain(
      'Mother Claude first puts the repositories together, then checks the whole: The whole application.',
    );
    expect(at('final')?.text).toContain('Mother Claude first checks the whole change:');
  });

  it('a team started for another: its goals, its approvals and its work go by that team', () => {
    const t = builtin('module-team');
    const led = (plans: 'lead' | 'user', copy: boolean) =>
      teamJourney(t, { plan: 'user', finish: 'user', leader: { label: 'shop', plans, copy } });
    const j = led('lead', true);
    const at = (x: typeof j, id: string) => x.stations.find((s) => s.id === id);
    expect(j.stations[0]).toEqual(
      expect.objectContaining({ id: 'brief', title: 'Its part', who: 'The lead of shop' }),
    );
    expect(at(j, 'approve')?.who).toBe('The lead of shop');
    expect(at(j, 'approve')?.text).toContain('or passes them on to you');
    // Nobody asks for your last verdict: yours is the one on the whole.
    expect(at(j, 'final')?.who).toBe('Reviewer → The lead');
    expect(at(j, 'finish')).toEqual(
      expect.objectContaining({ title: 'Hand-over', actor: 'mc', who: 'Mother Claude' }),
    );
    expect(j.beats[j.beats.length - 1]).toEqual({
      station: 'finish',
      tone: 'done',
      caption: 'The work is handed over to the shop team.',
    });
    // In a repository of its own that lead reads it there, and it finishes
    // it itself; the plans are yours when the link says so.
    const own = led('user', false);
    expect(at(own, 'approve')?.who).toBe('You');
    expect(at(own, 'final')?.who).toBe('Reviewer → The lead → You → The lead of shop');
    expect(at(own, 'finish')?.title).toBe('Finish');
    // It leads none itself.
    const both = teamJourney(builtin('several-teams'), {
      leader: { label: 'shop', plans: 'lead', copy: true },
    });
    expect(at(both, 'work')?.lanes?.some((l) => l.team)).toBe(false);
  });

  it('follows the choices made when starting: who approves the plan and the finish', () => {
    const t = builtin('research');
    const lead = teamJourney(t, { plan: 'lead', finish: 'lead' });
    expect(lead.stations[2]).toEqual(expect.objectContaining({ actor: 'lead' }));
    expect(lead.beats[2].caption).toBe('The lead approves its plan.');
    expect(lead.stations.find((s) => s.id === 'final')?.actor).toBe('lead');
    const you = teamJourney(t, { finish: 'user' });
    const final = you.stations.find((s) => s.id === 'final');
    expect(final?.actor).toBe('you');
    expect(final?.who.endsWith('You')).toBe(true);
  });

  it('a lead alone does the work itself', () => {
    const j = teamJourney({
      id: 'solo',
      name: 'Solo',
      roles: [{ id: 'lead', title: 'Lead', lead: true }],
    });
    const work = j.stations.find((s) => s.id === 'work');
    expect(work?.lanes).toEqual([]);
    expect(work?.who).toBe('Lead');
    expect(j.beats.find((b) => b.station === 'work')?.caption).toBe(
      'The lead does the work itself.',
    );
    expect(ids({ id: 'x', name: 'X', roles: [] })).toContain('finish');
  });
});
