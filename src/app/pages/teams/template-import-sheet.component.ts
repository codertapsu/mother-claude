import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  DANGEROUS_MODES,
  byChatGpt,
  prefersChatGpt,
  GATE_CHECK,
  HOME_FOLDER,
  RoleDef,
  TeamTemplate,
  TemplateIssue,
  checkCommands,
  checksOf,
} from '../../core/teams';
import { TeamSlot } from '../../core/team-links';
import { TemplateRoutine } from '../../core/routines';
import { repeatText } from '../../core/schedules';
import { LeftOut, TemplateImport } from '../../core/template-file';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { effortLabel, modeLabel } from '../../shared/util';
import { sharedOf, teamsOf } from './template-teams';
import { toolsOf } from './template-tools';

/**
 * A template read from a file, shown whole before it becomes one of the
 * user's (docs/TEAMS.md "A template to and from a file"): what it tells
 * each role — its charter, every word — where each works, what it may
 * change, what it runs on and with which permissions, which roles start
 * with the team, the gate and who runs it, what the lead does with a
 * goal's work, and the teams it names; what the import left out (computers, accounts) and the
 * server's check, whose errors keep it out. *Import* saves it (`POST
 * /api/team-templates`); nothing starts.
 */
@Component({
  selector: 'mc-template-import-sheet',
  imports: [SheetComponent, TimeAgoComponent, TPipe],
  template: `
    <mc-sheet
      [open]="open()"
      [title]="plan()?.proposal ? ('A proposed template' | t) : ('Import a template' | t)"
      size="wide"
      (closed)="closed.emit()"
    >
      @if (plan(); as p) {
        <div class="stack">
          @if (p.proposal; as pr) {
            <p class="lede small">
              {{
                'A session proposed this template. Read what it tells each role and what it runs before you save it: saving makes it one of your templates, and nothing starts until you start a team from it.'
                  | t
              }}
            </p>
            <div class="notice info small proposed" role="note">
              <div>
                <strong>{{ proposedBy(pr) }}</strong> · <mc-time [ms]="pr.at" />
              </div>
              <p class="text">{{ 'Why: {why}' | t: { why: pr.why } }}</p>
            </div>
          } @else {
            <p class="lede small">
              {{
                'Read what it tells each role and what it runs before you import it. Importing makes it one of your templates: nothing starts until you start a team from it.'
                  | t
              }}
            </p>
          }
          <div class="row head">
            <strong class="name">{{ p.template.name }}</strong>
            <span class="mono small muted">{{ p.template.id }}</span>
          </div>
          @if (p.template.description) {
            <p class="text small">{{ p.template.description }}</p>
          }
          @if (p.nameWas || p.idWas) {
            <ul class="facts small renamed">
              @if (p.nameWas) {
                <li>
                  {{
                    'You have a template called "{name}" already: this one comes in as "{as}".'
                      | t: { name: p.nameWas, as: p.template.name }
                  }}
                </li>
              }
              @if (p.idWas) {
                <li>
                  {{
                    'The id {id} is taken here: this one comes in as {as}.'
                      | t: { id: p.idWas, as: p.template.id }
                  }}
                </li>
              }
            </ul>
          }
          @if (p.leftOut.length) {
            <div class="notice warn small left-out" role="note">
              <strong>{{
                p.proposal ? ('Left out of the proposal' | t) : ('Left out of the import' | t)
              }}</strong>
              <ul>
                @for (l of p.leftOut; track $index) {
                  <li>{{ leftOutLine(l) }}</li>
                }
              </ul>
              <p>
                @if (p.proposal) {
                  {{
                    'A session does not choose a computer or an account for your team. Choose a role’s computer in the editor, and its account when you start a team.'
                      | t
                  }}
                } @else {
                  {{
                    'Computers and accounts name the pairings and sign-ins of whoever made the file. Choose a role’s computer in the editor, and its account when you start a team.'
                      | t
                  }}
                }
              </p>
            </div>
          }
          @if (checking()) {
            <p class="muted small" role="status">{{ 'Checking…' | t }}</p>
          } @else if (errors().length) {
            <div class="notice error small problems" role="alert">
              <strong>{{ 'It cannot be imported as it is:' | t }}</strong>
              <ul>
                @for (e of errors(); track $index) {
                  <li>{{ issueLine(e) }}</li>
                }
              </ul>
            </div>
          }
          @if (warnings().length) {
            <ul class="facts small warnings">
              @for (w of warnings(); track $index) {
                <li>{{ issueLine(w) }}</li>
              }
            </ul>
          }

          <section class="runs">
            <h4 class="field-label">{{ 'What it runs' | t }}</h4>
            @if (gate(); as g) {
              <pre class="cmd"><code>{{ g }}</code></pre>
              <p class="small gate-line">{{ gateLine() }}</p>
            } @else if (!checkCmds().length) {
              <p class="small muted gate-line">
                {{ 'No gate: the lead checks the work its own way.' | t }}
              </p>
            }
            @for (c of checkCmds(); track $index) {
              <div class="check-line">
                <span class="small">{{ c.name }}</span>
                <pre class="cmd"><code>{{ c.cmd }}</code></pre>
              </div>
            }
            @if (checkCmds().length && !gate()) {
              <p class="small gate-line">{{ gateLine() }}</p>
            }
            @if (finishLine(); as f) {
              <p class="small finish-line">{{ f }}</p>
            }
          </section>

          @if (routines().length) {
            <section class="routines">
              <h4 class="field-label">{{ 'Routines it offers' | t }}</h4>
              <p class="small muted">
                {{
                  'A team that starts from it keeps only the ones its starter picks: none files a task before then.'
                    | t
                }}
              </p>
              @for (r of routines(); track $index) {
                <article class="routine" [attr.data-routine]="$index">
                  <div class="small">
                    <strong>{{ r.task.title }}</strong> · {{ repeatWords(r) }}
                    @if (r.task.role) {
                      · {{ routineRole(r.task.role) }}
                    }
                  </div>
                  @if (r.task.goal) {
                    <p class="small text">{{ r.task.goal }}</p>
                  }
                </article>
              }
            </section>
          }

          <section>
            <h4 class="field-label">
              {{ roles().length === 1 ? ('1 role' | t) : ('{n} roles' | t: { n: roles().length }) }}
            </h4>
            @for (r of roles(); track $index) {
              <article class="role" [attr.data-role]="r.id">
                <div class="row role-head">
                  <strong>{{ roleTitle(r) }}</strong>
                  <span class="mono small muted">{{ r.id }}</span>
                  @if (r.kind) {
                    <span class="badge">{{ 'kind {kind}' | t: { kind: r.kind } }}</span>
                  }
                  @if (unprompted(r)) {
                    <span class="badge danger">{{ 'no permission prompts' | t }}</span>
                  }
                </div>
                <ul class="facts small">
                  <li>{{ whereLine(r) }}</li>
                  <li>{{ changesLine(r) }}</li>
                  <li>{{ runsLine(r) }}</li>
                  @if (r.autostart) {
                    <li>{{ 'It starts with the team.' | t }}</li>
                  }
                  @if (r.tools?.length) {
                    <li>{{ 'Its tools: {tools}.' | t: { tools: r.tools!.join(', ') } }}</li>
                  }
                </ul>
                @if (r.charter) {
                  <pre class="charter small">{{ r.charter }}</pre>
                } @else {
                  <p class="muted small">
                    {{
                      'No charter of its own: Mother Claude tells it its role and its tasks.' | t
                    }}
                  </p>
                }
              </article>
            }
          </section>

          @if (tools().length) {
            <section class="tools">
              <h4 class="field-label">{{ 'Tools of other apps it uses' | t }}</h4>
              <p class="small muted">
                {{
                  'Saving it allows none of them: whoever starts a team says which run without asking.'
                    | t
                }}
              </p>
              <ul class="facts small">
                @for (o of tools(); track $index) {
                  <li>
                    <span class="mono">{{ o.tool }}</span> · {{ o.description }}
                  </li>
                }
              </ul>
            </section>
          }

          @if (teams().length) {
            <section class="teams">
              <h4 class="field-label">{{ 'Teams that work for it' | t }}</h4>
              <p class="small muted">
                {{
                  'Its lead gives each of them a part of the work. None starts with it: you start each one yourself.'
                    | t
                }}
              </p>
              @for (s of teams(); track $index) {
                <article class="role team" [attr.data-team-slot]="$index">
                  <div class="row role-head">
                    <strong>{{ s.title || s.id }}</strong>
                    <span class="mono small muted">{{ s.id }}</span>
                  </div>
                  @if (s.description) {
                    <p class="small text">{{ s.description }}</p>
                  }
                  <ul class="facts small">
                    <li>{{ 'It starts from the template {name}.' | t: { name: s.template } }}</li>
                    <li>{{ teamWhere(s) }}</li>
                    @if (teamOwns(s); as files) {
                      <li>{{ 'It would own {files}.' | t: { files } }}</li>
                    }
                  </ul>
                </article>
              }
            </section>
          }

          @if (shared(); as files) {
            <p class="small wrap shared">
              {{ 'Files its teams share: {files}.' | t: { files } }}
            </p>
          }

          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="row">
            <span class="spacer"></span>
            <button class="btn" type="button" [disabled]="busy()" (click)="closed.emit()">
              {{ 'Cancel' | t }}
            </button>
            <button
              class="btn primary"
              type="button"
              name="import"
              [disabled]="busy() || checking() || errors().length > 0"
              (click)="save()"
            >
              @if (p.proposal) {
                {{ busy() ? ('Saving…' | t) : ('Save' | t) }}
              } @else {
                {{ busy() ? ('Importing…' | t) : ('Import' | t) }}
              }
            </button>
          </div>
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .lede {
        margin: 0;
        color: var(--muted);
      }
      .head,
      .role-head {
        gap: 0.5rem;
        flex-wrap: wrap;
      }
      .name {
        overflow-wrap: anywhere;
      }
      h4 {
        margin: 0 0 0.3rem;
      }
      .text {
        margin: 0;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .wrap {
        margin: 0;
        overflow-wrap: anywhere;
      }
      .facts {
        margin: 0;
        padding-left: 1.1rem;
        display: grid;
        gap: 0.15rem;
        color: var(--muted);
      }
      .notice ul {
        margin: 0.3rem 0;
        padding-left: 1.1rem;
      }
      .notice p {
        margin: 0;
      }
      .runs p {
        margin: 0.3rem 0 0;
      }
      .cmd,
      .charter {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        background: var(--panel-2, var(--panel));
        padding: 0.5rem;
        border-radius: 0.4rem;
        margin: 0;
      }
      .charter {
        max-height: 16rem;
        overflow: auto;
        margin-top: 0.4rem;
      }
      .role {
        border-top: 1px solid var(--border);
        padding: 0.6rem 0;
        display: grid;
        gap: 0.3rem;
      }
      .role:last-child {
        padding-bottom: 0;
      }
    `,
  ],
})
export class TemplateImportSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  /** The file's template, ready to import (`planImport`). */
  readonly plan = input<TemplateImport | null>(null);
  readonly closed = output<void>();
  /** Imported: the template as saved. */
  readonly imported = output<TeamTemplate>();

  protected readonly checking = signal(false);
  protected readonly errors = signal<TemplateIssue[]>([]);
  protected readonly warnings = signal<TemplateIssue[]>([]);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** Answers to an earlier plan are not this one's. */
  private checks = 0;

  protected readonly roles = computed<RoleDef[]>(() => this.plan()?.template.roles ?? []);
  protected readonly routines = computed<TemplateRoutine[]>(() =>
    Array.isArray(this.plan()?.template.routines) ? this.plan()!.template.routines! : [],
  );
  /** The teams it names to work for its own. */
  protected readonly teams = computed<TeamSlot[]>(() => {
    const p = this.plan();
    return p ? teamsOf(p.template) : [];
  });
  protected readonly shared = computed(() => {
    const p = this.plan();
    return p ? sharedOf(p.template).join(', ') : '';
  });
  /** The tools of other apps its roles would use. */
  protected readonly tools = computed(() => {
    const p = this.plan();
    return p ? toolsOf(p.template) : [];
  });
  protected readonly gate = computed(() => this.plan()?.template.integration?.gate?.trim() ?? '');
  /** Every check besides the gate, with what it is for: shown whole, as
   * the gate is (one without a command runs nothing). */
  protected readonly checkCmds = computed(() => {
    const i = this.plan()?.template.integration;
    const written = checksOf(i);
    return checkCommands(i)
      .filter((c) => c.id !== GATE_CHECK)
      .map((c) => {
        const w = written.find((x) => x.id === c.id);
        const name = c.title || c.id;
        return {
          name: w?.whole ? tr('{check}, on a goal’s whole change', { check: name }) : name,
          cmd: c.cmd,
        };
      });
  });

  constructor() {
    effect(() => {
      const p = this.plan();
      untracked(() => void this.check(p));
    });
  }

  /** The server's check of what would be saved. */
  private async check(p: TemplateImport | null): Promise<void> {
    const n = ++this.checks;
    this.errors.set([]);
    this.warnings.set([]);
    this.error.set('');
    if (!p) return;
    this.checking.set(true);
    try {
      const r = await this.api.validateTeamTemplate(p.template);
      if (n !== this.checks) return;
      this.errors.set(r.errors ?? []);
      this.warnings.set(r.warnings ?? []);
    } catch (e) {
      if (n !== this.checks) return;
      this.error.set(tr('Could not check it: {error}', { error: describeError(e).text }));
    } finally {
      if (n === this.checks) this.checking.set(false);
    }
  }

  protected async save(): Promise<void> {
    const p = this.plan();
    if (!p || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      this.imported.emit(await this.api.createTeamTemplate(p.template, p.proposal?.id));
    } catch (e) {
      this.error.set(tr('Could not import it: {error}', { error: describeError(e).text }));
    } finally {
      this.busy.set(false);
    }
  }

  protected repeatWords(r: TemplateRoutine): string {
    return r.repeat ? repeatText(r.repeat) : '';
  }

  /** The title of the role a routine files for, by its id. */
  protected routineRole(id: string): string {
    return this.roles().find((r) => r.id === id)?.title || id;
  }

  protected proposedBy(p: NonNullable<TemplateImport['proposal']>): string {
    if (!p.sessionName) return tr('Proposed by a session');
    return p.projectName
      ? tr('Proposed by {session} in {project}', { session: p.sessionName, project: p.projectName })
      : tr('Proposed by {session}', { session: p.sessionName });
  }

  protected issueLine(i: TemplateIssue): string {
    return i.path ? `${i.path}: ${i.message}` : i.message;
  }

  protected leftOutLine(l: LeftOut): string {
    if (l.check) {
      return tr(
        'The check {check} ran on {computer}: it runs on the team’s computer unless you choose another.',
        { check: l.check, computer: l.value },
      );
    }
    if (!l.role) return tr('The template named the account {account}.', { account: l.value });
    return l.what === 'computer'
      ? tr('{role} ran on {computer}: it runs on the team’s computer unless you choose another.', {
          role: l.title,
          computer: l.value,
        })
      : tr(
          '{role} named the account {account}: it runs under the team’s account unless you choose another.',
          {
            role: l.title,
            account: l.value,
          },
        );
  }

  protected roleTitle(r: RoleDef): string {
    const title = r.title || r.id;
    return r.lead ? tr('{role} (lead)', { role: title }) : title;
  }

  protected unprompted(r: RoleDef): boolean {
    return DANGEROUS_MODES.includes(r.permissionMode ?? 'default');
  }

  /** A folder of the template by its title. */
  private folderTitle(id: string | undefined): string {
    if (!id || id === HOME_FOLDER) return tr('the home folder');
    return this.plan()?.template.folders?.find((f) => f.id === id)?.title || id;
  }

  protected whereLine(r: RoleDef): string {
    const folder = this.folderTitle(r.lead ? undefined : r.folder);
    return r.worktree
      ? tr('It works in {folder}, in a worktree of its own.', { folder })
      : tr('It works in {folder}.', { folder });
  }

  protected changesLine(r: RoleDef): string {
    if (r.readOnly) return tr('It reads and reports: it changes no file.');
    const paths = (r.paths ?? []).filter((p) => p.trim());
    return paths.length
      ? tr('It may change {paths}.', { paths: paths.join(', ') })
      : tr('It may change any file there.');
  }

  protected teamWhere(s: TeamSlot): string {
    return s.mount
      ? tr('It has a repository of its own, which belongs at {folder} in the whole.', {
          folder: s.mount,
        })
      : tr('It works in a copy of the project.');
  }

  protected teamOwns(s: TeamSlot): string {
    return Array.isArray(s.owns) ? s.owns.join(', ') : '';
  }

  protected runsLine(r: RoleDef): string {
    const effort = effortLabel(r.effort);
    if (byChatGpt(r)) {
      const model = [r.model, r.model ? effort : ''].filter(Boolean).join(' · ');
      return model
        ? tr('ChatGPT runs it, on {model}: it changes only its own files.', { model })
        : tr('ChatGPT runs it: it changes only its own files.');
    }
    const own = [r.model, r.model ? effort : ''].filter(Boolean).join(' · ');
    const model = own || tr('the one your model rules choose');
    const mode = modeLabel(r.permissionMode);
    return prefersChatGpt(r)
      ? tr(
          'ChatGPT runs it where one of your computers has it, else Claude. Its default model: {model}; permissions: {mode}.',
          { model, mode },
        )
      : tr('Its default model: {model}; permissions: {mode}.', { model, mode });
  }

  protected readonly gateLine = computed(() => {
    const auto = this.plan()?.template.integration?.gateRunner === 'auto';
    if (this.checkCmds().length) {
      return auto
        ? tr(
            'Mother Claude runs these on the work its roles finish, with nobody asked: starting a team from it asks you to confirm every command first.',
          )
        : tr('The lead runs these to check the work before it merges.');
    }
    return auto
      ? tr(
          'Mother Claude runs it in each worker’s worktree after every task it finishes, with nobody asked: starting a team from it asks you to confirm the command first.',
        )
      : tr('The lead runs it to check the work before it merges.');
  });

  protected readonly finishLine = computed(() => {
    const i = this.plan()?.template.integration;
    const target = i?.target?.trim() ?? '';
    if (i?.finish === 'merge') {
      return tr('Once a goal is approved, the lead merges its work into {branch}.', {
        branch: target,
      });
    }
    if (i?.finish === 'pr') {
      return tr(
        'Once a goal is approved, the lead pushes its work and opens a pull request against {branch}.',
        { branch: target },
      );
    }
    if (i?.finish === 'handOver') {
      return tr('Mother Claude hands it to the team it is for, which reviews and merges it.');
    }
    return '';
  });
}
