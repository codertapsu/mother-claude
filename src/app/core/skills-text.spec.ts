import { useLanguage } from './i18n/i18n';
import { skillText } from './skills-text';

/** The server's own words (`src-tauri/src/claude/skills*`): each has to be
 * known here, or a Vietnamese screen shows English. */
const SAID = [
  'It has no SKILL.md.',
  'It has 201 files; a skill can have 200.',
  'It has more than 200 files.',
  'It has too many folders in folders.',
  '/x: not a path inside a skill.',
  'a/b: its path is too long.',
  'a/b/c: too many folders in folders.',
  'aux.md: a name Windows cannot keep.',
  'Skill.md: two files with this name, which a Mac or Windows takes for one.',
  'It is larger than 10 MB, the most a skill can have here.',
  'It is a plugin, not only a skill: it could bring hooks and MCP servers. Install it on the Plugins page.',
  'Its SKILL.md is not a text.',
  'It has links in it (a.md, b.md), which are not followed.',
  'It has links in it (a.md). Move it by hand.',
  'Its folder also holds .git, which does not go along. Keep it where it is too, or move it by hand.',
  "Together these skills are too much to read at once. Give the link to this skill's own folder.",
  'There is no skill in it: a skill is a folder with a file named SKILL.md.',
  'What was read is no longer held here. Read it again.',
  'The file is not a readable zip: x',
  'The zip holds too many files.',
  'Those are too many files.',
  'a.md: could not be read (invalid deflate).',
  'a.md came damaged.',
  'The file could not be read: it is not valid base64.',
  'That is too long for a skill (256 KB at most).',
  'Say what the skill is for: Claude reads that to know when to use it.',
  'Write what Claude should do.',
  'Give a GitHub address, such as https://github.com/anthropics/skills, or owner/repo.',
  "That page of GitHub is no folder. Open the skill's folder there and copy its address.",
  'Only GitHub is read from here. For another place, download the skill and choose its folder.',
  "GitHub has no public repository a/b with that branch. For a private one, choose the skill's folder on your computer.",
  'GitHub could not be read: it answered 429 Too Many Requests. Try again in a while.',
  'GitHub could not be read: timed out',
  "GitHub's archive could not be read: x",
  "This repository is too large to read from here. Download the skill's folder and choose it instead.",
  "A skill's name has lower-case letters, digits and hyphens, at most 64.",
  "A skill's name has single hyphens, within it.",
  'A SKILL.md is a text of at most 256 KB.',
  'Could not read this skill: denied',
  'The skill has no such file any more.',
  "Choose the project's folder.",
  'There is no such folder on this computer.',
  'There is no such account.',
  'There is already a skill named pdf there.',
  'Mother Claude stopped before the change was finished.',
  'That folder belongs to Claude Code or Mother Claude. It is not a project.',
  'That is your home folder: its skills are the ones for every session. Choose Everywhere instead.',
  "The project's .claude folder is a link to another place. Add the skill there.",
  'Claude Code has no folder for this account yet. Sign in first.',
  'That name is kept for something else. Choose another one.',
  'It is there already.',
  'This skill is not there any more. Reload the page.',
  'The skill changed since you opened it. Look at it again first.',
  'This skill is a link to /a/b. Change it there, or make a copy.',
  'Nothing was changed: no space left',
  'This session runs outside Mother Claude, where nothing can be added to it alone. Add the skill to its project, or continue the session here first.',
  'This conversation belongs to a client of the HTTP API, which decides what it runs with.',
  'This session runs through the Agent SDK, which has no skills of its own.',
  'This session lives on DESKTOP-PC now: open it there, or bring it back to this computer first.',
  'That change can no longer be undone: its copy is gone.',
  'That change was already undone.',
  'The skill was changed since. Remove it or change it back by hand.',
  'There is another skill with that name there now.',
  'The session it was in is gone, so this cannot be undone.',
  'Where it was is another folder now.',
  'Where it was cannot be used any more: There is no such folder on this computer.',
  'Not all of it could be undone: denied',
];

describe('what the server says about skills', () => {
  afterEach(() => useLanguage('en'));

  it('is shown in the language of the page, names and numbers kept', async () => {
    await useLanguage('vi');
    for (const said of SAID) expect(skillText(said), said).not.toBe(said);
    expect(skillText('It has 201 files; a skill can have 200.')).toMatch(/201.*200/);
    // A sentence within one is put into words too.
    expect(
      skillText('Where it was cannot be used any more: There is no such folder on this computer.'),
    ).toContain(skillText('There is no such folder on this computer.'));
    expect(
      skillText(
        'Its folder also holds .git, node_modules, which does not go along. Keep it where it is too, or move it by hand.',
      ),
    ).toContain('.git, node_modules');
    // Anything else as it came.
    expect(skillText('Something new.')).toBe('Something new.');
    expect(skillText(undefined)).toBe('');
  });
});
