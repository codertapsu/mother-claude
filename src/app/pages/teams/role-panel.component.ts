import { ChangeDetectionStrategy, Component, computed, inject, linkedSignal } from '@angular/core';

import { AccountsService } from '../../core/accounts.service';
import { choiceLabel, taskClassLabel, validModel } from '../../core/capacity';
import { effortsFor } from '../../core/chatgpt';
import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { needsOf, openChoices } from '../../core/computers';
import { DefaultsService } from '../../core/defaults.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { chatGptModelProblem, claudeEfforts, claudeModelProblem } from '../../core/model-options';
import { ResourcesService } from '../../core/resources.service';
import {
  DANGEROUS_MODES,
  HANDOFF_NOTE_MAX,
  HOME_FOLDER,
  ROLE_ID_MAX,
  ROLE_MODES,
  RoleDef,
  TASK_CLASSES,
  byChatGpt,
  lines,
  OSES,
  machineWords,
} from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { ModelSelectComponent } from '../../shared/model-select.component';
import { PERMISSION_MODES, effortLabel, modeLabel } from '../../shared/util';
import { TemplateEditor } from './template-editor';
import {
  canRemove,
  connect,
  drawnFlow,
  flowOf,
  folderTitleOf,
  foldersOf,
  choiceOf,
  roleIdProblem,
  roleOf,
  rolesOf,
  setHandoffNote,
  setRoleFolder,
  titleOf,
  updateRole,
} from './template-graph';

const str = (v: unknown) => (typeof v === 'string' ? v : '');
const strs = (v: unknown) =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
const same = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((x, i) => x === b[i]);
const value = (e: Event) => (e.target as HTMLInputElement).value;
const checked = (e: Event) => (e.target as HTMLInputElement).checked;

/**
 * The selected role in the template sheet's panel: everything a role has —
 * title, id (renaming it renames its handoffs, who merges and its place),
 * charter, who runs it (Claude or ChatGPT, which has neither a permission
 * mode nor a worktree nor a budget), model, effort, permission mode, where
 * its finished work goes next
 * (the non-drag way to draw handoffs, with their notes), files, task classes,
 * budget, autostart and the computer it runs on — with Make lead, Duplicate
 * and Delete.
 */
@Component({
  selector: 'mc-role-panel',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, ModelSelectComponent, TPipe],
  template: `
    @if (role(); as r) {
      <div class="head">
        <h3 class="name">{{ title() }}</h3>
        @if (r.lead === true) {
          <span class="badge accent">{{ 'lead' | t }}</span>
        }
      </div>
      @if (ed.editable()) {
        <div class="row acts">
          @if (r.lead !== true && !ed.running()) {
            <button
              class="btn small"
              type="button"
              [title]="'The lead plans the work and gives each role its tasks.' | t"
              (click)="ed.makeLead(r.id)"
            >
              {{ 'Make lead' | t }}
            </button>
          }
          <button
            class="btn small"
            type="button"
            [disabled]="ed.full()"
            (click)="ed.duplicateRole(r.id)"
          >
            <mc-icon name="copy" [size]="13" /> {{ 'Duplicate' | t }}
          </button>
          <button
            class="btn small danger"
            type="button"
            [disabled]="!removable()"
            [title]="removable() ? '' : ('Make another role the lead first.' | t)"
            (click)="ed.deleteRole(r.id)"
          >
            <mc-icon name="trash" [size]="13" /> {{ 'Delete' | t }}
          </button>
        </div>
      }
      @for (i of issues(); track $index) {
        <p
          class="notice small"
          [class.error]="i.level === 'error'"
          [class.warn]="i.level !== 'error'"
        >
          {{ i.message }}
        </p>
      }

      <section class="group">
        <label class="field">
          <span class="lbl">{{ 'Title' | t }}</span>
          <input
            name="role-title"
            maxlength="60"
            [value]="str(r.title)"
            [readOnly]="!ed.editable()"
            (input)="update({ title: value($event) })"
          />
        </label>
        <label class="field">
          <span class="lbl">{{ 'Id' | t }}</span>
          <input
            class="mono"
            name="role-id"
            spellcheck="false"
            autocapitalize="off"
            [attr.maxlength]="idMax"
            [value]="idDraft()"
            [readOnly]="!ed.editable() || idFixed()"
            [attr.aria-invalid]="!!idProblem()"
            (input)="typeId(value($event))"
            (change)="commitId(value($event))"
          />
          @if (idProblem()) {
            <span class="problem" role="alert">{{ idProblem() }}</span>
          } @else if (idFixed()) {
            <span class="field-hint">{{
              'A running team’s role keeps its id: its sessions, worktree and tasks go by it.' | t
            }}</span>
          } @else {
            <span class="field-hint">{{
              'It names the role’s session and worktree; renaming it keeps its arrows.' | t
            }}</span>
          }
        </label>
        @if (r.lead !== true) {
          <label class="field">
            <span class="lbl">{{ 'Kind' | t }}</span>
            <input
              class="mono"
              name="role-kind"
              spellcheck="false"
              autocapitalize="off"
              [attr.maxlength]="idMax"
              [placeholder]="'none' | t"
              [value]="str(r.kind)"
              [readOnly]="!ed.editable()"
              (input)="update({ kind: value($event).trim() || undefined })"
            />
            <span class="field-hint">{{
              'Roles of one kind share the tasks written for the kind: the first that takes one keeps it. Give each its own worktree.'
                | t
            }}</span>
          </label>
        }
        <label class="field">
          <span class="lbl">{{ 'Description' | t }}</span>
          <input
            name="role-description"
            maxlength="300"
            [placeholder]="'One line: what it is for' | t"
            [value]="str(r.description)"
            [readOnly]="!ed.editable()"
            (input)="update({ description: value($event) || undefined })"
          />
        </label>
        <label class="field">
          <span class="lbl">{{ 'Charter' | t }}</span>
          <textarea
            name="role-charter"
            rows="5"
            [placeholder]="'Its standing instructions: what it does, and how.' | t"
            [value]="str(r.charter)"
            [readOnly]="!ed.editable()"
            (input)="update({ charter: value($event) || undefined })"
          ></textarea>
        </label>
      </section>

      <section class="group">
        <h4 class="sect">{{ 'Its finished work goes next to' | t }}</h4>
        @for (o of next(); track o.id) {
          <div class="next">
            <label class="check">
              <input
                type="checkbox"
                [name]="'next-' + o.id"
                [checked]="o.on"
                [disabled]="!ed.editable()"
                (change)="toggleNext(o.id, checked($event))"
              />
              <span>{{ o.title }}</span>
            </label>
            @if (o.on) {
              <input
                class="note"
                [name]="'note-' + o.id"
                [attr.maxlength]="noteMax"
                [value]="o.note"
                [readOnly]="!ed.editable()"
                [placeholder]="'What passes along (optional)' | t"
                [attr.aria-label]="'What passes along to {role}' | t: { role: o.title }"
                (input)="setNote(o.id, value($event))"
              />
            }
          </div>
        } @empty {
          <p class="muted small">{{ 'Add another role to hand work on to it.' | t }}</p>
        }
        @if (sources()) {
          <span class="field-hint">{{
            'It gets finished work from {roles}.' | t: { roles: sources() }
          }}</span>
        }
        <span class="field-hint">{{
          'The lead is told this order and writes the next role’s task.' | t
        }}</span>
      </section>

      <section class="group">
        <h4 class="sect">{{ 'Model' | t }}</h4>
        @if (r.lead !== true) {
          <label class="field">
            <span class="lbl">{{ 'Run by' | t }}</span>
            <select
              name="role-runner"
              [disabled]="!ed.editable()"
              (change)="give($any($event.target).value)"
            >
              <option value="claude" [selected]="runner() === 'claude'">Claude</option>
              <option value="chatgpt" [selected]="runner() === 'chatgpt'">ChatGPT</option>
              @if (!ed.starting()) {
                <option value="either" [selected]="runner() === 'either'">
                  {{ 'ChatGPT where a computer has it, else Claude' | t }}
                </option>
              }
            </select>
            <span class="field-hint">{{ runnerHint() }}</span>
          </label>
          @if (runner() !== 'claude') {
            <label class="field">
              <span class="lbl">{{ 'When ChatGPT’s plan is used up' | t }}</span>
              <select
                name="role-awaits"
                [disabled]="!ed.editable()"
                (change)="update({ awaitsChatgpt: value($event) === 'wait' || undefined })"
              >
                <option value="claude" [selected]="!r.awaitsChatgpt">
                  {{ 'Claude has it until there is room again' | t }}
                </option>
                <option value="wait" [selected]="!!r.awaitsChatgpt">
                  {{ 'It waits for ChatGPT' | t }}
                </option>
              </select>
            </label>
          }
        }
        <label class="field">
          <span class="lbl">{{ 'Model' | t }}</span>
          <mc-model-select
            name="role-model"
            [assistant]="chatgpt() ? 'chatgpt' : 'claude'"
            [value]="shownModel()"
            [none]="noModel()"
            [account]="modelAccount()"
            [chatGpt]="codex()"
            [disabled]="!ed.editable()"
            (picked)="pickModel($event)"
          />
        </label>
        @if (modelProblem()) {
          <span class="problem">{{ modelProblem() }}</span>
        }
        <label class="field">
          <span class="lbl">{{ 'Effort' | t }}</span>
          <select
            name="role-effort"
            [disabled]="!ed.editable()"
            (change)="ed.choose(id(), 'effort', value($event))"
          >
            <option value="" [selected]="!shownEffort()">{{ noEffort() }}</option>
            @for (e of efforts(); track e) {
              <option [value]="e" [selected]="shownEffort() === e">{{ effortName(e) }}</option>
            }
            @if (shownEffort() && !known(efforts(), shownEffort())) {
              <option [value]="shownEffort()" selected>{{ shownEffort() }}</option>
            }
          </select>
          @if (!chatgpt()) {
            <span class="field-hint" data-role="rules">{{ rulesHint() }}</span>
          }
        </label>
        @if (!chatgpt()) {
          <label class="field">
            <span class="lbl">{{ 'Permission mode' | t }}</span>
            <select
              name="role-mode"
              [disabled]="!ed.editable()"
              (change)="update({ permissionMode: value($event) })"
            >
              @for (m of modes; track m) {
                <option [value]="m" [selected]="mode() === m">{{ modeName(m) }}</option>
              }
              @if (!known(modes, mode())) {
                <option [value]="mode()" selected>{{ mode() }}</option>
              }
            </select>
            <span class="field-hint">{{ modeHint() }}</span>
          </label>
        }
        @if (dangerous()) {
          <p class="notice warn small">
            {{
              'It runs without permission prompts: only your {computer}, or a device allowed dangerous actions, can start this team.'
                | t: { computer: computer() }
            }}
          </p>
        }
      </section>

      <section class="group">
        <h4 class="sect">{{ 'Files' | t }}</h4>
        @if (folders().length) {
          @if (r.lead !== true) {
            <label class="field">
              <span class="lbl">{{ 'Works in' | t }}</span>
              <select
                name="role-folder"
                [disabled]="!ed.editable()"
                (change)="setFolder(value($event))"
              >
                <option value="" [selected]="!folder()">
                  {{ 'The home folder (the project)' | t }}
                </option>
                @for (f of folders(); track f.id) {
                  <option [value]="f.id" [selected]="folder() === f.id">
                    {{ folderTitle(f.id) }}
                  </option>
                }
                @if (unknownFolder()) {
                  <option [value]="folder()" selected>{{ folder() }}</option>
                }
              </select>
              <span class="field-hint">{{
                'Its session, its worktree and the files it may change are that folder’s.' | t
              }}</span>
            </label>
          } @else {
            <span class="field-hint">{{ 'The lead works in the home folder.' | t }}</span>
          }
          @if (!chatgpt()) {
            <fieldset class="classes">
              <legend class="lbl">{{ 'It also uses' | t }}</legend>
              @for (o of uses(); track o.id) {
                <label class="chip">
                  <input
                    type="checkbox"
                    [name]="'uses-' + o.id"
                    [checked]="o.on"
                    [disabled]="!ed.editable()"
                    (change)="toggleUse(o.id, checked($event))"
                  />
                  <span>{{ o.title }}</span>
                </label>
              }
            </fieldset>
            <span class="field-hint">{{
              'The team’s other folders it may read and change as well, when they are on the computer it runs on (--add-dir).'
                | t
            }}</span>
          }
        }
        @if (!chatgpt()) {
          <label class="check">
            <input
              type="checkbox"
              name="role-worktree"
              [checked]="r.worktree === true"
              [disabled]="!ed.editable()"
              (change)="update({ worktree: checked($event) || undefined })"
            />
            <span>{{ 'Works in a worktree of its own' | t }}</span>
          </label>
          <span class="field-hint">{{
            'Its edits never get in the other roles’ way; the lead merges its branch. The project must be a git repository.'
              | t
          }}</span>
        }
        <label class="check">
          <input
            type="checkbox"
            name="role-read-only"
            [checked]="r.readOnly === true"
            [disabled]="!ed.editable()"
            (change)="update({ readOnly: checked($event) || undefined })"
          />
          <span>{{ 'Read-only' | t }}</span>
        </label>
        <span class="field-hint">{{ 'It changes no files: for scouts and reviewers.' | t }}</span>
        <label class="field">
          <span class="lbl">{{ 'Files it may change (one per line)' | t }}</span>
          <textarea
            class="mono"
            name="role-paths"
            rows="3"
            spellcheck="false"
            placeholder="src/app/**"
            [value]="pathsText()"
            [readOnly]="!ed.editable()"
            (input)="setPaths(value($event))"
          ></textarea>
          <span class="field-hint">{{
            folders().length
              ? ('Globs relative to the folder it works in, like src/app/** or *.md. Empty: any file.'
                | t)
              : ('Globs relative to the project, like src/app/** or *.md. Empty: any file.' | t)
          }}</span>
        </label>
        @if (!chatgpt()) {
          <label class="field">
            <span class="lbl">{{ 'Other folders it may use (one per line)' | t }}</span>
            <textarea
              class="mono"
              name="role-add-dirs"
              rows="2"
              spellcheck="false"
              [value]="dirsText()"
              [readOnly]="!ed.editable()"
              (input)="setDirs(value($event))"
            ></textarea>
            <span class="field-hint">{{
              folders().length
                ? ('Folders relative to the folder it works in (--add-dir).' | t)
                : ('Folders relative to the project (--add-dir).' | t)
            }}</span>
          </label>
        }
      </section>

      <details class="group more">
        <summary class="sect">{{ 'More' | t }}</summary>
        <label class="check">
          <input
            type="checkbox"
            name="role-autostart"
            [checked]="r.autostart === true"
            [disabled]="!ed.editable()"
            (change)="update({ autostart: checked($event) || undefined })"
          />
          <span>{{ 'Start with the team' | t }}</span>
        </label>
        <span class="field-hint">{{ 'Otherwise it starts when it has work.' | t }}</span>
        @if (!chatgpt()) {
          <label class="field">
            <span class="lbl">{{ 'Budget per session (USD)' | t }}</span>
            <input
              type="number"
              name="role-budget"
              min="0"
              max="1000"
              step="0.5"
              [value]="r.budgetUsd ?? ''"
              [readOnly]="!ed.editable()"
              (input)="setBudget($event)"
            />
            <span class="field-hint">{{ 'Only for accounts that pay per token.' | t }}</span>
          </label>
        }
        <fieldset class="classes">
          <legend class="lbl">{{ 'Tasks it usually takes' | t }}</legend>
          @for (c of classes; track c) {
            <label class="chip">
              <input
                type="checkbox"
                [checked]="hasClass(c)"
                [disabled]="!ed.editable()"
                (change)="toggleClass(c, checked($event))"
              />
              <span>{{ className(c) }}</span>
            </label>
          }
        </fieldset>
        @if (r.lead !== true) {
          <label class="field">
            <span class="lbl">{{ 'Computer' | t }}</span>
            <select
              name="role-machine"
              [disabled]="!ed.editable()"
              (change)="setMachine(value($event))"
            >
              <option value="" [selected]="!machine() && !r.stays">
                @if (chatgpt()) {
                  {{ 'The computer that has ChatGPT' | t }}
                } @else if (spreads()) {
                  {{ 'Where there is room' | t }}
                } @else {
                  {{ 'This {computer}' | t: { computer: computer() } }}
                }
              </option>
              <option [value]="HERE" [selected]="!machine() && !!r.stays">
                {{ 'Always this {computer}' | t: { computer: computer() } }}
              </option>
              @for (p of ed.peers(); track p.id) {
                <option [value]="p.name" [selected]="machine() === p.name">{{ p.name }}</option>
              }
              @for (os of oses; track os) {
                <option [value]="os" [selected]="machine() === os">{{ where(os) }}</option>
              }
              @if (!chatgpt()) {
                <optgroup [label]="'Where there is room' | t">
                  @for (o of open(); track o.spec) {
                    <option [value]="o.spec" [selected]="machine() === o.spec">
                      {{ o.label }}
                    </option>
                  }
                </optgroup>
              }
              @if (unknownMachine()) {
                <option [value]="machine()" selected>{{ where(machine()) }}</option>
              }
            </select>
            <span class="field-hint">{{
              openTo()
                ? ('Mother Claude chooses the computer as the role first starts: the one with the most room that has what it needs, this one too. It stays there.'
                  | t)
                : ('Another computer runs it once it gave this one its Run permission; its work comes back as a branch.'
                  | t)
            }}</span>
          </label>
        } @else {
          <span class="field-hint">{{
            'The lead runs on the computer that runs the team.' | t
          }}</span>
        }
        @if (ed.forTeam() && accounts.multi() && !chatgpt()) {
          <label class="field">
            <span class="lbl">{{ 'Account' | t }}</span>
            <select
              name="role-account"
              [disabled]="!ed.editable()"
              (change)="ed.setAccount(r.id, value($event))"
            >
              <option value="" [selected]="!account()">{{ "The team's account" | t }}</option>
              @for (a of accounts.list(); track a.id) {
                <option [value]="a.id" [selected]="account() === a.id">{{ a.name }}</option>
              }
              @if (account() && !accounts.byId(account())) {
                <option [value]="account()" selected>{{ account() }}</option>
              }
            </select>
            <span class="field-hint">{{
              ed.running()
                ? ('Its conversations and its usage are that account’s: another account starts a new conversation.'
                  | t)
                : ('Its conversations and its usage are that account’s.' | t)
            }}</span>
          </label>
        }
      </details>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }
      .head {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        min-width: 0;
      }
      .name {
        margin: 0;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .acts {
        gap: 0.35rem;
      }
      .notice {
        margin: 0;
      }
      .group {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        padding-top: 0.7rem;
        border-top: 1px solid var(--border);
        min-width: 0;
      }
      .sect,
      .lbl {
        margin: 0;
        font-size: 0.72rem;
        font-weight: 600;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .more > summary {
        cursor: pointer;
      }
      .check,
      .chip {
        display: inline-flex;
        align-items: center;
        gap: 0.45rem;
        font-size: 0.88rem;
        cursor: pointer;
      }
      .next {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
      }
      .note {
        margin-left: 1.5rem;
        width: calc(100% - 1.5rem);
        font-size: 0.88rem;
        min-height: 0;
        padding: 0.3rem 0.5rem;
      }
      .problem {
        font-size: 0.8rem;
        color: var(--red);
      }
      .classes {
        display: flex;
        flex-wrap: wrap;
        gap: 0.3rem 0.5rem;
        margin: 0;
        padding: 0;
        border: 0;
        min-width: 0;
      }
      .classes legend {
        margin-bottom: 0.35rem;
      }
      .chip {
        padding: 0.15rem 0.55rem 0.15rem 0.4rem;
        border: 1px solid var(--border);
        border-radius: 1rem;
        font-size: 0.8rem;
      }
    `,
  ],
})
export class RolePanelComponent {
  protected readonly ed = inject(TemplateEditor);
  protected readonly accounts = inject(AccountsService);
  private readonly places = inject(ChatGptPlacesService);
  private readonly launchDefaults = inject(DefaultsService);
  private readonly resources = inject(ResourcesService);

  protected readonly idMax = ROLE_ID_MAX;
  protected readonly noteMax = HANDOFF_NOTE_MAX;
  protected readonly modes: readonly string[] = ROLE_MODES;
  protected readonly classes = TASK_CLASSES;
  protected readonly oses = OSES;
  /** Any computer, and one with each program some of them has. */
  protected readonly open = computed(() => openChoices(this.resources.view()));
  protected readonly openTo = computed(() => !!needsOf(this.machine()));
  protected readonly str = str;
  protected readonly value = value;
  protected readonly checked = checked;
  protected readonly computer = computerNoun;

  protected readonly role = computed(() => {
    const s = this.ed.selection();
    return s?.kind === 'role' ? (roleOf(this.ed.template(), s.id) ?? null) : null;
  });
  private readonly id = computed(() => this.role()?.id ?? '');
  /** ChatGPT runs it. */
  protected readonly chatgpt = computed(() => byChatGpt(this.role()));
  protected readonly runner = computed(() => {
    const r = this.role();
    return r ? choiceOf(r) : 'claude';
  });
  protected readonly runnerHint = computed(() => {
    switch (this.runner()) {
      case 'chatgpt':
        return tr(
          'ChatGPT writes, draws and reviews, on your ChatGPT plan. It changes only its own files and builds nothing; what it reads goes to OpenAI.',
        );
      case 'either':
        return tr(
          'Decided as a team starts: ChatGPT when one of your computers has it (what the role reads then goes to OpenAI), else Claude with what is set here.',
        );
      default:
        return tr(
          'Claude Code: it can build, test and commit. ChatGPT can run a role that writes, draws or reviews.',
        );
    }
  });
  /** The ChatGPT that would run it: this computer's, else a paired one's. */
  protected readonly codex = computed(() => this.places.at(this.places.forRole()));
  /** Whose Claude models: the role's account, else its team's, else the
   * Default's. */
  protected readonly modelAccount = computed(
    () => this.account() || (this.ed.running()?.account ?? this.ed.starting()?.account ?? ''),
  );
  /** Its model and effort as the fields have them: in one team what is chosen
   * for it there, in a template its default. */
  protected readonly shownModel = computed(() => this.shown('model'));
  protected readonly shownEffort = computed(() => this.shown('effort'));
  /** What the fields say while nothing is chosen. */
  protected readonly noModel = computed(() => {
    const own = this.ed.starting() ? str(this.role()?.model) : '';
    if (this.chatgpt()) {
      return own ? tr('{model} (template)', { model: own }) : tr('ChatGPT’s own');
    }
    return this.ed.forTeam() ? tr('By your rules') : tr('default');
  });
  protected readonly noEffort = computed(() => {
    if (!this.ed.forTeam()) return tr('default');
    if (!this.chatgpt()) return tr('By your rules');
    const own = this.ed.starting() ? str(this.role()?.effort) : '';
    return effortLabel(own) || tr('default');
  });
  /** What is chosen here comes to: a template's is a default. */
  protected readonly rulesHint = computed(() => {
    if (!this.ed.forTeam()) {
      return tr(
        'A default, for where your model rules (Teams › Capacity › Models) say nothing: they choose by the kind of each task. What you choose for a role as you start a team holds in it.',
      );
    }
    const [model, effort] = [this.shownModel(), this.shownEffort()];
    if (model && effort) return tr('Your choice: every task of this role runs with it.');
    if (model || effort) return tr('Your choice holds; your model rules choose the rest.');
    const own = str(this.role()?.model);
    return own
      ? tr(
          'Your model rules (Teams › Capacity › Models) choose by the kind of each task; where they say nothing, {choice}.',
          { choice: choiceLabel({ model: own, effort: str(this.role()?.effort) || undefined }) },
        )
      : tr('Your model rules (Teams › Capacity › Models) choose by the kind of each task.');
  });
  /** The efforts its model takes: all of them while the task decides. */
  protected readonly efforts = computed<readonly string[]>(() => {
    const model = this.shownModel();
    if (!this.chatgpt()) {
      return claudeEfforts(this.launchDefaults.of(this.modelAccount())(), model);
    }
    return effortsFor(this.codex().models(), model || str(this.role()?.model) || undefined);
  });
  protected readonly title = computed(() => titleOf(this.ed.template(), this.id()));
  protected readonly removable = computed(() => canRemove(this.ed.template(), this.id()));
  /** A running team's role keeps its id. */
  protected readonly idFixed = computed(() => !!this.ed.running()?.roles.has(this.id()));
  /** Its own account in one team ('': the team's). */
  protected readonly account = computed(() => this.ed.accounts()[this.id()] ?? '');
  protected readonly issues = computed(() =>
    this.ed.issues().filter((i) => i.target.kind === 'role' && i.target.id === this.id()),
  );

  /** The id as typed: it renames the role when it is left (Enter, Tab). */
  protected readonly idDraft = linkedSignal(() => this.id());
  /** The role the id was typed for. */
  private draftOf = '';
  protected readonly idProblem = linkedSignal({ source: this.id, computation: () => '' });
  /** The lists as typed (a line being written stays). */
  protected readonly pathsText = linkedSignal<{ id: string; list: string[] }, string>({
    source: () => ({ id: this.id(), list: strs(this.role()?.paths) }),
    computation: (src, prev) =>
      prev && prev.source.id === src.id && same(lines(prev.value), src.list)
        ? prev.value
        : src.list.join('\n'),
  });
  protected readonly dirsText = linkedSignal<{ id: string; list: string[] }, string>({
    source: () => ({ id: this.id(), list: strs(this.role()?.addDirs) }),
    computation: (src, prev) =>
      prev && prev.source.id === src.id && same(lines(prev.value), src.list)
        ? prev.value
        : src.list.join('\n'),
  });

  /** Every other role, and whether this one's work goes on to it. */
  protected readonly next = computed(() => {
    const t = this.ed.template();
    const id = this.id();
    const flow = flowOf(t);
    return rolesOf(t)
      .filter((r) => r.id !== id)
      .map((r) => {
        const h = flow.find((x) => x.from === id && x.to === r.id);
        return { id: r.id, title: titleOf(t, r.id), on: !!h, note: str(h?.note) };
      });
  });
  /** The roles whose work comes to this one. */
  protected readonly sources = computed(() => {
    const t = this.ed.template();
    return drawnFlow(t)
      .filter((h) => h.to === this.id())
      .map((h) => titleOf(t, h.from))
      .join(', ');
  });

  protected readonly mode = computed(() => str(this.role()?.permissionMode) || 'default');
  protected readonly dangerous = computed(() => DANGEROUS_MODES.includes(this.mode()));
  protected readonly modeHint = computed(() => {
    const m = PERMISSION_MODES.find((x) => x.value === this.mode());
    if (m) return tr(m.hint);
    return this.mode() === 'dontAsk' ? tr('Never ask (dangerous)') : '';
  });
  /** A template from before, or from a file, may name one nobody offers. */
  protected readonly modelProblem = computed(() => {
    const m = this.shownModel() || str(this.role()?.model);
    if (this.chatgpt()) return chatGptModelProblem(this.codex().models(), m);
    if (m && !validModel(m)) return tr('{model} is not a model.', { model: m });
    return claudeModelProblem(this.launchDefaults.of(this.modelAccount())(), m);
  });
  /** The template's folders, and the one this role works in ('' for the
   * home folder). */
  protected readonly folders = computed(() => foldersOf(this.ed.template()));
  protected readonly folder = computed(() => str(this.role()?.folder).trim());
  protected readonly unknownFolder = computed(() => {
    const f = this.folder();
    return !!f && !this.folders().some((x) => x.id === f);
  });
  /** The folders it may use as well: the home folder (unless it works
   * there) and every other folder, each with whether it does. */
  protected readonly uses = computed(() => {
    const own = this.folder() || HOME_FOLDER;
    const on = strs(this.role()?.addFolders);
    const ids = [HOME_FOLDER, ...this.folders().map((f) => f.id)].filter((id) => id !== own);
    return ids.map((id) => ({ id, title: this.folderTitle(id), on: on.includes(id) }));
  });
  protected readonly machine = computed(() => str(this.role()?.machine));
  /** The choice that keeps it here, also in a team that spreads. */
  protected readonly HERE = '\u0000here';
  /** The team whose role it is spreads its workers. */
  protected readonly spreads = computed(
    () => !!(this.ed.running()?.spread ?? this.ed.starting()?.spread),
  );
  protected readonly unknownMachine = computed(() => {
    const m = this.machine();
    const offered = OSES.includes(m) || this.open().some((o) => o.spec === m);
    return !!m && !offered && !this.ed.peers().some((p) => p.name === m);
  });

  constructor() {
    this.resources.follow();
    this.places.follow();
  }

  /** Another model may not take the effort chosen. */
  protected pickModel(model: string): void {
    this.ed.choose(this.id(), 'model', model);
    const effort = this.shownEffort();
    if (effort && !this.efforts().includes(effort)) this.ed.choose(this.id(), 'effort', '');
  }

  private shown(key: 'model' | 'effort'): string {
    const r = this.role();
    return r ? this.ed.choice(r, key) : '';
  }

  protected setMachine(to: string): void {
    const here = to === this.HERE;
    this.update({ machine: here ? undefined : to || undefined, stays: here || undefined });
  }

  protected give(to: string): void {
    const who = to === 'chatgpt' || to === 'either' ? to : 'claude';
    this.ed.giveRole(this.id(), who);
  }

  protected folderTitle(id: string): string {
    return id === HOME_FOLDER ? tr('The home folder') : folderTitleOf(this.ed.template(), id);
  }

  protected setFolder(id: string): void {
    this.ed.apply(setRoleFolder(this.ed.template(), this.id(), id));
  }

  protected toggleUse(id: string, on: boolean): void {
    const now = strs(this.role()?.addFolders);
    const list = on ? [...now.filter((x) => x !== id), id] : now.filter((x) => x !== id);
    this.update({ addFolders: list.length ? list : undefined });
  }

  protected update(patch: Partial<RoleDef>): void {
    this.ed.apply(updateRole(this.ed.template(), this.id(), patch));
  }

  protected typeId(v: string): void {
    this.idDraft.set(v);
    this.draftOf = this.id();
    const to = v.trim();
    this.idProblem.set(to === this.id() ? '' : roleIdProblem(this.ed.template(), to, this.id()));
  }

  /** The id typed is left: rename the role it was typed for (a click on
   * another node selects that one before this field loses focus). */
  protected commitId(v: string): void {
    const from = this.draftOf || this.id();
    this.draftOf = '';
    const to = v.trim();
    if (to === from) {
      this.idDraft.set(to);
      this.idProblem.set('');
      return;
    }
    const problem = this.ed.renameRole(from, to);
    if (from === this.id()) this.idProblem.set(problem);
  }

  protected toggleNext(to: string, on: boolean): void {
    const t = this.ed.template();
    if (on) this.ed.apply(connect(t, this.id(), to));
    else this.ed.disconnect(this.id(), to);
  }

  protected setNote(to: string, note: string): void {
    this.ed.apply(setHandoffNote(this.ed.template(), this.id(), to, note));
  }

  protected setPaths(text: string): void {
    this.pathsText.set(text);
    const list = lines(text);
    this.update({ paths: list.length ? list : undefined });
  }

  protected setDirs(text: string): void {
    this.dirsText.set(text);
    const list = lines(text);
    this.update({ addDirs: list.length ? list : undefined });
  }

  /** A budget as it is typed: a number, or none once the field is empty
   * (a number half typed, like "1.", changes nothing yet). */
  protected setBudget(e: Event): void {
    const input = e.target as HTMLInputElement;
    if (input.validity?.badInput) return;
    const n = input.value.trim() === '' ? NaN : Number(input.value);
    this.update({ budgetUsd: Number.isFinite(n) ? n : undefined });
  }

  protected hasClass(c: string): boolean {
    return strs(this.role()?.classes).includes(c);
  }

  protected toggleClass(c: string, on: boolean): void {
    const now = strs(this.role()?.classes);
    const list = on ? [...now.filter((x) => x !== c), c] : now.filter((x) => x !== c);
    this.update({ classes: list.length ? list : undefined });
  }

  protected known(list: readonly string[], v: unknown): boolean {
    return typeof v === 'string' && list.includes(v);
  }

  protected effortName(e: string): string {
    return effortLabel(e);
  }

  protected modeName(m: string): string {
    return modeLabel(m);
  }

  protected className(c: string): string {
    return taskClassLabel(c);
  }

  protected where(os: string): string {
    return machineWords(os);
  }
}
