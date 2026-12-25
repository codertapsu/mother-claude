// What the server says about skills, in the language shown (docs/SKILLS.md).
// The server writes these in English (`src-tauri/src/claude/skills.rs`,
// `skills/{files,source,live,changes}.rs`); the ones it takes from a fixed
// list are matched here, names and numbers kept (docs/I18N.md, "Server text
// drawn from a fixed list"), and anything else is shown as it came. Mirrors
// those files: change both together.

import { describeError } from './api.service';
import { tr } from './i18n/i18n';
import { moveText } from './moves-text';

type Rule = readonly [RegExp, (m: string[]) => string];

const RULES: readonly Rule[] = [
  // ── what cannot be a skill (files.rs, source.rs) ──
  [/^It has no SKILL\.md\.$/, () => tr('It has no SKILL.md.')],
  [
    /^It has (\d+) files; a skill can have (\d+)\.$/,
    (m) => tr('It has {n} files; a skill can have {max}.', { n: m[1], max: m[2] }),
  ],
  [
    /^It has more than (\d+) files\.$/,
    (m) => tr('It has more than {n} files, the most a skill can have.', { n: m[1] }),
  ],
  [/^It has too many folders in folders\.$/, () => tr('It has too many folders in folders.')],
  [
    /^(.+): not a path inside a skill\.$/,
    (m) => tr('{path}: not a path inside a skill.', { path: m[1] }),
  ],
  [/^(.+): its path is too long\.$/, (m) => tr('{path}: its path is too long.', { path: m[1] })],
  [
    /^(.+): too many folders in folders\.$/,
    (m) => tr('{path}: too many folders in folders.', { path: m[1] }),
  ],
  [
    /^(.+): a name Windows cannot keep\.$/,
    (m) => tr('{path}: a name Windows cannot keep.', { path: m[1] }),
  ],
  [
    /^(.+): two files with this name, which a Mac or Windows takes for one\.$/,
    (m) =>
      tr('{path}: two files with this name, which a Mac or Windows takes for one.', {
        path: m[1],
      }),
  ],
  [
    /^It is larger than (\d+) MB, the most a skill can have here\.$/,
    (m) => tr('It is larger than {n} MB, the most a skill can have here.', { n: m[1] }),
  ],
  [
    /^It is a plugin, not only a skill: it could bring hooks and MCP servers\. Install it on the Plugins page\.$/,
    () =>
      tr(
        'It is a plugin, not only a skill: it could bring hooks and MCP servers. Install it on the Plugins page.',
      ),
  ],
  [/^Its SKILL\.md is not a text\.$/, () => tr('Its SKILL.md is not a text.')],
  [
    /^It has links in it \((.+)\)(?:, which are not followed\.|\. Move it by hand\.)$/,
    (m) => tr('It has links in it ({names}). Move it by hand.', { names: m[1] }),
  ],
  [
    /^Its folder also holds (.+), which does not go along\. Keep it where it is too, or move it by hand\.$/,
    (m) =>
      tr(
        'Its folder also holds {names}, which does not go along. Keep it where it is too, or move it by hand.',
        { names: m[1] },
      ),
  ],
  [
    /^Together these skills are too much to read at once\. Give the link to this skill's own folder\.$/,
    () =>
      tr(
        "Together these skills are too much to read at once. Give the link to this skill's own folder.",
      ),
  ],
  // ── reading a source (source.rs) ──
  [
    /^There is no skill in it: a skill is a folder with a file named SKILL\.md\.$/,
    () => tr('There is no skill in it: a skill is a folder with a file named SKILL.md.'),
  ],
  [
    /^What was read is no longer held here\. Read it again\.$/,
    () => tr('What was read is no longer held here. Read it again.'),
  ],
  [
    /^The file is not a readable zip: (.+)$/,
    (m) => tr('The file is not a readable zip: {error}', { error: m[1] }),
  ],
  [/^The zip holds too many files\.$/, () => tr('The zip holds too many files.')],
  [/^Those are too many files\.$/, () => tr('Those are too many files.')],
  [
    /^(.+): could not be read \((.+)\)\.$/,
    (m) => tr('{path}: could not be read ({error}).', { path: m[1], error: m[2] }),
  ],
  [/^(.+) came damaged\.$/, (m) => tr('{path} came damaged.', { path: m[1] })],
  [
    /^The file could not be read: it is not valid base64\.$/,
    () => tr('{path} came damaged.', { path: 'zip' }),
  ],
  [
    /^That is too long for a skill \((\d+) KB at most\)\.$/,
    (m) => tr('That is too long for a skill ({n} KB at most).', { n: m[1] }),
  ],
  [
    /^Say what the skill is for: Claude reads that to know when to use it\.$/,
    () => tr('Say what the skill is for: Claude reads that to know when to use it.'),
  ],
  [/^Write what Claude should do\.$/, () => tr('Write what Claude should do.')],
  [
    /^Give a GitHub address, such as (\S+), or owner\/repo\.$/,
    (m) => tr('Give a GitHub address, such as {link}, or owner/repo.', { link: m[1] }),
  ],
  [
    /^That page of GitHub is no folder\. Open the skill's folder there and copy its address\.$/,
    () =>
      tr("That page of GitHub is no folder. Open the skill's folder there and copy its address."),
  ],
  [
    /^Only GitHub is read from here\. For another place, download the skill and choose its folder\.$/,
    () =>
      tr(
        'Only GitHub is read from here. For another place, download the skill and choose its folder.',
      ),
  ],
  [
    /^GitHub has no public repository (\S+) with that branch\. For a private one, choose the skill's folder on your computer\.$/,
    (m) =>
      tr(
        "GitHub has no public repository {name} with that branch. For a private one, choose the skill's folder on your computer.",
        { name: m[1] },
      ),
  ],
  [
    /^GitHub could not be read: it answered (.+)\. Try again in a while\.$/,
    (m) =>
      tr('GitHub could not be read: it answered {status}. Try again in a while.', {
        status: m[1],
      }),
  ],
  [
    /^GitHub could not be read: (.+)$/,
    (m) => tr('GitHub could not be read: {error}', { error: m[1] }),
  ],
  [
    /^GitHub's archive could not be read: (.+)$/,
    (m) => tr("GitHub's archive could not be read: {error}", { error: m[1] }),
  ],
  [
    /^This repository is too large to read from here\. Download the skill's folder and choose it instead\.$/,
    () =>
      tr(
        "This repository is too large to read from here. Download the skill's folder and choose it instead.",
      ),
  ],
  // ── its name and its text (skills.rs) ──
  [
    /^A skill's name has lower-case letters, digits and hyphens, at most (\d+)\.$/,
    (m) =>
      tr("A skill's name has lower-case letters, digits and hyphens, at most {n}.", { n: m[1] }),
  ],
  [
    /^A skill's name has single hyphens, within it\.$/,
    () => tr("A skill's name has single hyphens, within it."),
  ],
  [
    /^A SKILL\.md is a text of at most (\d+) KB\.$/,
    (m) => tr('A SKILL.md is a text of at most {n} KB.', { n: m[1] }),
  ],
  [
    /^Could not read this skill: (.+)$/,
    (m) => tr('Could not read this skill: {error}', { error: m[1] }),
  ],
  [/^The skill has no such file any more\.$/, () => tr('The skill has no such file any more.')],
  // ── where it goes (skills.rs) ──
  [/^Choose the project's folder\.$/, () => tr("Choose the project's folder.")],
  [/^There is no such folder on this computer\.$/, () => tr('There is no such folder any more.')],
  [/^There is no such account\.$/, () => tr('There is no such account.')],
  [
    /^There is already a skill named (.+) there\.$/,
    (m) => tr('There is already a skill named {name} there.', { name: m[1] }),
  ],
  [
    /^That folder belongs to Claude Code or Mother Claude\. It is not a project\.$/,
    () => tr('That folder belongs to Claude Code or Mother Claude. It is not a project.'),
  ],
  [
    /^That is your home folder: its skills are the ones for every session\. Choose Everywhere instead\.$/,
    () =>
      tr(
        'That is your home folder: its skills are the ones for every session. Choose Everywhere instead.',
      ),
  ],
  [
    /^The project's \.claude folder is a link to another place\. Add the skill there\.$/,
    () => tr("The project's .claude folder is a link to another place. Add the skill there."),
  ],
  [
    /^Claude Code has no folder for this account yet\. Sign in first\.$/,
    () => tr('Claude Code has no folder for this account yet. Sign in first.'),
  ],
  [
    /^That name is kept for something else\. Choose another one\.$/,
    () => tr('That name is kept for something else. Choose another one.'),
  ],
  [/^It is there already\.$/, () => tr('It is there already.')],
  [
    /^This skill is not there any more\. Reload the page\.$/,
    () => tr('This skill is not there any more. Reload the page.'),
  ],
  [
    /^The skill changed since you opened it\. Look at it again first\.$/,
    () => tr('The skill changed since you opened it. Look at it again first.'),
  ],
  [
    /^This skill is a link to (.+)\. Change it there, or make a copy\.$/,
    (m) =>
      tr('This skill is a link to {folder}. Change it there, or make a copy.', { folder: m[1] }),
  ],
  [/^Nothing was changed: (.+)$/, (m) => tr('Nothing was changed: {error}', { error: m[1] })],
  [
    /^Mother Claude stopped before the change was finished\.$/,
    () => tr('Mother Claude stopped before the change was finished.'),
  ],
  // ── a session's own (live.rs) ──
  [
    /^This session runs outside Mother Claude, where nothing can be added to it alone\. Add the skill to its project, or continue the session here first\.$/,
    () =>
      tr(
        'This session runs outside Mother Claude, where nothing can be added to it alone. Add the skill to its project, or continue the session here first.',
      ),
  ],
  [
    /^This conversation belongs to a client of the HTTP API, which decides what it runs with\.$/,
    () =>
      tr('This conversation belongs to a client of the HTTP API, which decides what it runs with.'),
  ],
  [
    /^This session runs through the Agent SDK, which has no skills of its own\.$/,
    () => tr('This session runs through the Agent SDK, which has no skills of its own.'),
  ],
  // ── undoing (skills.rs, changes.rs) ──
  [
    /^That change can no longer be undone: its copy is gone\.$/,
    () => tr('That change can no longer be undone: its copy is gone.'),
  ],
  [/^That change was already undone\.$/, () => tr('That change was already undone.')],
  [
    /^The skill was changed since\. Remove it or change it back by hand\.$/,
    () => tr('The skill was changed since. Remove it or change it back by hand.'),
  ],
  [
    /^There is another skill with that name there now\.$/,
    () => tr('There is another skill with that name there now.'),
  ],
  [
    /^The session it was in is gone, so this cannot be undone\.$/,
    () => tr('The session it was in is gone, so this cannot be undone.'),
  ],
  [
    /^Where it was is another folder now\.$/,
    () => tr('The folder it was in is another one now, so this cannot be undone.'),
  ],
  [
    /^Where it was cannot be used any more: (.+)$/,
    (m) => tr('Where it was cannot be used any more: {error}', { error: skillText(m[1]) }),
  ],
  [
    /^Not all of it could be undone: (.+)$/,
    (m) => tr('Not all of it could be undone: {error}', { error: m[1] }),
  ],
];

/** One of the server's sentences about skills, in the language shown; any
 * other as it is. (That a session lives on another computer is said as for a
 * move.) */
export function skillText(text: string | undefined): string {
  const t = (text ?? '').trim();
  for (const [re, words] of RULES) {
    const m = re.exec(t);
    if (m) return words([...m]);
  }
  return moveText(t);
}

/** What to say of a failure of one of the skill requests. */
export function skillError(e: unknown): string {
  return skillText(describeError(e).text);
}
