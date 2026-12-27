import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';

import { taskClassLabel } from '../../core/capacity';
import { ANY_COMPUTER, openChoices } from '../../core/computers';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { ResourcesService } from '../../core/resources.service';
import {
  Approvals,
  Approver,
  CHECK_ID_MAX,
  CHECK_TITLE_MAX,
  Check,
  DEFAULT_APPROVERS,
  DEFAULT_GATE_MINUTES,
  FOLDER_DESCRIPTION_MAX,
  FOLDER_ID_MAX,
  FOLDER_TITLE_MAX,
  FinishStep,
  FolderSlot,
  GATE_MINUTES_MAX,
  HANDOFF_NOTE_MAX,
  Integration,
  MACHINE_CHECK_MINUTES_MAX,
  MAX_CHECKS,
  MAX_FOLDERS,
  MAX_PACKAGE_FILES,
  OSES,
  TASK_CLASSES,
  TEMPLATE_CATEGORIES,
  TeamTemplate,
  TemplateCategory,
  categoryOf,
  categoryWords,
  checksOf,
  finalReviewWords,
  finishWords,
  machineWords,
  parseGlobs,
} from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { RolePanelComponent } from './role-panel.component';
import { TemplateEditor } from './template-editor';
import { TemplateReviewPanelComponent } from './template-review-panel.component';
import { TemplateTeamsComponent } from './template-teams.component';
import { TemplateToolsComponent } from './template-tools.component';
import {
  addCheck,
  addFolder,
  addStage,
  drawnFlow,
  flowOf,
  folderIdProblem,
  folderTitleOf,
  folderUsers,
  foldersOf,
  leadOf,
  newFolderId,
  removeCheck,
  removeFolder,
  renameFolder,
  updateFolder,
  roleOf,
  rolesOf,
  setHandoffNote,
  setMergeBy,
  slugId,
  stagesSummary,
  titleOf,
  updateCheck,
  updateIntegration,
  updateTemplate,
} from './template-graph';

const str = (v: unknown) => (typeof v === 'string' ? v : '');
const strs = (v: unknown) =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
/** The classes a check may be for: every one but `review` (a review
 * changes nothing to check). */
const CHECK_CLASSES = TASK_CLASSES.filter((c) => c !== 'review');
const value = (e: Event) => (e.target as HTMLInputElement).value;
const checked = (e: Event) => (e.target as HTMLInputElement).checked;

/**
 * The template sheet's panel, beside the canvas (below it on a phone): what
 * is selected — a role, a handoff, Review, Merge — or, with nothing
 * selected, the template itself. Every drag on the canvas has its way here
 * too.
 */
@Component({
  selector: 'mc-template-panel',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    IconComponent,
    RolePanelComponent,
    TemplateReviewPanelComponent,
    TemplateTeamsComponent,
    TemplateToolsComponent,
    TPipe,
  ],
  template: `
    @switch (ed.selection()?.kind) {
      @case ('role') {
        <mc-role-panel />
      }
      @case ('review') {
        <mc-template-review-panel />
      }
      @case ('merge') {
        <div class="head">
          <mc-icon class="merge-ico" name="branch" [size]="16" />
          <h3>{{ 'Merge' | t }}</h3>
        </div>
        <p class="intro">
          {{
            'How the roles’ work comes together: one role merges their branches, once the gate passes.'
              | t
          }}
        </p>
        @for (i of mergeIssues(); track $index) {
          <p
            class="notice small"
            [class.error]="i.level === 'error'"
            [class.warn]="i.level !== 'error'"
          >
            {{ i.message }}
          </p>
        }
        <label class="field">
          <span class="lbl">{{ 'Merged by' | t }}</span>
          <select name="merge-by" [disabled]="!ed.editable()" (change)="mergeBy(value($event))">
            <option value="" [selected]="!merger()">
              {{
                leadTitle()
                  ? ('{role}, the lead (default)' | t: { role: leadTitle() })
                  : ('The lead (default)' | t)
              }}
            </option>
            @for (r of roles(); track r.id) {
              <option [value]="r.id" [selected]="merger() === r.id">{{ r.title }}</option>
            }
            @if (merger() && !hasRole(merger())) {
              <option [value]="merger()" selected>{{ merger() }}</option>
            }
          </select>
          <span class="field-hint">{{ 'Or drag from a role’s dot to Merge.' | t }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Branch' | t }}</span>
          <input
            class="mono"
            name="merge-branch"
            spellcheck="false"
            autocapitalize="off"
            placeholder="main"
            [value]="str(integ().branch)"
            [readOnly]="ed.fixed()"
            (input)="integrate({ branch: value($event).trim() || undefined })"
          />
          <span class="field-hint">{{
            ed.running()
              ? ('The branch the work is merged into. It stays while the team runs: its goals are read on it.'
                | t)
              : ('The branch the work is merged into.' | t)
          }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Gate' | t }}</span>
          <input
            class="mono"
            name="merge-gate"
            spellcheck="false"
            autocapitalize="off"
            placeholder="npm test"
            [value]="str(integ().gate)"
            [readOnly]="!ed.editable()"
            (input)="integrate({ gate: value($event) || undefined })"
          />
          <span class="field-hint">{{
            'A command that must pass before the work is merged.' | t
          }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Who runs the gate' | t }}</span>
          <select
            name="gate-runner"
            [disabled]="!ed.editable()"
            (change)="setRunner(value($event))"
          >
            <option value="lead" [selected]="!gateAuto()">
              {{ 'The lead, before it merges' | t }}
            </option>
            <option value="auto" [selected]="gateAuto()">
              {{ 'Mother Claude, after each finished task' | t }}
            </option>
          </select>
          <span class="field-hint">{{
            !gateAuto()
              ? ('As the lead’s charter says, in its own session.' | t)
              : elsewhere()
                ? ('One run at a time on each computer: a failure sends the task back with the output, a pass opens its review. For a role without a worktree of its own, the lead runs it.'
                  | t)
                : ('In the role’s own worktree on this computer, one run at a time: a failure sends the task back with the output, a pass opens its review. For a role elsewhere or without a worktree of its own, the lead runs it.'
                  | t)
          }}</span>
        </label>
        @if (gateAuto()) {
          <p class="notice warn small">
            {{
              'Mother Claude runs this command unasked, on code a role just wrote. Starting or resuming a team asks for the dangerous right and for the command to be confirmed.'
                | t
            }}
          </p>
          <label class="field">
            <span class="lbl">{{ 'Time limit (minutes)' | t }}</span>
            <input
              type="number"
              name="gate-minutes"
              min="1"
              [attr.max]="gateMax"
              step="1"
              [placeholder]="gateDefault"
              [value]="gateMinutes()"
              [readOnly]="!ed.editable()"
              (change)="setGateMinutes(value($event))"
            />
            <span class="field-hint">{{ 'A run that takes longer stops and fails.' | t }}</span>
          </label>
        }
        <div class="field">
          <span class="lbl">{{ 'Checks' | t }}</span>
          @for (c of checks(); track $index; let n = $index) {
            <div class="check-card" [attr.data-check]="str(c.id)">
              <div class="two">
                <label class="field">
                  <span class="lbl">{{ 'Id' | t }}</span>
                  <input
                    class="mono"
                    [name]="'check-id-' + n"
                    spellcheck="false"
                    autocapitalize="off"
                    [attr.maxlength]="checkIdMax"
                    [value]="str(c.id)"
                    [readOnly]="!ed.editable()"
                    (input)="setCheck(n, { id: value($event).trim() })"
                  />
                </label>
                <label class="field">
                  <span class="lbl">{{ 'What it checks' | t }}</span>
                  <input
                    [name]="'check-title-' + n"
                    [attr.maxlength]="checkTitleMax"
                    [placeholder]="'Lint' | t"
                    [value]="str(c.title)"
                    [readOnly]="!ed.editable()"
                    (input)="setCheck(n, { title: value($event) || undefined })"
                  />
                </label>
              </div>
              <label class="field">
                <span class="lbl">{{ 'Command' | t }}</span>
                <input
                  class="mono"
                  [name]="'check-cmd-' + n"
                  spellcheck="false"
                  autocapitalize="off"
                  placeholder="npm run lint"
                  [value]="str(c.cmd)"
                  [readOnly]="!ed.editable()"
                  (input)="setCheck(n, { cmd: value($event) })"
                />
              </label>
              <label class="check">
                <input
                  type="checkbox"
                  [name]="'check-whole-' + n"
                  [checked]="c.whole === true"
                  [disabled]="!ed.editable()"
                  (change)="setWhole(n, checked($event))"
                />
                <span>{{ 'On a goal’s whole change, before its final review' | t }}</span>
              </label>
              <span class="field-hint">{{
                c.whole
                  ? ('Once a goal’s tasks have ended, on the team’s branch, in a folder of Mother Claude’s own: a failure goes to the lead, who writes the fix tasks.'
                    | t)
                  : ('On each finished task, after the gate.' | t)
              }}</span>
              <label class="field">
                <span class="lbl">{{ 'Computer' | t }}</span>
                <select
                  [name]="'check-machine-' + n"
                  [disabled]="!ed.editable()"
                  (change)="setCheck(n, { machine: value($event) || undefined })"
                >
                  <option value="" [selected]="!str(c.machine)">
                    {{ 'This {computer}' | t: { computer: computer() } }}
                  </option>
                  @for (p of ed.peers(); track p.id) {
                    <option [value]="p.name" [selected]="str(c.machine) === p.name">
                      {{ p.name }}
                    </option>
                  }
                  @for (os of oses; track os) {
                    <option [value]="os" [selected]="str(c.machine) === os">
                      {{ where(os) }}
                    </option>
                  }
                  <optgroup [label]="'By what it has' | t">
                    @for (o of open(); track o.spec) {
                      <option [value]="o.spec" [selected]="str(c.machine) === o.spec">
                        {{ o.label }}
                      </option>
                    }
                  </optgroup>
                  @if (unknownMachine(c)) {
                    <option [value]="str(c.machine)" selected>{{ where(str(c.machine)) }}</option>
                  }
                </select>
                <span class="field-hint">{{
                  str(c.machine)
                    ? ('It runs there by itself once that computer gave this one its Run permission, and waits while it is off. Where several fit, you choose one as the team starts.'
                      | t)
                    : ('Choose another to test on its system: a check for Windows, one for macOS.'
                      | t)
                }}</span>
              </label>
              @if (!c.whole) {
                @if (folders().length) {
                  <label class="field">
                    <span class="lbl">{{ 'Folder' | t }}</span>
                    <select
                      [name]="'check-folder-' + n"
                      [disabled]="!ed.editable()"
                      (change)="setCheck(n, { folder: value($event) || undefined })"
                    >
                      <option value="" [selected]="!str(c.folder)">
                        {{ 'Every folder' | t }}
                      </option>
                      <option value="home" [selected]="str(c.folder) === 'home'">
                        {{ 'The home folder' | t }}
                      </option>
                      @for (f of folders(); track f.id) {
                        <option [value]="f.id" [selected]="str(c.folder) === f.id">
                          {{ f.title || f.id }}
                        </option>
                      }
                    </select>
                  </label>
                }
                <fieldset class="classes">
                  <legend class="lbl">{{ 'Tasks it checks' | t }}</legend>
                  @for (k of checkClasses; track k) {
                    <label class="chip">
                      <input
                        type="checkbox"
                        [name]="'check-class-' + n + '-' + k"
                        [checked]="strs(c.classes).includes(k)"
                        [disabled]="!ed.editable()"
                        (change)="toggleCheckClass(n, c, k, checked($event))"
                      />
                      <span>{{ className(k) }}</span>
                    </label>
                  }
                </fieldset>
                <span class="field-hint">{{
                  strs(c.classes).length
                    ? ('Only tasks of these classes; a task without a class is of class Other.' | t)
                    : ('None ticked: every task.' | t)
                }}</span>
              }
              <label class="field">
                <span class="lbl">{{ 'Only when these files change' | t }}</span>
                <textarea
                  class="mono"
                  [name]="'check-paths-' + n"
                  rows="2"
                  spellcheck="false"
                  autocapitalize="off"
                  placeholder="src/**"
                  [value]="globsText(c.paths)"
                  [readOnly]="!ed.editable()"
                  (change)="setGlobs(n, value($event))"
                ></textarea>
                <span class="field-hint">{{
                  c.whole
                    ? ('One glob per line, matched against what the whole goal changed. Empty: it always runs.'
                      | t)
                    : ('One glob per line, from the role’s folder (src/**, *.sql). Empty: whatever the task changed.'
                      | t)
                }}</span>
              </label>
              @if (c.whole) {
                <label class="field">
                  <span class="lbl">{{ 'Files to bring back' | t }}</span>
                  <textarea
                    class="mono"
                    [name]="'check-files-' + n"
                    rows="2"
                    spellcheck="false"
                    autocapitalize="off"
                    placeholder="dist/*.msi"
                    [value]="globsText(c.artifacts)"
                    [readOnly]="!ed.editable()"
                    (change)="setFiles(n, value($event))"
                  ></textarea>
                  <span class="field-hint">{{
                    'Such as an installer, one glob per line: the goal keeps the newest, up to {n} files and 1 GB. Mother Claude never opens or runs them.'
                      | t: { n: maxFiles }
                  }}</span>
                </label>
              }
              @if (gateAuto()) {
                <label class="field">
                  <span class="lbl">{{ 'Time limit (minutes)' | t }}</span>
                  <input
                    type="number"
                    [name]="'check-minutes-' + n"
                    min="1"
                    [attr.max]="str(c.machine) ? thereMax : gateMax"
                    step="1"
                    [placeholder]="gateMinutes() || gateDefault"
                    [value]="c.minutes ?? ''"
                    [readOnly]="!ed.editable()"
                    (change)="setCheckMinutes(n, value($event))"
                  />
                </label>
              }
              @if (ed.editable()) {
                <div class="row">
                  <button
                    class="btn small ghost"
                    type="button"
                    [name]="'check-remove-' + n"
                    (click)="dropCheck(n)"
                  >
                    {{ 'Remove this check' | t }}
                  </button>
                </div>
              }
            </div>
          }
          @if (ed.editable()) {
            <div class="row">
              <button
                class="btn small"
                type="button"
                name="add-check"
                [disabled]="checks().length >= maxChecks"
                (click)="newCheck()"
              >
                <mc-icon name="plus" [size]="13" /> {{ 'Add a check' | t }}
              </button>
            </div>
          }
          <span class="field-hint">{{
            checks().length >= maxChecks
              ? ('A template has at most {n} checks besides the gate.' | t: { n: maxChecks })
              : ('Commands besides the gate, each with its own result: for one folder, some kinds of task, or only when certain files changed.'
                | t)
          }}</span>
        </div>
        @if (staged()) {
          <div class="field">
            <span class="lbl">{{ 'Review' | t }}</span>
            <span class="staged">{{ 'In stages: {who}' | t: { who: staged() } }}</span>
            <div class="row">
              <button
                class="btn small"
                type="button"
                name="open-review"
                (click)="ed.select({ kind: 'review' })"
              >
                {{ 'The review stages' | t }}
              </button>
            </div>
          </div>
        } @else {
          <label class="check">
            <input
              type="checkbox"
              name="merge-review"
              [checked]="integ().review !== false"
              [disabled]="!ed.editable()"
              (change)="integrate({ review: checked($event) })"
            />
            <span>{{ 'The lead reviews each finished task' | t }}</span>
          </label>
          <span class="field-hint">{{ 'Off: a role’s finished task is done at once.' | t }}</span>
          @if (ed.editable()) {
            <div class="row">
              <button class="btn small" type="button" name="add-review" (click)="addReview()">
                <mc-icon name="plus" [size]="13" /> {{ 'Review in stages' | t }}
              </button>
            </div>
            <span class="field-hint">{{
              'A reviewer role, the lead or you check each finished task in turn, on its diff; the team cannot skip a stage.'
                | t
            }}</span>
          }
        }
        <label class="field">
          <span class="lbl">{{ 'Once a goal is approved' | t }}</span>
          <select
            name="finish-step"
            [disabled]="!ed.editable()"
            (change)="setFinish(value($event))"
          >
            <option value="keep" [selected]="finish() === 'keep'">
              {{ 'Its work stays on the team’s branch' | t }}
            </option>
            <option value="merge" [selected]="finish() === 'merge'">
              {{ 'The lead merges it into another branch' | t }}
            </option>
            <option value="pr" [selected]="finish() === 'pr'">
              {{ 'The lead opens a pull request' | t }}
            </option>
            <option value="handOver" [selected]="finish() === 'handOver'">
              {{ 'It goes to the team this one works for' | t }}
            </option>
          </select>
          <span class="field-hint">{{ finishHint() }}</span>
        </label>
        @if (finish() === 'merge' || finish() === 'pr') {
          <label class="field">
            <span class="lbl">{{ 'Target branch' | t }}</span>
            <input
              class="mono"
              name="finish-target"
              spellcheck="false"
              autocapitalize="off"
              placeholder="main"
              [value]="str(integ().target)"
              [readOnly]="!ed.editable()"
              (input)="integrate({ target: value($event).trim() || undefined })"
            />
            <span class="field-hint">{{
              finish() === 'merge'
                ? ('The branch a goal’s work is merged into, not the team’s own.' | t)
                : ('The branch its pull request is opened against, not the team’s own.' | t)
            }}</span>
          </label>
        }
        <label class="field">
          <span class="lbl">{{ 'Stop an idle role after (minutes)' | t }}</span>
          <input
            type="number"
            name="idle-stop"
            min="0"
            max="1440"
            step="1"
            placeholder="30"
            [value]="idle()"
            [readOnly]="!ed.editable()"
            (change)="setIdle(value($event))"
          />
          <span class="field-hint">{{
            '0 never stops it, unless another team waits for its place. Its conversation is kept.'
              | t
          }}</span>
        </label>
      }
      @case ('handoff') {
        @if (handoff(); as h) {
          <div class="head">
            <h3>{{ h.fromTitle }} → {{ h.toTitle }}</h3>
          </div>
          <p class="intro">
            {{
              'When a task of {from} is done, its result usually goes on to {to} next: the lead is told this order and writes the next task for {to}.'
                | t: { from: h.fromTitle, to: h.toTitle }
            }}
          </p>
          @for (i of handoffIssues(); track $index) {
            <p
              class="notice small"
              [class.error]="i.level === 'error'"
              [class.warn]="i.level !== 'error'"
            >
              {{ i.message }}
            </p>
          }
          <label class="field">
            <span class="lbl">{{ 'What passes along' | t }}</span>
            <input
              name="handoff-note"
              [attr.maxlength]="noteMax"
              [placeholder]="'the script, the test report…' | t"
              [value]="h.note"
              [readOnly]="!ed.editable()"
              (input)="setNote(value($event))"
            />
            <span class="field-hint">{{
              'Optional, at most {n} characters.' | t: { n: noteMax }
            }}</span>
          </label>
          <div class="row">
            <button
              class="btn small"
              type="button"
              (click)="ed.select({ kind: 'role', id: h.from })"
            >
              {{ 'Select {role}' | t: { role: h.fromTitle } }}
            </button>
            <button class="btn small" type="button" (click)="ed.select({ kind: 'role', id: h.to })">
              {{ 'Select {role}' | t: { role: h.toTitle } }}
            </button>
          </div>
          @if (ed.editable()) {
            <div class="row">
              <button class="btn small danger" type="button" (click)="ed.disconnect(h.from, h.to)">
                <mc-icon name="trash" [size]="13" /> {{ 'Remove this handoff' | t }}
              </button>
            </div>
          }
        }
      }
      @default {
        <div class="head">
          <h3>{{ 'Template' | t }}</h3>
        </div>
        <p class="intro">
          {{
            'The lead plans the work and gives each role its tasks (the dashed lines). An arrow from one role to another says where its finished work usually goes next, and one role merges the work at the end.'
              | t
          }}
        </p>
        <label class="field">
          <span class="lbl">{{ 'Name' | t }}</span>
          <input
            name="template-name"
            maxlength="80"
            [value]="str(t().name)"
            [readOnly]="ed.fixed()"
            (input)="setName(value($event))"
          />
        </label>
        <label class="field">
          <span class="lbl">{{ 'Id' | t }}</span>
          <input
            class="mono"
            name="template-id"
            maxlength="64"
            spellcheck="false"
            autocapitalize="off"
            [value]="str(t().id)"
            [readOnly]="!ed.editable() || !ed.isNew()"
            (input)="ed.apply(patch({ id: value($event).trim() }))"
          />
          <span class="field-hint">{{
            ed.isNew()
              ? ('Lower case letters, digits and -: it names the template’s file.' | t)
              : ('The id stays once saved: duplicate the template for another one.' | t)
          }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Description' | t }}</span>
          <textarea
            name="template-description"
            rows="3"
            maxlength="2000"
            [value]="str(t().description)"
            [readOnly]="ed.fixed()"
            (input)="ed.apply(patch({ description: value($event) || undefined }))"
          ></textarea>
        </label>
        <label class="field">
          <span class="lbl">{{ 'What it is for' | t }}</span>
          <select
            name="template-category"
            [disabled]="!ed.editable()"
            (change)="ed.apply(patch({ category: value($event) || undefined }))"
          >
            <option value="" [selected]="!knownCategory()">{{ 'Other' | t }}</option>
            @for (c of categories; track c) {
              <option [value]="c" [selected]="t().category === c">{{ categoryLabel(c) }}</option>
            }
          </select>
          <span class="field-hint">{{
            'The Templates page and Start a team list it under this heading.' | t
          }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Who approves a goal’s plan' | t }}</span>
          <select
            name="plan-approver"
            [disabled]="!ed.editable()"
            (change)="setApproval('plan', value($event))"
          >
            <option value="lead" [selected]="approver() !== 'user'">{{ 'The lead' | t }}</option>
            <option value="user" [selected]="approver() === 'user'">
              {{ 'You (the team asks you)' | t }}
            </option>
          </select>
          <span class="field-hint">{{
            'A goal’s tasks wait until its plan is approved. Whoever starts a team may choose otherwise.'
              | t
          }}</span>
        </label>
        <label class="field">
          <span class="lbl">{{ 'Who gives a goal’s final verdict' | t }}</span>
          <select
            name="finish-approver"
            [disabled]="!ed.editable()"
            (change)="setApproval('finish', value($event))"
          >
            <option value="lead" [selected]="finisher() !== 'user'">{{ 'The team' | t }}</option>
            <option value="user" [selected]="finisher() === 'user'">
              {{ 'You (the team asks you)' | t }}
            </option>
          </select>
          <span class="field-hint"
            >{{ finalHint() }} {{ 'Whoever starts a team may choose otherwise.' | t }}</span
          >
        </label>
        <label class="field">
          <span class="lbl">{{ 'Who grants a role the lead asks for' | t }}</span>
          <select
            name="roles-approver"
            [disabled]="!ed.editable()"
            (change)="setApproval('roles', value($event))"
          >
            <option value="user" [selected]="granter() !== 'lead'">
              {{ 'You (the team asks you)' | t }}
            </option>
            <option value="lead" [selected]="granter() === 'lead'">
              {{ 'The lead (it adds the role itself)' | t }}
            </option>
          </select>
          <span class="field-hint">{{
            'A role without permission prompts, on another computer, under another account or with a budget is never asked for: those stay yours to set.'
              | t
          }}</span>
        </label>
        <section class="folders">
          <div class="head">
            <h4 class="lbl">{{ 'Folders' | t }}</h4>
            <span class="spacer"></span>
            @if (!ed.fixed()) {
              <button
                class="btn small"
                type="button"
                [disabled]="folders().length >= maxFolders"
                (click)="newFolder()"
              >
                <mc-icon name="plus" [size]="13" /> {{ 'Add a folder' | t }}
              </button>
            }
          </div>
          <span class="field-hint">{{
            ed.running()
              ? ('A running team’s folders were set when it started: a role may work in or use any of them.'
                | t)
              : ('Besides the project a team is started on (its home folder), the folders its roles work in or use, such as an API or the docs. Whoever starts the team says where each one is, on this computer or a paired one.'
                | t)
          }}</span>
          @for (i of folderIssues(); track $index) {
            <p
              class="notice small"
              [class.error]="i.level === 'error'"
              [class.warn]="i.level !== 'error'"
            >
              {{ i.message }}
            </p>
          }
          @for (f of folders(); track $index; let n = $index) {
            <div class="folder" [attr.data-folder]="f.id">
              <div class="two">
                <label class="field">
                  <span class="lbl">{{ 'Title' | t }}</span>
                  <input
                    [name]="'folder-title-' + n"
                    [attr.maxlength]="titleMax"
                    [value]="str(f.title)"
                    [readOnly]="ed.fixed()"
                    (input)="setFolder(f.id, { title: value($event) })"
                  />
                </label>
                <label class="field">
                  <span class="lbl">{{ 'Id' | t }}</span>
                  <input
                    class="mono"
                    [name]="'folder-id-' + n"
                    spellcheck="false"
                    autocapitalize="off"
                    [attr.maxlength]="idMax"
                    [value]="f.id"
                    [readOnly]="ed.fixed()"
                    [attr.aria-invalid]="!!idProblem()[n]"
                    (input)="renameTo(n, f.id, value($event))"
                  />
                </label>
              </div>
              @if (idProblem()[n]; as why) {
                <span class="problem" role="alert">{{ why }}</span>
              }
              <label class="field">
                <span class="lbl">{{ 'Description' | t }}</span>
                <input
                  [name]="'folder-description-' + n"
                  [attr.maxlength]="aboutMax"
                  [placeholder]="'One line: what belongs there' | t"
                  [value]="str(f.description)"
                  [readOnly]="ed.fixed()"
                  (input)="setFolder(f.id, { description: value($event) || undefined })"
                />
              </label>
              <label class="check">
                <input
                  type="checkbox"
                  [name]="'folder-optional-' + n"
                  [checked]="f.optional === true"
                  [disabled]="ed.fixed()"
                  (change)="setFolder(f.id, { optional: checked($event) || undefined })"
                />
                <span>{{ 'Optional: a team may go without it' | t }}</span>
              </label>
              <span class="field-hint">{{ usersOf(f.id) }}</span>
              @if (!ed.fixed()) {
                <div class="row">
                  <button class="btn small danger" type="button" (click)="dropFolder(f.id)">
                    <mc-icon name="trash" [size]="13" /> {{ 'Remove this folder' | t }}
                  </button>
                </div>
              }
            </div>
          }
        </section>
        <mc-template-tools />
        <mc-template-teams />
        <p class="muted small">{{ summary() }}</p>
        <p class="muted small">
          {{
            staged()
              ? ('Select a role, an arrow, Review or Merge to see it here.' | t)
              : ('Select a role, an arrow or Merge to see it here.' | t)
          }}
        </p>
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.65rem;
        min-width: 0;
      }
      .head {
        display: flex;
        align-items: center;
        gap: 0.45rem;
      }
      h3 {
        margin: 0;
        overflow-wrap: anywhere;
      }
      .merge-ico {
        color: var(--green);
      }
      .intro,
      .notice {
        margin: 0;
      }
      .intro {
        font-size: 0.85rem;
        color: var(--muted);
        line-height: 1.45;
      }
      .lbl {
        font-size: 0.72rem;
        font-weight: 600;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .check {
        display: inline-flex;
        align-items: center;
        gap: 0.45rem;
        font-size: 0.88rem;
        cursor: pointer;
      }
      p.muted {
        margin: 0;
      }
      .folders,
      .folder {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        min-width: 0;
      }
      .folders {
        padding-top: 0.7rem;
        border-top: 1px solid var(--border);
      }
      .folders h4 {
        margin: 0;
      }
      .folder {
        padding: 0.55rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
      }
      .two {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 0.5rem;
      }
      .problem {
        font-size: 0.8rem;
        color: var(--red);
      }
      .staged {
        font-size: 0.88rem;
        overflow-wrap: anywhere;
      }
      .check-card {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        padding: 0.5rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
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
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        padding: 0.15rem 0.55rem 0.15rem 0.4rem;
        border: 1px solid var(--border);
        border-radius: 1rem;
        font-size: 0.8rem;
      }
    `,
  ],
})
export class TemplatePanelComponent {
  protected readonly ed = inject(TemplateEditor);
  private readonly resources = inject(ResourcesService);
  protected readonly noteMax = HANDOFF_NOTE_MAX;
  protected readonly maxFolders = MAX_FOLDERS;
  protected readonly idMax = FOLDER_ID_MAX;
  protected readonly titleMax = FOLDER_TITLE_MAX;
  protected readonly aboutMax = FOLDER_DESCRIPTION_MAX;
  protected readonly gateMax = GATE_MINUTES_MAX;
  protected readonly gateDefault = String(DEFAULT_GATE_MINUTES);
  protected readonly str = str;
  protected readonly strs = strs;
  protected readonly value = value;
  protected readonly checked = checked;
  protected readonly maxChecks = MAX_CHECKS;
  protected readonly checkIdMax = CHECK_ID_MAX;
  protected readonly checkTitleMax = CHECK_TITLE_MAX;
  protected readonly checkClasses = CHECK_CLASSES;
  protected readonly computer = computerNoun;
  protected readonly oses = OSES;
  /** One with each program some computer has. */
  protected readonly open = computed(() =>
    openChoices(this.resources.view()).filter((o) => o.spec !== ANY_COMPUTER),
  );
  protected readonly maxFiles = MAX_PACKAGE_FILES;
  protected readonly thereMax = MACHINE_CHECK_MINUTES_MAX;

  protected readonly t = this.ed.template;
  protected readonly integ = computed<Integration>(() => {
    const i = this.t().integration;
    return i && typeof i === 'object' ? i : {};
  });
  protected readonly roles = computed(() =>
    rolesOf(this.t()).map((r) => ({ id: r.id, title: titleOf(this.t(), r.id) })),
  );
  protected readonly merger = computed(() => str(this.integ().mergeBy));
  protected readonly leadTitle = computed(() => {
    const lead = leadOf(this.t());
    return lead ? titleOf(this.t(), lead.id) : '';
  });
  /** Who approves a goal's plan, and who gives its final verdict (the
   * lead's when the template says nothing). */
  protected readonly approver = computed(() => {
    const a = this.t().approvals;
    return a && typeof a === 'object' ? a.plan : undefined;
  });
  protected readonly finisher = computed<Approver>(() => {
    const a = this.t().approvals;
    return a && typeof a === 'object' && a.finish === 'user' ? 'user' : 'lead';
  });
  protected readonly finalHint = computed(() => finalReviewWords(this.t(), this.finisher()));
  /** Who grants a role the lead asks for (the user's when the template
   * says nothing). */
  protected readonly granter = computed<Approver>(() => {
    const a = this.t().approvals;
    return a && typeof a === 'object' && a.roles === 'lead' ? 'lead' : 'user';
  });
  /** Mother Claude runs the gate. */
  protected readonly gateAuto = computed(() => this.integ().gateRunner === 'auto');
  protected readonly gateMinutes = computed(() => {
    const m = this.integ().gateMinutes;
    return typeof m === 'number' ? String(m) : '';
  });
  /** The checks besides the gate, as written. */
  protected readonly checks = computed(() => checksOf(this.integ()));
  /** A check names a computer: the work of roles elsewhere is checked too. */
  protected readonly elsewhere = computed(() => this.checks().some((c) => !!str(c.machine)));
  /** Who reviews, stage after stage ('' without stages). */
  protected readonly staged = computed(() => stagesSummary(this.t()));
  /** What the lead does with a goal's work once it is approved. */
  protected readonly finish = computed<FinishStep>(() => {
    const f = this.integ().finish;
    return f === 'merge' || f === 'pr' || f === 'handOver' ? f : 'keep';
  });
  protected readonly finishHint = computed(() => {
    const words = finishWords(this.integ());
    return this.finish() === 'merge'
      ? `${words} ${tr('Mother Claude finds the merge there before the goal closes.')}`
      : words;
  });
  protected readonly idle = computed(() => {
    const m = this.t().idleStopMinutes;
    return typeof m === 'number' ? String(m) : '';
  });
  protected readonly folders = computed<FolderSlot[]>(() => foldersOf(this.t()));
  /** Why the id typed for a folder (by its place) does not rename it. */
  protected readonly idProblem = signal<Record<number, string>>({});
  protected readonly folderIssues = computed(() =>
    this.ed
      .issues()
      .filter(
        (i) =>
          i.target.kind === 'template' && (i.path === 'folders' || i.path.startsWith('folders[')),
      ),
  );
  protected readonly mergeIssues = computed(() =>
    this.ed.issues().filter((i) => i.target.kind === 'merge'),
  );
  protected readonly handoff = computed(() => {
    const s = this.ed.selection();
    if (s?.kind !== 'handoff') return null;
    const h = flowOf(this.t()).find((x) => x.from === s.from && x.to === s.to);
    return {
      from: s.from,
      to: s.to,
      fromTitle: titleOf(this.t(), s.from),
      toTitle: titleOf(this.t(), s.to),
      note: str(h?.note),
    };
  });
  protected readonly handoffIssues = computed(() => {
    const h = this.handoff();
    return h
      ? this.ed
          .issues()
          .filter(
            (i) => i.target.kind === 'handoff' && i.target.from === h.from && i.target.to === h.to,
          )
      : [];
  });
  /** "4 roles · 2 handoffs". */
  protected readonly summary = computed(() => {
    const roles = rolesOf(this.t()).length;
    const handoffs = drawnFlow(this.t()).length;
    return [
      roles === 1 ? tr('1 role') : tr('{n} roles', { n: roles }),
      handoffs === 1 ? tr('1 handoff') : tr('{n} handoffs', { n: handoffs }),
    ].join(' · ');
  });

  /** "Backend works here · Lead uses it". */
  protected usersOf(id: string): string {
    const { works, uses } = folderUsers(this.t(), id);
    const parts: string[] = [];
    if (works.length) parts.push(tr('{roles} works here', { roles: works.join(', ') }));
    if (uses.length) parts.push(tr('{roles} uses it', { roles: uses.join(', ') }));
    return parts.length
      ? parts.join(' · ')
      : tr('No role works in it or uses it yet: choose it on a role.');
  }

  protected newFolder(): void {
    const { id, n } = newFolderId(this.t());
    this.idProblem.set({});
    this.ed.apply(addFolder(this.t(), { id, title: tr('Folder {n}', { n }) }));
  }

  protected setFolder(id: string, patch: Partial<FolderSlot>): void {
    this.ed.apply(updateFolder(this.t(), id, patch));
  }

  /** An id typed for folder `from` (the `n`th): it renames the folder, and
   * every role that names it, as soon as it is one (a click elsewhere then
   * loses nothing); until then it says why not. */
  protected renameTo(n: number, from: string, typed: string): void {
    const to = typed.trim();
    const problem = to === from ? '' : folderIdProblem(this.t(), to, from);
    this.idProblem.update((p) => ({ ...p, [n]: problem }));
    if (!problem && to !== from) this.ed.apply(renameFolder(this.t(), from, to));
  }

  /** Remove folder `id`, asking first when a role works in it or uses it. */
  protected dropFolder(id: string): void {
    const { works, uses } = folderUsers(this.t(), id);
    if (works.length || uses.length) {
      const ask = tr(
        'Remove the {folder} folder? The roles that work in it then work in the home folder.',
        { folder: folderTitleOf(this.t(), id) },
      );
      if (!confirm(ask)) return;
    }
    this.idProblem.set({});
    this.ed.apply(removeFolder(this.t(), id));
  }

  protected hasRole(id: string): boolean {
    return !!roleOf(this.t(), id);
  }

  protected readonly categories = TEMPLATE_CATEGORIES;
  /** The template names a category Mother Claude knows. */
  protected readonly knownCategory = computed(() => categoryOf(this.t()) !== 'other');

  protected categoryLabel(c: TemplateCategory): string {
    return categoryWords(c);
  }

  protected patch(p: Partial<TeamTemplate>): TeamTemplate {
    return updateTemplate(this.t(), p);
  }

  /** A new template's id follows its name until it is typed itself. */
  protected setName(name: string): void {
    const t = this.t();
    const follows = this.ed.isNew() && str(t.id) === slugId(str(t.name));
    const id = follows ? slugId(name) : '';
    this.ed.apply(updateTemplate(t, id ? { name, id } : { name }));
  }

  protected mergeBy(id: string): void {
    this.ed.apply(setMergeBy(this.t(), id || undefined));
  }

  protected integrate(p: Partial<Integration>): void {
    this.ed.apply(updateIntegration(this.t(), p));
  }

  /** Who approves a goal's plan (`plan`), gives its final verdict
   * (`finish`) or grants a role the lead asks for (`roles`): what a
   * template that says nothing means is left out (`DEFAULT_APPROVERS`),
   * and so is `approvals` once it keeps nothing else. */
  protected setApproval(key: keyof Approvals, v: string): void {
    const a = this.t().approvals;
    const rest: Record<string, unknown> = a && typeof a === 'object' ? { ...a } : {};
    delete rest[key];
    const approvals = v !== DEFAULT_APPROVERS[key] ? { ...rest, [key]: v } : rest;
    this.ed.apply(
      updateTemplate(this.t(), {
        approvals: Object.keys(approvals).length ? approvals : undefined,
      }),
    );
  }

  /** Who runs the gate: Mother Claude (`auto`), or the lead (the default,
   * left out; its time limit goes with it). */
  protected setRunner(v: string): void {
    this.integrate(
      v === 'auto' ? { gateRunner: 'auto' } : { gateRunner: undefined, gateMinutes: undefined },
    );
  }

  protected newCheck(): void {
    this.ed.apply(addCheck(this.t()));
  }

  protected setCheck(n: number, patch: Partial<Check>): void {
    this.ed.apply(updateCheck(this.t(), n, patch));
  }

  /** On a goal's whole change: in the home folder, for no class; only
   * such a one brings files back. */
  protected setWhole(n: number, on: boolean): void {
    this.setCheck(
      n,
      on
        ? { whole: true, folder: undefined, classes: undefined }
        : { whole: undefined, artifacts: undefined },
    );
  }

  protected setFiles(n: number, text: string): void {
    const list = parseGlobs(text);
    this.setCheck(n, { artifacts: list.length ? list : undefined });
  }

  /** It names a computer that is neither paired nor a system. */
  protected unknownMachine(c: Check): boolean {
    const m = str(c.machine);
    const offered = this.oses.includes(m) || this.open().some((o) => o.spec === m);
    return !!m && !offered && !this.ed.peers().some((p) => p.name === m);
  }

  /** "any Windows computer". */
  protected where(os: string): string {
    return machineWords(os);
  }

  protected toggleCheckClass(n: number, c: Check, k: string, on: boolean): void {
    const now = strs(c.classes);
    const list = on ? [...now.filter((x) => x !== k), k] : now.filter((x) => x !== k);
    this.setCheck(n, { classes: list.length ? list : undefined });
  }

  protected setGlobs(n: number, text: string): void {
    const list = parseGlobs(text);
    this.setCheck(n, { paths: list.length ? list : undefined });
  }

  protected setCheckMinutes(n: number, v: string): void {
    const m = v.trim() === '' ? NaN : Number(v);
    this.setCheck(n, { minutes: Number.isFinite(m) ? Math.round(m) : undefined });
  }

  /** Remove check `n`, asking first when it has a command. */
  protected dropCheck(n: number): void {
    const c = this.checks()[n];
    if (str(c?.cmd).trim() && !confirm(tr('Remove the check {id}?', { id: str(c?.id) }))) return;
    this.ed.apply(removeCheck(this.t(), n));
  }

  protected className(c: string): string {
    return taskClassLabel(c);
  }

  /** Globs as typed: one per line. */
  protected globsText(v: unknown): string {
    return strs(v).join('\n');
  }

  protected setGateMinutes(v: string): void {
    const n = v.trim() === '' ? NaN : Number(v);
    this.integrate({ gateMinutes: Number.isFinite(n) ? Math.round(n) : undefined });
  }

  /** What the lead does with a goal's work: kept on the branch (the
   * default, left out, and no target with it), merged or a pull request. */
  protected setFinish(v: string): void {
    this.integrate(
      v === 'merge' || v === 'pr'
        ? { finish: v }
        : { finish: v === 'handOver' ? v : undefined, target: undefined },
    );
  }

  /** The first review stage — by a worker that changes nothing, else the
   * lead — and the review node selected. */
  protected addReview(): void {
    const t = this.t();
    const reader = rolesOf(t).find((r) => r.lead !== true && r.readOnly === true);
    this.ed.apply(addStage(t, reader?.id ?? 'lead'));
    this.ed.select({ kind: 'review' });
  }

  protected setIdle(v: string): void {
    const n = v.trim() === '' ? NaN : Number(v);
    this.ed.apply(
      updateTemplate(this.t(), { idleStopMinutes: Number.isFinite(n) ? Math.round(n) : undefined }),
    );
  }

  protected setNote(note: string): void {
    const h = this.handoff();
    if (h) this.ed.apply(setHandoffNote(this.t(), h.from, h.to, note));
  }
}
