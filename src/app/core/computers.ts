import { tr } from './i18n/i18n';
import { AllResources, Resources } from './resources';

/**
 * Naming a computer by what it is and has (docs/MACHINES.md "Where there is
 * room"), as a role, a check or a run asks for one: `any`, `has:docker`,
 * `os:windows has:docker` — read as the server reads it (`choice::Needs`).
 */
export interface Needs {
  /** `windows`, `macos`, `linux`. */
  os?: string;
  /** Programs by their names in the list, and `chatgpt`. */
  has: string[];
}

export const ANY_COMPUTER = 'any';

/** Other names people ask for a program by, and its own in the list (the
 * server's `programs::name_of`). */
const ALSO: Record<string, string> = {
  nodejs: 'node',
  npm: 'node',
  python3: 'python',
  rust: 'cargo',
  rustc: 'cargo',
  golang: 'go',
  jdk: 'java',
  '.net': 'dotnet',
  android: 'adb',
  xcodebuild: 'xcode',
  powershell: 'pwsh',
};

/** What a role's or a check's `machine` asks for; null when it names a
 * computer, only a system (a paired one of it), or nothing. */
export function needsOf(spec: string | undefined): Needs | null {
  const words = (spec ?? '').trim().split(/\s+/).filter(Boolean);
  if (!words.length || (words.length === 1 && words[0].startsWith('os:'))) return null;
  const out: Needs = { has: [] };
  for (const w of words) {
    if (w.startsWith('os:')) out.os = w.slice(3).toLowerCase();
    else if (w.startsWith('has:')) {
      const asked = w.slice(4).toLowerCase();
      const name = ALSO[asked] ?? asked;
      if (!out.has.includes(name)) out.has.push(name);
    } else if (w !== ANY_COMPUTER) return null;
  }
  return out;
}

/** The names people know the programs of the list by, where they differ. */
const LABELS: Record<string, string> = {
  chatgpt: 'ChatGPT',
  git: 'Git',
  docker: 'Docker',
  node: 'Node.js',
  yarn: 'Yarn',
  bun: 'Bun',
  deno: 'Deno',
  python: 'Python',
  cargo: 'Rust',
  go: 'Go',
  java: 'Java',
  dotnet: '.NET',
  ruby: 'Ruby',
  php: 'PHP',
  flutter: 'Flutter',
  adb: 'Android platform tools',
  xcode: 'Xcode',
  cmake: 'CMake',
  ffmpeg: 'FFmpeg',
  gh: 'GitHub CLI',
  terraform: 'Terraform',
  pwsh: 'PowerShell 7',
};

/** A system as people name it. */
export function osWords(os: string): string {
  switch (os) {
    case 'windows':
      return 'Windows';
    case 'macos':
      return 'Mac';
    case 'linux':
      return 'Linux';
    default:
      return os;
  }
}

/** What is asked for, in words: "any computer with Docker". */
export function needsWords(n: Needs): string {
  const things = n.has.map((x) => LABELS[x] ?? x).join(', ');
  const os = n.os ? osWords(n.os) : '';
  if (os && things) return tr('any {os} computer with {things}', { os, things });
  if (os) return tr('any {os} computer', { os });
  return things ? tr('any computer with {things}', { things }) : tr('any computer');
}

/** Whether a computer is and has what is asked for, as it said last. */
export function hasWhat(n: Needs, os: string, has: Resources | undefined): boolean {
  if (n.os && n.os !== os) return false;
  return n.has.every((name) => {
    if (name === 'chatgpt') return has?.chatgpt.state === 'ready' && !has.chatgpt.usedUp;
    const p = has?.programs?.find((x) => x.name === name);
    return !!p && p.running !== false;
  });
}

export interface ComputerChoice {
  /** What is written: `has:docker`. */
  spec: string;
  label: string;
}

/** The ways to leave the computer open that a list offers: any of them, and
 * one with each program some of them has (what every one needs for its work
 * left out). */
export function openChoices(all: AllResources | null): ComputerChoice[] {
  const found = new Map<string, string>();
  for (const c of all ? [all.here, ...all.machines] : []) {
    for (const p of c.has?.programs ?? []) {
      if (p.name !== 'git') found.set(p.name, p.label || LABELS[p.name] || p.name);
    }
  }
  const with_ = [...found].map(([name, label]) => ({
    spec: `has:${name}`,
    label: tr('One with {program}', { program: label }),
  }));
  with_.sort((a, b) => a.label.localeCompare(b.label));
  return [{ spec: ANY_COMPUTER, label: tr('Any of your computers') }, ...with_];
}
