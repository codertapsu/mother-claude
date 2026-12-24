import { Resources, gigabytes, planFill, programText, roomLine } from './resources';

const GIB = 1024 ** 3;

function has(over: Partial<Resources> = {}): Resources {
  return {
    hardware: { cpus: 12, memory: 64 * GIB },
    room: { freeMemory: 41 * GIB, sessions: 0, working: 0 },
    chatgpt: { state: 'ready', usedUp: false },
    claude: [],
    ...over,
  };
}

describe('what a computer has, in words', () => {
  it('says its room in one line, and nothing before it was measured', () => {
    expect(roomLine(has())).toBe('41 GB of 64 GB memory free · 12 processors');
    const room = {
      freeMemory: 3.54 * GIB,
      busy: 37.6,
      freeDisk: 812 * GIB,
      sessions: 1,
      working: 1,
    };
    expect(roomLine(has({ room }))).toBe(
      '3.5 GB of 64 GB memory free · 12 processors, 38 % busy · 812 GB disk free',
    );
    expect(roomLine(has({ hardware: { cpus: 12, memory: 0 } }))).toBe('');
    expect(gigabytes(0)).toBe('0 GB');
  });

  it('says how full a plan is by the windows it knows', () => {
    const w = (key: string, pct: number) => ({ key, label: key, pct });
    expect(planFill([w('five_hour', 42.4), w('seven_day', 10), w('seven_day_opus', 3)])).toBe(
      '5 hours 42 %, week 10 %',
    );
    expect(planFill([w('seven_day', 10)])).toBe('week 10 %');
    expect(planFill(undefined)).toBe('');
  });

  it('names a program with its version, and an engine that is off', () => {
    expect(programText({ name: 'node', label: 'Node.js', version: '24.18.0' })).toBe(
      'Node.js 24.18.0',
    );
    expect(programText({ name: 'docker', label: 'Docker', version: '29.1', running: false })).toBe(
      'Docker 29.1 (its engine is off)',
    );
    expect(programText({ name: 'adb', label: '' })).toBe('adb');
  });
});
