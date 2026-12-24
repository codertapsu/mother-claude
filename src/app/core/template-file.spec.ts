import { TeamTemplate, TemplateEntry, TemplateProposal } from './teams';
import {
  TEMPLATE_FILE_FORMAT,
  TEMPLATE_FILE_VERSION,
  planImport,
  planProposal,
  readTemplateFile,
  templateFileName,
  templateFileText,
} from './template-file';

const shared: TeamTemplate = {
  id: 'shop-delivery',
  name: 'Shop delivery',
  description: 'Three roles and a gate.',
  roles: [
    {
      id: 'lead',
      title: 'Lead',
      lead: true,
      charter: 'You plan the work.',
      model: 'opus',
      autostart: true,
      account: 'work',
    },
    {
      id: 'frontend',
      title: 'Frontend',
      charter: 'You build the pages.\nWith tests.',
      permissionMode: 'bypassPermissions',
      worktree: true,
      paths: ['src/app/**'],
      machine: 'DESKTOP-PC',
    },
    { id: 'scout', title: 'Scout', readOnly: true, machine: 'os:windows', account: '  ' },
  ],
  integration: {
    branch: 'main',
    gate: 'npm test',
    gateRunner: 'auto',
    finish: 'pr',
    target: 'main',
  },
  flow: [{ from: 'scout', to: 'frontend' }],
  layout: { lead: { x: 10, y: 20 } },
  account: 'personal',
};

describe('a template as a file', () => {
  it('exports the template as the editor shows it, in an envelope that says what it is', () => {
    const entry: TemplateEntry = {
      ...shared,
      builtin: true,
      report: { errors: [], warnings: [] },
      revisions: 2,
    };
    const text = templateFileText(entry, new Date('2026-12-10T09:00:00Z'));
    expect(text.endsWith('}\n')).toBe(true);
    const file = JSON.parse(text);
    expect(file.format).toBe(TEMPLATE_FILE_FORMAT);
    expect(file.version).toBe(TEMPLATE_FILE_VERSION);
    expect(file.exportedAt).toBe('2026-12-10T09:00:00.000Z');
    expect(file.template).toEqual(shared);
    expect('builtin' in file.template).toBe(false);
    expect('report' in file.template).toBe(false);
    expect('revisions' in file.template).toBe(false);
    // And reads back as it was.
    expect(readTemplateFile(text).template).toEqual(shared);

    expect(templateFileName(shared)).toBe('shop-delivery.team-template.json');
    expect(templateFileName({ id: '../Mine Too' })).toBe('mine-too.team-template.json');
    expect(templateFileName({ id: '***' })).toBe('template.team-template.json');
  });

  it("reads a template's JSON alone or as the API takes it, and says why a file is none", () => {
    expect(readTemplateFile(JSON.stringify(shared)).template?.id).toBe('shop-delivery');
    expect(readTemplateFile(`\uFEFF${JSON.stringify({ template: shared })}`).template?.id).toBe(
      'shop-delivery',
    );
    expect(readTemplateFile('{"roles":').error).toBe('It is not JSON.');
    expect(readTemplateFile('[1, 2]').error).toBe('A template has an "id" and a list of "roles".');
    expect(readTemplateFile('{"id": "x"}').error).toBe(
      'A template has an "id" and a list of "roles".',
    );
    expect(readTemplateFile('{"format": "something-else", "template": {}}').error).toBe(
      'It is not a team template.',
    );
    const newer = {
      format: TEMPLATE_FILE_FORMAT,
      version: TEMPLATE_FILE_VERSION + 1,
      template: shared,
    };
    expect(readTemplateFile(JSON.stringify(newer)).error).toBe(
      'A newer Mother Claude made it: update this one to import it.',
    );
    const empty = { format: TEMPLATE_FILE_FORMAT, version: 1 };
    expect(readTemplateFile(JSON.stringify(empty)).error).toBe(
      'A template has an "id" and a list of "roles".',
    );
  });

  it('leaves out the computers and accounts, and lists them; keeps everything else', () => {
    const before = JSON.stringify(shared);
    const plan = planImport(shared, [{ id: 'software-delivery', name: 'Software delivery' }]);
    expect(JSON.stringify(shared)).toBe(before);
    const t = plan.template;
    expect(t.roles.map((r) => r.machine)).toEqual([undefined, undefined, undefined]);
    expect(t.roles.every((r) => !('machine' in r) && !('account' in r))).toBe(true);
    expect('account' in t).toBe(false);
    expect(plan.leftOut).toEqual([
      { role: '', title: '', what: 'account', value: 'personal' },
      { role: 'lead', title: 'Lead', what: 'account', value: 'work' },
      { role: 'frontend', title: 'Frontend', what: 'computer', value: 'DESKTOP-PC' },
      { role: 'scout', title: 'Scout', what: 'computer', value: 'os:windows' },
    ]);
    // What it tells each role, how it runs and what it runs stay for the
    // person to read.
    expect(t.roles[1].charter).toBe('You build the pages.\nWith tests.');
    expect(t.roles[1].permissionMode).toBe('bypassPermissions');
    expect(t.roles[0].autostart).toBe(true);
    expect(t.integration).toEqual(shared.integration);
    expect(t.flow).toEqual(shared.flow);
    expect(t.layout).toEqual(shared.layout);
    expect(t.id).toBe('shop-delivery');
    expect(t.name).toBe('Shop delivery');
    expect(plan.idWas).toBeUndefined();
    expect(plan.nameWas).toBeUndefined();
  });

  it('leaves out the computer a check runs on, and says which check', () => {
    const checks = [
      { id: 'windows', title: 'On Windows', cmd: 'npm test', machine: 'os:windows' },
      { id: 'lint', cmd: 'npm run lint', machine: 'DESKTOP-PC' },
      { id: 'here', cmd: 'npm test' },
    ];
    const plan = planImport({ ...shared, integration: { ...shared.integration, checks } }, []);
    expect(plan.leftOut.filter((l) => l.check)).toEqual([
      { role: '', title: '', check: 'On Windows', what: 'computer', value: 'os:windows' },
      { role: '', title: '', check: 'lint', what: 'computer', value: 'DESKTOP-PC' },
    ]);
    const kept = plan.template.integration?.checks as object[];
    expect(kept.some((c) => 'machine' in c)).toBe(false);
    expect(kept.length).toBe(3);
    // What any computer must have names none of theirs: it stays.
    const open = [{ id: 'image', cmd: 'docker build .', machine: 'has:docker' }];
    const roles = [shared.roles[0], { ...shared.roles[1], machine: 'any' }];
    const other = { ...shared, roles, integration: { ...shared.integration, checks: open } };
    const stays = planImport(other, []);
    expect(stays.leftOut.filter((l) => l.what === 'computer')).toEqual([]);
    expect(stays.template.roles[1].machine).toBe('any');
    expect(stays.template.integration?.checks).toEqual(open);
    // A proposal's, as the server lists it.
    const p = planProposal(
      {
        id: 'tp_0123456789ab',
        why: 'Both systems.',
        at: 1,
        template: plan.template,
        leftOut: [{ check: 'windows', what: 'computer', value: 'os:windows' }],
      } as TemplateProposal,
      [],
    );
    expect(p.leftOut).toEqual([
      { role: '', title: '', check: 'On Windows', what: 'computer', value: 'os:windows' },
    ]);
  });

  it('gives a taken id and name the next free one', () => {
    const taken = [
      { id: 'shop-delivery', name: 'Shop Delivery' },
      { id: 'shop-delivery-2', name: 'Shop delivery (2)' },
    ];
    const plan = planImport(shared, taken);
    expect(plan.template.id).toBe('shop-delivery-3');
    expect(plan.template.name).toBe('Shop delivery (3)');
    expect(plan.idWas).toBe('shop-delivery');
    expect(plan.nameWas).toBe('Shop delivery');

    const long = { ...shared, id: `${'a'.repeat(63)}-`, name: 'n'.repeat(80) };
    const cut = planImport(long, [{ id: long.id, name: long.name }]);
    expect(cut.template.id).toBe(`${'a'.repeat(62)}-2`);
    expect(cut.template.name).toBe(`${'n'.repeat(76)} (2)`);
  });
});
