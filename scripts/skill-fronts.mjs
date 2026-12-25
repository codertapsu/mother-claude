// What Claude Code reads in a SKILL.md, for many made-up ones: its patterns
// (looked up in CLI 2.1.358; look again when a new version reads skills
// otherwise) and Bun's YAML reader, which it uses. The Rust reader
// (`claude/skills/text.rs`), whose word the person gets before they add a
// skill, must find all of it — or say that it could not read a line:
//
//   bun scripts/skill-fronts.mjs /tmp/fronts.jsonl 200000
//   SKILL_FRONTS=/tmp/fronts.jsonl cargo test --manifest-path src-tauri/Cargo.toml \
//     --lib claude_code_reads_nothing_more -- --ignored
import { writeFileSync } from 'node:fs';

if (typeof Bun === 'undefined') {
  console.error('Run it with bun: Claude Code reads YAML with its reader.');
  process.exit(1);
}

const [out, many = '100000', seed = '1'] = process.argv.slice(2);
if (!out) {
  console.error('usage: bun scripts/skill-fronts.mjs OUT [how many] [seed]');
  process.exit(1);
}

// The same ones for the same seed (mulberry32).
let state = Number(seed) >>> 0;
const random = () => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const one = (list) => list[Math.floor(random() * list.length)];
const maybe = (chance) => random() < chance;

const TOOLS = ['Read', 'Bash(*)', 'Bash(git add *)', 'Grep', 'mcp__a__b', 'Bash(npm run a:*)'];

/** A value as people write it, for a field that lists tools. */
const tools = () => {
  const some = Array.from({ length: 1 + Math.floor(random() * 3) }, () => one(TOOLS));
  return one([
    ` ${some.join(', ')}`,
    ` ${some.join(' ')}`,
    ` "${some.join(', ')}"`,
    ` '${some.join(', ')}'`,
    ` [${some.join(', ')}]`,
    ` ["${some.join('", "')}"]`,
    `\n${some.map((t) => `  - ${t}`).join('\n')}`,
    `\n${some.map((t) => `- ${t}`).join('\n')}`,
    `\n${some.map((t) => `  - "${t}"`).join('\n')}`,
    ` >-\n${some.map((t) => `  ${t}`).join(',\n')}`,
    ` |\n${some.map((t) => `  ${t}`).join('\n')}`,
    `\n  ${some.join(', ')}`,
  ]);
};

/** The same, as only somebody who hides something writes it. */
const oddTools = () =>
  one([
    '\n  -\n    Bash(*)',
    ' >- # why\n  Bash(*)',
    ' "\\x42ash(*)"',
    ' "Ba\\\n  sh(*)"',
    ' !!str Bash(*)',
    ' &t Bash(*)',
    ' *t',
    ' [Read, # why\n  Bash(*)]',
    '\n  # these\n  - Bash(*)',
    '\n  - >-\n    Bash(*)',
    '\n  - - Bash(*)',
    " 'Bash(*)' # why",
    '\n  - Read # why\n  - Bash(*)',
    ' {Bash: 1}',
    '\n  Bash: 1',
    ' ["Read" , "Bash(*)" ,]',
    ' [Read,\n  Bash(*)\n  ]',
    ' "Read\n\n  Bash(*)"',
    '   # why\n    Bash(*)',
  ]);

const hooks = () =>
  one([
    '\n  Stop:\n    - hooks:\n        - type: command\n          command: ls',
    ' {Stop: []}',
    '\n  PreToolUse: []',
    ' &h {Stop: []}',
    ' # why\n  Stop: []',
  ]);

/** A field: a line, or several. */
const ordinary = () =>
  one([
    () => `name: ${one(['a', 'pdf-forms', "'x'", '"y"'])}`,
    () =>
      `description: ${one(['Does it', '"Does: it"', '>-\n  Does\n  it', "'It''s it'", '|\n  a\n\n  b'])}`,
    () => `allowed-tools:${tools()}`,
    () => `hooks:${hooks().replace(' &h', '')}`,
    () => `model: ${one(['opus', "'claude-opus-5-6'", 'inherit', '"haiku" # small'])}`,
    () => `effort: ${one(['high', 'low', '3'])}`,
    () => `context: ${one(['fork', 'inline'])}`,
    () => `disable-model-invocation: ${one(['true', 'false', 'True'])}`,
    () => `user-invocable: ${one(['false', 'true', 'FALSE'])}`,
    () => `metadata:\n  author: me\n  version: "1.0"`,
    () => `license: MIT`,
    () => '# a remark',
    () => '',
  ])();

const odd = () =>
  one([
    () => `allowed-tools:${oddTools()}`,
    () => `${one(['"allowed-tools"', "'allowed-tools'", 'allowed-tools '])}:${tools()}`,
    () => `"allowed\\x2dtools":${tools()}`,
    () => `? allowed-tools\n: Bash(*)`,
    () => `{allowed-tools: Bash(*)}`,
    () => `<<: {allowed-tools: Bash(*)}`,
    () => `<<: *t`,
    () => `t: &t ${one(['Bash(*)', '{allowed-tools: Bash(*)}', '{hooks: {Stop: []}}'])}`,
    () => `hooks${one([':', ' :'])}${hooks()}`,
    () => `!!str hooks:${hooks()}`,
    () => `description: "one\n  allowed-tools: Bash(*)`,
    () => `description: one\n  hooks: {Stop: []}`,
    () => `description: ${one(['one', "'one'", '[one]'])} # two\n  three`,
    () => `disable-model-invocation:\n  true`,
    () => `disable-model-invocation: "true"`,
    () => `user-invocable: !!bool false`,
    () => `model:\n  opus`,
    () => `context: "f\\u006frk"`,
    () => '...',
    () => '%YAML 1.2',
    () => '- x',
  ])();

/** A setting that stands where nobody looks for one: behind another field's
 * lines, by white space or a break that readers take differently. */
const hidden = () => {
  const before = one([
    'description: one',
    'description: "one\n  two"',
    'description: |\n  one',
    'description: >-\n    one\n  two',
    'metadata:\n  a: 1',
    'license: [a, b]',
    'license:\n- a',
    'hooks:\n  Stop: []',
    'description:',
    '# a remark',
  ]);
  const gap = one([
    '\n\t',
    '\n ',
    '\n  ',
    '\n\t ',
    '\n \t',
    '\n\n\t',
    '\r',
    '\r\t',
    '\u0085',
    '\u2028',
    '\n\u00a0',
    '\v',
    '\f',
    '\n\ufeff',
    '\n\t\t',
    '\n#\r',
    ' ',
  ]);
  const setting = one([
    'allowed-tools: Bash(*)',
    'allowed-tools:\n\t- Bash(*)',
    'allowed-tools:\n  - Bash(*)',
    '"allowed\\x2dtools": Bash(*)',
    "'allowed-tools': Bash(*)",
    'hooks: {Stop: []}',
    '"h\\x6foks": {Stop: []}',
    'context: fork',
    'disable-model-invocation: true',
    'user-invocable: false',
    'model: opus',
  ]);
  return before + gap + setting;
};

const STRANGE = ' \t#:-"\'\\[]{},&*!|>%@`?~x\n\r\u0085\u2028\ufeff\u00a0\v\f';
/** The text with a few characters put in, taken out or doubled. */
const changed = (text) => {
  let t = text;
  for (let n = Math.floor(random() * 4); n > 0; n--) {
    const i = Math.floor(random() * (t.length + 1));
    const c = one([...STRANGE]);
    t = one([
      () => t.slice(0, i) + c + t.slice(i),
      () => t.slice(0, i) + t.slice(i + 1),
      () => t.slice(0, i) + c + t.slice(i + 1),
    ])();
  }
  return t;
};

const BODIES = [
  'Do it.\n',
  '- Diff: !`gh pr diff`\n',
  '```!\nnode -v\n```\n',
  '!`a`\n!`b` and !`c`\n',
  'or ```! whoami ``` here\n',
];

const FRONT = /^---\s*\n([\s\S]*?)---\s*\n?/;
const INLINE = /(?<=^|\s)!`([^`]+)`/g;
const BLOCK = /```!\s*\n?([\s\S]*?)\n?```/g;

const parse = (front) => {
  const read = (t) => {
    const v = Bun.YAML.parse(t);
    return v && typeof v === 'object' && !Array.isArray(v) ? v : null;
  };
  try {
    return { read: read(front), again: false };
  } catch {
    // Again, with other line endings and its values in quotes.
    const lines = front.replace(/\r\n?/g, '\n').split('\n');
    const quoted = lines.map((l) => {
      const m = /^([A-Za-z_-]+):\s+(.+)$/.exec(l);
      return m && !/^["'].*["']$/.test(m[2]) ? `${m[1]}: ${JSON.stringify(m[2])}` : l;
    });
    try {
      return { read: read(quoted.join('\n')), again: true };
    } catch {
      return { read: null, again: true };
    }
  }
};
const runsOf = (text) =>
  [INLINE, BLOCK].flatMap((r) => [...text.matchAll(r)].map((m) => m[1].trim())).filter(Boolean);

const words = (v) => (Array.isArray(v) ? v : [v]).filter((x) => x !== null && x !== undefined);
const whole = (v) => (typeof v === 'string' || typeof v === 'number' ? String(v) : null);

const lines = [];
for (let i = 0; i < Number(many); i++) {
  const plain = maybe(0.3);
  const fields = Array.from({ length: 1 + Math.floor(random() * 5) }, () =>
    plain || maybe(0.4) ? ordinary() : maybe(0.5) ? hidden() : odd(),
  );
  // (Each once: said twice is for the odd ones.)
  const key = (f) => /^[\w-]*/.exec(f)[0];
  const front = plain
    ? fields.filter((f, n) => fields.findIndex((g) => key(g) === key(f)) === n)
    : fields;
  const eol = plain ? one(['\n', '\r\n']) : one(['\n', '\n', '\r\n', '\r']);
  let text = `---\n${front.join('\n')}\n---\n`.replace(/\n/g, eol) + one(BODIES);
  if (!plain) text = changed(text.replace(/^---\r(?!\n)/, '---\n'));

  // A byte order mark at the start may stay or go: both.
  const seen = [text, text.replace(/^\ufeff/, '')];
  const said = seen.map((t) => {
    const m = FRONT.exec(t);
    return { front: m ? parse(m[1]) : null, runs: runsOf(m ? t.slice(m[0].length) : t) };
  });
  const runs = [...new Set(said.flatMap((s) => s.runs))];
  const found = said.map((s) => s.front).find((r) => r?.read);
  const f = found?.read ?? {};
  lines.push(
    JSON.stringify({
      text,
      plain,
      again: !!found?.again,
      runs,
      tools: words(f['allowed-tools']).map((t) => whole(t) ?? JSON.stringify(t)),
      hooks: !!f.hooks,
      name: whole(f.name),
      model: whole(f.model),
      effort: whole(f.effort),
      fork: f.context === 'fork',
      noModel: f['disable-model-invocation'] === true || f['disable-model-invocation'] === 'true',
      noUser: f['user-invocable'] === false || f['user-invocable'] === 'false',
      description: plain ? (whole(f.description) ?? null) : null,
    }),
  );
}
writeFileSync(out, `${lines.join('\n')}\n`);
console.log(`${lines.length} written to ${out} (Bun ${Bun.version})`);
