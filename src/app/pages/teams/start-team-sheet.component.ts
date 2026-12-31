import {
  Component,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { AccountsService } from '../../core/accounts.service';
import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { ModelChoice, choiceLabel } from '../../core/capacity';
import { effortsFor } from '../../core/chatgpt';
import { ChatGptPlace, ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { ChatGptService } from '../../core/chatgpt.service';
import { needsOf, openChoices } from '../../core/computers';
import { DefaultsService } from '../../core/defaults.service';
import { FolderPickerService } from '../../core/folder-picker.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineScopes } from '../../core/machine-scope';
import { PeerMachine } from '../../core/machines';
import {
  chatGptModelProblem,
  claudeEfforts,
  claudeModelProblem,
  modelNow,
  withEffort,
} from '../../core/model-options';
import { ProjectInfo } from '../../core/models';
import { neverRisk } from '../../core/permission-rules';
import { folderAbove, folderExample, folderPathProblem, samePath } from '../../core/paths';
import { storageGet, storageSet } from '../../core/platform';
import { ResourcesService } from '../../core/resources.service';
import { RoleChosen, RoleModels, byRules, runsWords } from '../../core/role-models';
import { TeamTool } from '../../core/team-tools';
import {
  Approver,
  FolderBinding,
  FolderSlot,
  PROJECT_NAME_MAX,
  ROLE_MODES,
  RoleDef,
  RoleOverride,
  RoleRunner,
  TeamSource,
  TeamTemplate,
  TeamView,
  TemplateEntry,
  TemplateExample,
  applyOverrides,
  asChosen,
  asSources,
  byChatGpt,
  finalReviewWords,
  giveTo,
  prefersChatGpt,
  settleRole,
  machineWords,
  needsDangerous,
  projectNameProblem,
  runsGateUnasked,
  sourcesCross,
  templateGroups,
  templateJson,
} from '../../core/teams';
import {
  CheckComputer,
  ChecksAsk,
  KnownComputers,
  checksElsewhere,
  computersFor,
} from '../../core/team-checks';
import { TemplateRoutine } from '../../core/routines';
import { repeatText } from '../../core/schedules';
import { ModelSelectComponent } from '../../shared/model-select.component';
import { SheetComponent } from '../../shared/sheet.component';
import { resetClock } from '../../shared/util';
import { ChecksAskComponent } from './checks-ask.component';
import { SessionChoiceComponent } from './session-choice.component';
import { ToolChoiceComponent } from './tool-choice.component';
import { LinkPreset, StartLinkComponent } from './start-link.component';
import { TeamJourneyComponent } from './team-journey.component';
import { StartingTeam } from './template-editor';
import { TeamDraft, TemplateSheetComponent } from './template-sheet.component';

/** What *Start a team* opens with: a template, and a brief to give its
 * lead (an example's). */
export interface StartPreset {
  template: string;
  brief?: string;
  /** The team it is to work for. */
  link?: LinkPreset;
}

/** Whether each template's last team was to spread its workers, by the
 * template's id. */
const SPREAD_KEY = 'mc.teams.spread';

/** Typing pauses this long before the server is asked who runs the roles. */
const ASK_AFTER_MS = 300;

/** A template as it is changed for this team alone, and what the sheet had
 * before that. */
interface Adapted {
  template: TeamTemplate;
  before: {
    overrides: Record<string, RoleOverride>;
    plan: Approver;
    finish: Approver;
    routines: number[];
  };
}

function spreadBefore(): Record<string, boolean> {
  try {
    const kept: unknown = JSON.parse(storageGet(SPREAD_KEY) ?? '{}');
    return kept && typeof kept === 'object' ? (kept as Record<string, boolean>) : {};
  } catch {
    return {};
  }
}

/** Start a team: a template on a project — a known one, any folder of the
 * desktop, or a new one made here; for a team that works for another, a
 * copy of that one's (`StartLinkComponent`) — the template's other folders (on this
 * computer or a paired one), an account, the lead's brief (one of the
 * template's examples, if you like) and per-role changes, an account per
 * role and who runs it (Claude or ChatGPT, wherever it is) among them, each
 * role with what it would really run with. *Change more for this team* opens
 * the whole template for this one team. *How this team works* walks a task
 * through the team as the choices made here run it. */
@Component({
  selector: 'mc-start-team-sheet',
  imports: [
    ChecksAskComponent,
    FormsModule,
    ModelSelectComponent,
    SessionChoiceComponent,
    ToolChoiceComponent,
    SheetComponent,
    StartLinkComponent,
    TeamJourneyComponent,
    TemplateSheetComponent,
    TPipe,
  ],
  template: `
    <mc-sheet [open]="open()" [title]="'Start a team' | t" (closed)="closed.emit()">
      <form class="stack form" (ngSubmit)="start()">
        @if (leaders().length) {
          <mc-start-link
            [leaders]="leaders()"
            [preset]="preset()?.link ?? null"
            (template)="useTemplate($event)"
          />
        }
        @if (!inCopy()) {
          <label class="field">
            <span class="field-label">{{ 'Project' | t }}</span>
            <select name="project" [ngModel]="known()" (ngModelChange)="project.set($event)">
              <option value="" disabled>{{ 'Choose a project…' | t }}</option>
              @for (p of projects(); track p.path) {
                <option [value]="p.path">{{ p.name }} — {{ p.path }}</option>
              }
            </select>
            <span class="field-hint">{{
              'A folder Claude Code has worked in (or trusted).' | t
            }}</span>
          </label>
          @if (auth.isDesktop()) {
            <div class="field">
              <label class="field-label" for="team-project-path">{{
                'Or any folder on this {computer}' | t: { computer: computer() }
              }}</label>
              <div class="path-row">
                <input
                  id="team-project-path"
                  name="projectPath"
                  [placeholder]="example()"
                  spellcheck="false"
                  autocapitalize="off"
                  [ngModel]="project()"
                  (ngModelChange)="project.set($event)"
                />
                @if (picker.available()) {
                  <button class="btn" type="button" (click)="chooseProject()">
                    {{ 'Choose…' | t }}
                  </button>
                }
                <button
                  class="btn"
                  type="button"
                  [attr.aria-expanded]="newOpen()"
                  (click)="toggleNew()"
                >
                  {{ 'New project…' | t }}
                </button>
              </div>
              @if (made() && samePath(made(), project())) {
                <span class="field-hint">{{
                  'Made {folder}: a git repository with a first, empty commit.'
                    | t: { folder: made() }
                }}</span>
              }
            </div>
            @if (newOpen()) {
              <fieldset class="box new-project">
                <legend class="field-label">{{ 'New project' | t }}</legend>
                <div class="field">
                  <label class="field-hint" for="team-new-parent">{{ 'In the folder' | t }}</label>
                  <div class="path-row">
                    <input
                      id="team-new-parent"
                      name="newParent"
                      [placeholder]="parentExample()"
                      spellcheck="false"
                      autocapitalize="off"
                      [ngModel]="newParent()"
                      (ngModelChange)="newParent.set($event)"
                    />
                    @if (picker.available()) {
                      <button class="btn" type="button" (click)="chooseParent()">
                        {{ 'Choose…' | t }}
                      </button>
                    }
                  </div>
                </div>
                <label class="field">
                  <span class="field-hint">{{ 'Name' | t }}</span>
                  <input
                    name="newName"
                    spellcheck="false"
                    autocapitalize="off"
                    [maxlength]="nameMax"
                    [ngModel]="newName()"
                    (ngModelChange)="newName.set($event)"
                  />
                </label>
                @if (newProblem(); as why) {
                  <p class="field-hint problem">{{ why }}</p>
                }
                @if (makeError()) {
                  <p class="notice error" role="alert">{{ makeError() }}</p>
                }
                <p class="field-hint">
                  {{
                    'Mother Claude makes the folder there: a git repository with a first, empty commit, which a role’s worktree starts from.'
                      | t
                  }}
                </p>
                <div class="row">
                  <span class="spacer"></span>
                  <button class="btn" type="button" [disabled]="!canMake()" (click)="makeProject()">
                    {{ making() ? ('Making…' | t) : ('Make the folder' | t) }}
                  </button>
                </div>
              </fieldset>
            }
          }
        }

        <label class="field">
          <span class="field-label">{{ 'Template' | t }}</span>
          <select
            name="template"
            [ngModel]="templateId()"
            (ngModelChange)="templateId.set($event); overrides.set({}); folders.set({})"
          >
            @for (g of groups(); track g.key) {
              <optgroup [label]="g.label">
                @for (t of g.templates; track t.id) {
                  <option [value]="t.id">{{ t.name }}</option>
                }
              </optgroup>
            }
          </select>
          @if (template(); as t) {
            @if (t.description) {
              <span class="field-hint">{{ t.description }}</span>
            }
          }
        </label>
        @if (template(); as t) {
          <details class="how">
            <summary>{{ 'How this team works' | t }}</summary>
            <mc-team-journey
              [template]="walked() ?? t"
              [plan]="approver()"
              [finish]="finisher()"
              [leader]="leader()"
            />
          </details>
          <div class="adapt" [class.on]="!!adapted()">
            <div class="row">
              @if (adapted()) {
                <strong class="small">{{ 'Changed for this team' | t }}</strong>
                <span class="spacer"></span>
              }
              <button class="btn small" type="button" name="adapt" (click)="adapt()">
                {{ adapted() ? ('Change more…' | t) : ('Change more for this team…' | t) }}
              </button>
              @if (adapted()) {
                <button class="btn small" type="button" name="undo-adapt" (click)="undoAdapt()">
                  {{ 'Undo the changes' | t }}
                </button>
              }
            </div>
            <span class="field-hint">{{
              'Its roles and their instructions, reviews, checks, budgets and more, for this one team. The template stays as it is.'
                | t
            }}</span>
          </div>
        }

        @if (slots().length) {
          <fieldset class="box">
            <legend class="field-label">{{ 'Folders' | t }}</legend>
            <p class="field-hint">
              {{
                'Besides the project, this template works in these folders: say where each one is.'
                  | t
              }}
            </p>
            @for (s of slots(); track s.id) {
              <div class="slot">
                <div class="row">
                  <strong>{{ s.title }}</strong>
                  @if (s.optional) {
                    <span class="badge">{{ 'optional' | t }}</span>
                  }
                  @if (slotRoles(s); as who) {
                    <span class="muted small">{{ who }}</span>
                  }
                </div>
                @if (s.description) {
                  <span class="field-hint">{{ s.description }}</span>
                }
                <div class="grid">
                  @if (peers().length) {
                    <label class="field">
                      <span class="field-hint">{{ 'Computer' | t }}</span>
                      <select
                        [name]="'where-' + s.id"
                        [attr.name]="'where-' + s.id"
                        [ngModel]="folders()[s.id]?.machine ?? ''"
                        (ngModelChange)="setFolderMachine(s.id, $event)"
                      >
                        <option value="">
                          {{ 'This {computer}' | t: { computer: computer() } }}
                        </option>
                        @for (p of peers(); track p.id) {
                          <option [value]="p.id">{{ p.name }}</option>
                        }
                      </select>
                    </label>
                  }
                  <div class="field wide">
                    <label class="field-hint" [for]="'team-folder-' + s.id">{{
                      'Folder' | t
                    }}</label>
                    <div class="path-row">
                      <input
                        [id]="'team-folder-' + s.id"
                        [name]="'folder-' + s.id"
                        [attr.name]="'folder-' + s.id"
                        [attr.list]="'team-folders-' + s.id"
                        spellcheck="false"
                        autocapitalize="off"
                        [placeholder]="
                          s.optional ? ('Leave it empty to go without it' | t) : example()
                        "
                        [ngModel]="folders()[s.id]?.path ?? ''"
                        (ngModelChange)="setFolderPath(s.id, $event)"
                      />
                      @if (picker.available() && !folders()[s.id]?.machine) {
                        <button class="btn" type="button" (click)="chooseFolder(s.id)">
                          {{ 'Choose…' | t }}
                        </button>
                      }
                    </div>
                    <datalist [id]="'team-folders-' + s.id">
                      @for (path of slotChoices(s.id); track path) {
                        <option [value]="path"></option>
                      }
                    </datalist>
                  </div>
                </div>
              </div>
            }
          </fieldset>
        }

        @if (accounts.multi()) {
          <label class="field">
            <span class="field-label">{{ 'Account' | t }}</span>
            <select name="account" [ngModel]="account()" (ngModelChange)="account.set($event)">
              <option value="">{{ "The project's account" | t }}</option>
              @for (a of accounts.list(); track a.id) {
                <option [value]="a.id">{{ a.name }}</option>
              }
            </select>
          </label>
        }

        <div class="field">
          <label class="field-label" for="team-brief">{{
            'Brief for the lead (optional)' | t
          }}</label>
          @if (examples().length) {
            <div class="examples">
              <span class="field-hint">{{ 'Start from an example:' | t }}</span>
              @for (x of examples(); track $index) {
                <button
                  class="btn small"
                  type="button"
                  name="example"
                  [attr.aria-pressed]="chosen() === x"
                  (click)="useExample(x)"
                >
                  {{ x.title }}
                </button>
              }
            </div>
          }
          <textarea
            id="team-brief"
            name="brief"
            rows="4"
            [placeholder]="'What should the team build?' | t"
            [ngModel]="brief()"
            (ngModelChange)="brief.set($event)"
          ></textarea>
          <span class="field-hint">{{
            leader()
              ? ('Leave it empty: the lead of {team} gives it its goals. A brief of yours is one more, which you answer for.'
                | t: { team: leader()!.label })
              : ("The lead's first message. Without one it waits quietly." | t)
          }}</span>
          @if (chosen(); as x) {
            @if (x.setup) {
              <p class="example-note">
                <strong>{{ 'Before you start:' | t }}</strong> {{ x.setup }}
              </p>
            }
            @if (x.outcome) {
              <p class="example-note">
                <strong>{{ 'What comes out:' | t }}</strong> {{ x.outcome }}
              </p>
            }
          }
        </div>

        <details class="how asks" [open]="sources().length > 0">
          <summary>{{ 'Sessions it may ask' | t }}</summary>
          <div class="stack">
            <span class="field-hint">
              {{
                'One that knows the product or the project, for example. Its roles read what it said and ask it when they need a fact, and you are not asked each time. The session stays as it is.'
                  | t
              }}
              @switch (crosses()) {
                @case ('answers') {
                  {{ 'What they answer reaches ChatGPT too, so it goes to OpenAI.' | t }}
                }
                @case ('questions') {
                  {{ 'What a role asks a ChatGPT conversation goes to OpenAI.' | t }}
                }
              }
            </span>
            <mc-session-choice [(chosen)]="sources" />
          </div>
        </details>

        @if (tools().length) {
          <details class="how tools" open>
            <summary>
              {{ 'Tools of other apps' | t }}
              <span class="small muted">{{
                '{n} of {all} run without asking you'
                  | t: { n: allowedTools().length, all: tools().length }
              }}</span>
            </summary>
            <div class="stack">
              <span class="field-hint">
                {{
                  'This template names tools of your own MCP servers. Tick what its roles may use without asking you each time. Everything else asks at each call, and so does a call that names a place Mother Claude guards, such as Claude Code’s settings.'
                    | t
                }}
              </span>
              <mc-tool-choice
                [tools]="tools()"
                [titles]="toolTitles()"
                [may]="auth.canDangerous()"
                [unprompted]="unprompted()"
                [(allowed)]="ticked"
              />
            </div>
          </details>
        }

        <fieldset class="care">
          <legend class="field-label">{{ 'How careful' | t }}</legend>
          <div class="row">
            <label class="check">
              <input
                type="radio"
                name="care"
                value="usual"
                [checked]="!quick()"
                (change)="quick.set(false)"
              />
              <span>{{ 'Its usual care' | t }}</span>
            </label>
            <label class="check">
              <input
                type="radio"
                name="care"
                value="quick"
                [checked]="quick()"
                (change)="quick.set(true)"
              />
              <span>{{ 'A first version soon' | t }}</span>
            </label>
          </div>
          <span class="field-hint">{{
            quick()
              ? ('For something to try first. Nobody reviews each task: the whole is reviewed once, at the end. Everyone takes the simplest way that works, at high effort at most unless you choose more for a role, and names small flaws instead of fixing them. You can change this while the team runs.'
                | t)
              : ('Each finished task goes through the reviews of the template before the next one builds on it. Models and effort are as you choose below, else as your model rules say.'
                | t)
          }}</span>
        </fieldset>

        @if (!leader()) {
          <fieldset class="approver">
            <legend class="field-label">{{ "Each goal's plan" | t }}</legend>
            <div class="row">
              <label class="check">
                <input
                  type="radio"
                  name="plan-approver"
                  value="user"
                  [checked]="approver() === 'user'"
                  (change)="approver.set('user')"
                />
                <span>{{ 'Ask me' | t }}</span>
              </label>
              <label class="check">
                <input
                  type="radio"
                  name="plan-approver"
                  value="lead"
                  [checked]="approver() === 'lead'"
                  (change)="approver.set('lead')"
                />
                <span>{{ 'Go ahead' | t }}</span>
              </label>
            </div>
            <span class="field-hint">{{
              approver() === 'user'
                ? ('The lead writes each goal’s plan and its tasks, which wait until you approve the plan here or on your phone.'
                  | t)
                : ('The lead writes each goal’s plan and its tasks, and sets them going itself.'
                  | t)
            }}</span>
          </fieldset>

          <fieldset class="approver">
            <legend class="field-label">{{ "Each goal's final review" | t }}</legend>
            <div class="row">
              <label class="check">
                <input
                  type="radio"
                  name="finish-approver"
                  value="user"
                  [checked]="finisher() === 'user'"
                  (change)="finisher.set('user')"
                />
                <span>{{ 'Ask me' | t }}</span>
              </label>
              <label class="check">
                <input
                  type="radio"
                  name="finish-approver"
                  value="lead"
                  [checked]="finisher() === 'lead'"
                  (change)="finisher.set('lead')"
                />
                <span>{{ 'Go ahead' | t }}</span>
              </label>
            </div>
            <span class="field-hint">{{ finishHint() }}</span>
          </fieldset>
        }

        @if (template()?.routines?.length) {
          <fieldset class="routines">
            <legend class="field-label">{{ 'Routines' | t }}</legend>
            <span class="field-hint">{{
              'The template comes with these. The ones you tick file their tasks on the board at their times, as the team’s own: you can change or remove them later.'
                | t
            }}</span>
            @for (r of template()!.routines!; track $index) {
              <label class="check routine-offer" [attr.data-routine]="$index">
                <input
                  type="checkbox"
                  name="routine"
                  [checked]="picked().includes($index)"
                  (change)="pick($index, $any($event.target).checked)"
                />
                <span>
                  <strong>{{ r.task.title }}</strong> · {{ repeatWords(r) }}
                  @if (r.task.role) {
                    · {{ roleTitle(r.task.role) }}
                  }
                  @if (routineRuns(r); as own) {
                    · {{ 'runs with {choice}' | t: { choice: own } }}
                  }
                </span>
              </label>
            }
          </fieldset>
        }

        @if (template(); as t) {
          <fieldset class="roles">
            <legend class="field-label">{{ 'Roles' | t }}</legend>
            @if (claudes().length > 1) {
              <div class="role all" data-all-roles>
                <strong>{{ 'All roles' | t }}</strong>
                <span class="field-hint">{{
                  'Sets every role Claude runs. Each can still be changed below.' | t
                }}</span>
                <div class="grid">
                  <label class="field model">
                    <span class="field-hint">{{ 'Model' | t }}</span>
                    <mc-model-select
                      [name]="'model-all'"
                      assistant="claude"
                      [value]="same('model') === mixed ? '' : same('model')"
                      [none]="'Each role’s own' | t"
                      [mixed]="same('model') === mixed ? ('Different' | t) : ''"
                      [account]="teamAccount()"
                      (picked)="setAll('model', $event)"
                    />
                  </label>
                  <label class="field">
                    <span class="field-hint">{{ 'Effort' | t }}</span>
                    <select
                      name="effort-all"
                      [ngModel]="same('effort')"
                      (ngModelChange)="setAll('effort', $event)"
                    >
                      @if (same('effort') === mixed) {
                        <option [value]="mixed" disabled>{{ 'Different' | t }}</option>
                      }
                      <option value="">{{ 'Each role’s own' | t }}</option>
                      @for (e of sharedEfforts(); track e) {
                        <option [value]="e">{{ e }}</option>
                      }
                    </select>
                  </label>
                  <label class="field">
                    <span class="field-hint">{{ 'Permission mode' | t }}</span>
                    <select
                      name="mode-all"
                      [ngModel]="same('permissionMode')"
                      (ngModelChange)="setAll('permissionMode', $event)"
                    >
                      @if (same('permissionMode') === mixed) {
                        <option [value]="mixed" disabled>{{ 'Different' | t }}</option>
                      }
                      <option value="">{{ 'Each role’s own' | t }}</option>
                      @for (m of modes; track m) {
                        <option [value]="m">{{ m }}</option>
                      }
                    </select>
                  </label>
                </div>
              </div>
            }
            @for (r of effective(); track r.id) {
              <div class="role" [attr.data-role]="r.id">
                <div class="row">
                  <strong>{{ r.title }}</strong>
                  @if (r.lead) {
                    <span class="badge accent">{{ 'lead' | t }}</span>
                  }
                  @if (chatGpts(r)) {
                    <span class="badge" [title]="'ChatGPT runs it' | t">ChatGPT</span>
                  }
                  @if (r.worktree) {
                    <span class="badge">{{ 'worktree' | t }}</span>
                  }
                  @if (r.readOnly) {
                    <span class="badge">{{ 'read-only' | t }}</span>
                  }
                  @if (slotTitle(r); as folder) {
                    <span class="muted small">{{ 'works in {folder}' | t: { folder } }}</span>
                  }
                </div>
                @if (runsWith(r); as line) {
                  <span class="field-hint" data-role="runs-with">{{ line }}</span>
                }
                <div class="grid">
                  @if (!r.lead && (places.any() || chatGpts(r) || overrides()[r.id]?.assistant)) {
                    <label class="field">
                      <span class="field-hint">{{ 'Run by' | t }}</span>
                      <select
                        [name]="'runner-' + r.id"
                        [attr.name]="'runner-' + r.id"
                        [ngModel]="chatGpts(r) ? 'chatgpt' : 'claude'"
                        (ngModelChange)="setRunner(r.id, $event)"
                      >
                        <option value="claude">Claude</option>
                        <option value="chatgpt">ChatGPT</option>
                      </select>
                    </label>
                  }
                  <label class="field model">
                    <span class="field-hint">{{ 'Model' | t }}</span>
                    <mc-model-select
                      [name]="'model-' + r.id"
                      [assistant]="chatGpts(r) ? 'chatgpt' : 'claude'"
                      [value]="overrides()[r.id]?.model ?? ''"
                      [none]="templateModel(r)"
                      [account]="accountOf(r)"
                      [chatGpt]="chatGptOf(r)"
                      (picked)="setModel(r, $event)"
                    />
                    @if (modelProblem(r); as why) {
                      <span class="error-text small">{{ why }}</span>
                    }
                  </label>
                  <label class="field">
                    <span class="field-hint">{{ 'Effort' | t }}</span>
                    <select
                      [name]="'effort-' + r.id"
                      [attr.name]="'effort-' + r.id"
                      [ngModel]="overrides()[r.id]?.effort ?? ''"
                      (ngModelChange)="set(r.id, 'effort', $event)"
                    >
                      <option value="">{{ templateEffort(r) }}</option>
                      @for (e of offeredEfforts(r); track e) {
                        <option [value]="e">{{ e }}</option>
                      }
                    </select>
                  </label>
                  @if (!chatGpts(r)) {
                    <label class="field">
                      <span class="field-hint">{{ 'Permission mode' | t }}</span>
                      <select
                        [name]="'mode-' + r.id"
                        [attr.name]="'mode-' + r.id"
                        [ngModel]="overrides()[r.id]?.permissionMode ?? ''"
                        (ngModelChange)="set(r.id, 'permissionMode', $event)"
                      >
                        <option value="">{{ offered(r).permissionMode || ('default' | t) }}</option>
                        @for (m of modes; track m) {
                          <option [value]="m">{{ m }}</option>
                        }
                      </select>
                    </label>
                  }
                  @if (!r.lead && (peers().length || offered(r).machine)) {
                    <label class="field wide">
                      <span class="field-hint">{{ 'Computer' | t }}</span>
                      <select
                        [name]="'machine-' + r.id"
                        [attr.name]="'machine-' + r.id"
                        [ngModel]="machineChoice(r.id)"
                        (ngModelChange)="setMachine(r.id, $event)"
                      >
                        <option value="">{{ templateMachine(offered(r)) }}</option>
                        @if (offered(r).machine || chatGpts(r) || goesAnywhere(r)) {
                          <option [value]="HERE">
                            {{ 'This {computer}' | t: { computer: computer() } }}
                          </option>
                        }
                        @for (p of peers(); track p.id) {
                          <option [value]="p.name">{{ p.name }}</option>
                        }
                        @for (os of oses(); track os.spec) {
                          <option [value]="os.spec">{{ os.label }}</option>
                        }
                        @if (!chatGpts(r)) {
                          <optgroup [label]="'Where there is room' | t">
                            @for (o of anywhere(); track o.spec) {
                              <option [value]="o.spec">{{ o.label }}</option>
                            }
                          </optgroup>
                        }
                      </select>
                    </label>
                  }
                </div>
                <label class="check">
                  <input
                    type="checkbox"
                    [name]="'autostart-' + r.id"
                    [attr.name]="'autostart-' + r.id"
                    [ngModel]="!!r.autostart"
                    (ngModelChange)="setAutostart(r.id, $event, !!offered(r).autostart)"
                  />
                  <span>{{ 'Start with the team' | t }}</span>
                </label>
              </div>
            }
            @if (others()) {
              <label class="check">
                <input
                  type="checkbox"
                  name="spread"
                  [checked]="spread()"
                  (change)="setSpread($any($event.target).checked)"
                />
                <span>{{ 'Spread its workers over your computers' | t }}</span>
              </label>
              <span class="field-hint">{{
                'Each one that names no computer runs where there is most room as it first starts, and stays there. The lead stays on this {computer}.'
                  | t: { computer: computer() }
              }}</span>
            }
            @if (accounts.multi()) {
              <details class="advanced" [open]="ownAccounts()">
                <summary class="field-hint">{{ 'Advanced' | t }}</summary>
                <p class="field-hint">
                  {{
                    "A role may run under another account than the team's: its conversations and its usage are that account's."
                      | t
                  }}
                </p>
                <div class="grid">
                  @for (r of claudes(); track r.id) {
                    <label class="field">
                      <span class="field-hint">{{ '{role}: account' | t: { role: r.title } }}</span>
                      <select
                        [name]="'account-' + r.id"
                        [attr.name]="'account-' + r.id"
                        [ngModel]="overrides()[r.id]?.account ?? ''"
                        (ngModelChange)="set(r.id, 'account', $event)"
                      >
                        <option value="">{{ "The team's account" | t }}</option>
                        @for (a of accounts.list(); track a.id) {
                          <option [value]="a.id">{{ a.name }}</option>
                        }
                      </select>
                    </label>
                  }
                </div>
              </details>
            }
          </fieldset>
        }

        @if (checkRows().length) {
          <fieldset class="box checks-on">
            <legend class="field-label">{{ 'Where its checks run' | t }}</legend>
            <p class="field-hint">
              {{
                'Mother Claude runs them itself, there in a folder of its own at the code under test, once that computer gave this one its Run permission. While it is off they wait.'
                  | t
              }}
            </p>
            @for (c of checkRows(); track c.id) {
              <div class="slot" [attr.data-check]="c.id">
                <div class="small">
                  <strong>{{ c.name }}</strong>{{ ' ' }}<span class="mono wrap">{{ c.cmd }}</span>
                </div>
                @if (c.choices.length > 1) {
                  <select
                    [name]="'check-on-' + c.id"
                    [attr.aria-label]="'Computer for {check}' | t: { check: c.name }"
                    (change)="setCheckMachine(c.id, $any($event.target).value)"
                  >
                    @if (!c.picked) {
                      <option value="" selected>{{ 'Choose a computer' | t }}</option>
                    }
                    @for (m of c.choices; track m.id) {
                      <option [value]="m.id" [selected]="c.picked === m.id">
                        {{ computerWords(m) }}
                      </option>
                    }
                  </select>
                } @else if (c.choices.length) {
                  <span class="small">{{ computerWords(c.choices[0]) }}</span>
                } @else {
                  <span class="problem small">{{
                    'It names {computer}, and none is paired with this one: pair it in Computers first.'
                      | t: { computer: c.spec }
                  }}</span>
                }
              </div>
            }
          </fieldset>
        }

        @if (inPlace().length) {
          <p class="notice small">
            {{
              'A role whose folder is on another computer works there, in that folder, once that computer gave this one its Run permission. Its work stays there.'
                | t
            }}
          </p>
        }
        @if (missing().length) {
          <p class="field-hint">
            {{ 'Say where {folders} is to start the team.' | t: { folders: missing().join(', ') } }}
          </p>
        }

        @if (roomy()) {
          <p class="notice small" data-role="spread-says">
            {{
              'A role on another computer works on a copy of the project, once that computer gave this one its Run permission: its work comes back here as a branch. A computer without the project gets its code, with its history, into a folder of Mother Claude’s own.'
                | t
            }}
          </p>
        } @else if (remote().length) {
          <p class="notice small">
            {{
              'A role on another computer runs there, in a worktree of its own at this project’s code, once that computer gave this one its Run permission. Its work comes back here as a branch.'
                | t
            }}
          </p>
        }
        @if (theirs(); as roles) {
          <p class="notice small" data-role="chatgpt-says">
            {{
              'ChatGPT runs {roles}. What it reads there goes to OpenAI: its tasks, what the other roles write to it and the project’s files.'
                | t: { roles }
            }}
            {{ planWords() }}
          </p>
        }
        @if (dangerous()) {
          <div class="notice warn unprompted">
            <span>
              {{ 'A role runs without permission prompts.' | t }}
              @if (!auth.canDangerous()) {
                {{
                  'Only your {computer}, or a device allowed dangerous actions, can start this team.'
                    | t: { computer: computer() }
                }}
              }
            </span>
            @if (unprompted().length) {
              <label class="check">
                <input
                  type="checkbox"
                  name="unasked"
                  [checked]="unasked()"
                  [disabled]="!auth.canDangerous()"
                  (change)="unasked.set($any($event.target).checked)"
                />
                <span>{{ 'Never ask me, not even about dangerous actions' | t }}</span>
              </label>
              <span class="small">
                @if (unasked()) {
                  {{ risk() }}
                  {{ 'What touches Mother Claude’s own data always asks.' | t }}
                } @else {
                  {{
                    'Claude Code still asks such a role before a few risky commands, such as one that deletes a folder it can’t name for sure. When nobody answers in time, the role hears no.'
                      | t
                  }}
                }
              </span>
            }
          </div>
        }
        @if (gateUnasked() && !asks.command() && !asks.computer()) {
          <p class="notice warn">
            {{
              'Mother Claude runs this team’s gate itself after every task a worker finishes: you confirm its command before the team starts.'
                | t
            }}
            @if (!auth.canDangerous()) {
              {{
                'Only your {computer}, or a device allowed dangerous actions, can start this team.'
                  | t: { computer: computer() }
              }}
            }
          </p>
        }
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }
        <mc-checks-ask
          [ask]="asks"
          [label]="'Run it and start the team' | t"
          [busy]="busy()"
          (answered)="start($event)"
        />
        @if (!asks.command() && !asks.computer()) {
          <div class="row">
            <span class="spacer"></span>
            <button class="btn" type="button" (click)="closed.emit()">{{ 'Cancel' | t }}</button>
            <button class="btn primary" type="submit" [disabled]="!canStart()">
              {{
                copying()
                  ? ('Making the copy…' | t)
                  : busy()
                    ? ('Starting…' | t)
                    : ('Start the team' | t)
              }}
            </button>
          </div>
        }
      </form>
    </mc-sheet>
    <!-- (Beside the form: Enter in it would start the team.) -->
    @if (open() && adapting(); as draft) {
      <mc-template-sheet
        mode="start"
        [open]="true"
        [draft]="draft"
        (drafted)="takeDraft($event)"
        (closed)="adapting.set(null)"
      />
    }
  `,
  styles: [
    `
      .form {
        gap: 0.85rem;
      }
      .roles,
      .box {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.6rem 0.75rem;
        margin: 0;
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
        min-width: 0;
      }
      .role,
      .slot {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      /* What is set for all of them, above each by itself. */
      .role.all {
        padding-bottom: 0.75rem;
        border-bottom: 1px solid var(--border);
      }
      .box {
        gap: 0.6rem;
      }
      .box > p {
        margin: 0;
      }
      .path-row {
        display: flex;
        gap: 0.4rem;
        align-items: center;
        min-width: 0;
      }
      .path-row input {
        flex: 1;
        min-width: 0;
      }
      .wide {
        grid-column: 1 / -1;
      }
      .advanced summary {
        cursor: pointer;
      }
      .advanced {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
      }
      .problem {
        color: var(--danger, var(--error));
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(9rem, calc(50% - 0.25rem)), 1fr));
        gap: 0.5rem;
      }
      /* A model's id is read to its end: the version is there. */
      .grid .model {
        grid-column: span 2;
      }
      .check {
        display: inline-flex;
        gap: 0.4rem;
        align-items: center;
        font-size: 0.85rem;
      }
      .care,
      .approver {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        margin: 0;
        padding: 0;
        border: 0;
        min-width: 0;
      }
      .care .row,
      .approver .row {
        gap: 1rem;
      }
      .unprompted {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      .how {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.45rem 0.7rem;
      }
      .how > summary {
        cursor: pointer;
        font-weight: 600;
        font-size: 0.9rem;
      }
      .how[open] > summary {
        margin-bottom: 0.6rem;
      }
      .adapt {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
      }
      .adapt.on {
        padding: 0.5rem 0.7rem;
        border: 1px solid var(--accent);
        border-radius: var(--radius);
        background: var(--accent-soft);
      }
      .examples {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
        margin-bottom: 0.25rem;
      }
      .examples .btn[aria-pressed='true'] {
        border-color: var(--accent);
        background: var(--accent-soft);
      }
      .example-note {
        margin: 0.2rem 0 0;
        font-size: 0.85rem;
        line-height: 1.45;
      }
    `,
  ],
})
export class StartTeamSheetComponent {
  private api = inject(ApiService);
  private scopes = inject(MachineScopes);
  protected readonly auth = inject(AuthService);
  protected readonly accounts = inject(AccountsService);
  protected readonly picker = inject(FolderPickerService);
  protected readonly places = inject(ChatGptPlacesService);
  private readonly launchDefaults = inject(DefaultsService);
  private readonly resources = inject(ResourcesService);
  protected readonly samePath = samePath;
  protected readonly nameMax = PROJECT_NAME_MAX;

  readonly open = input(false);
  readonly templates = input<TemplateEntry[]>([]);
  /** A template, and a brief, to open with (else as it was left). */
  readonly preset = input<StartPreset | null>(null);
  readonly closed = output<void>();
  readonly started = output<TeamView>();

  protected readonly modes = ROLE_MODES;
  protected readonly chatGpts = byChatGpt;
  /** The desktop's computer in words ("Mac", "PC", "computer"). */
  protected readonly computer = computerNoun;
  protected readonly projects = signal<ProjectInfo[]>([]);
  protected readonly project = signal('');
  /** The known project the project is, if it is one; else the select
   * shows its prompt rather than nothing. */
  protected readonly known = computed(
    () => this.projects().find((p) => samePath(p.path, this.project()))?.path ?? '',
  );
  protected readonly templateId = signal('software-delivery');
  protected readonly account = signal('');
  protected readonly brief = signal('');
  /** Who approves a goal's plan in this team: the template's choice until
   * the person picks. */
  /** A first version soon, for this start: never remembered, as it leaves
   * reviews out. */
  protected readonly quick = linkedSignal({
    source: () => this.templateKey(),
    computation: () => false,
  });
  protected readonly approver = linkedSignal<Approver>(
    () => this.template()?.approvals?.plan ?? 'lead',
  );
  /** Who gives a goal's final verdict in this team: the template's choice
   * until the person picks. */
  protected readonly finisher = linkedSignal<Approver>(
    () => this.template()?.approvals?.finish ?? 'lead',
  );
  /** What the start asks first about the checks Mother Claude runs;
   * another template forgets it. */
  protected readonly asks = new ChecksAsk();
  /** The computers chosen for the checks that name one, by check; another
   * template forgets them. */
  protected readonly checkMachines = linkedSignal<string, Record<string, string>>({
    source: () => this.templateKey(),
    computation: () => ({}),
  });
  /** The template's routines the team is to keep, by their places in it:
   * none until the person ticks them, as each files tasks on its own. */
  protected readonly picked = linkedSignal<string, number[]>({
    source: () => this.templateKey(),
    computation: () => [],
  });
  protected readonly overrides = signal<Record<string, RoleOverride>>({});
  /** The sessions it may ask without a card. */
  protected readonly sources = signal<TeamSource[]>([]);
  /** The tools of other apps the template names, as the server last said of a
   * team started so; the ones ticked, by name. */
  private readonly asked = signal<{ template: string; tools: readonly TeamTool[] } | null>(null);
  protected readonly ticked = signal<readonly string[]>([]);
  protected readonly tools = computed<readonly TeamTool[]>(() => {
    const [t, asked] = [this.template(), this.asked()];
    return t && asked?.template === t.id ? asked.tools : [];
  });
  /** The ticked ones this template names. */
  protected readonly allowedTools = computed(() => {
    const named = this.tools().map((t) => t.tool);
    return this.ticked().filter((t) => named.includes(t));
  });
  /** The roles that run without permission prompts. */
  protected readonly unprompted = computed(() =>
    this.effective()
      .filter((r) => !byChatGpt(r) && r.permissionMode === 'bypassPermissions')
      .map((r) => r.id),
  );
  /** None of them is asked what Claude Code still asks: for this start only,
   * never remembered. */
  protected readonly unasked = linkedSignal({
    source: () => this.templateKey(),
    computation: () => false,
  });
  protected readonly risk = computed(neverRisk);
  /** What the roles Claude runs are called. */
  protected readonly toolTitles = computed(() =>
    Object.fromEntries(
      this.effective()
        .filter((r) => !byChatGpt(r))
        .map((r) => [r.id, r.title]),
    ),
  );
  /** What each role of a team started so would run with, as the server last
   * said of this template; null while it did not. */
  protected readonly models = linkedSignal<unknown, Record<string, RoleModels> | null>({
    source: () => this.named(),
    computation: () => null,
  });
  /** Where each of the template's folders is, by its id. */
  protected readonly folders = signal<Record<string, FolderBinding>>({});
  /** The paths of each paired computer's projects, once read (by its id). */
  protected readonly peerProjects = signal<Record<string, string[]>>({});
  /** The New project box: open, its parent folder and the name. */
  protected readonly newOpen = signal(false);
  protected readonly newParent = signal('');
  protected readonly newName = signal('');
  protected readonly making = signal(false);
  /** Why the folder was not made, shown in the box that asked for it. */
  protected readonly makeError = signal('');
  /** The project folder made here last. */
  protected readonly made = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** The running teams this one may work for: none that works for another
   * itself. */
  protected readonly leaders = signal<TeamView[]>([]);
  private readonly linked = viewChild(StartLinkComponent);
  /** The team it is started for: its goals come from there, so the start
   * asks nothing about them (the template's choices hold for your own). */
  protected readonly leader = computed(() => this.linked()?.journey() ?? null);
  /** It starts in a copy of the leading team's project, made as it does. */
  protected readonly inCopy = computed(() => !!this.linked()?.inCopy());
  protected readonly copying = signal(false);
  /** The paired computers a role may run on. */
  protected readonly peers = signal<PeerMachine[]>([]);
  /** Computers is on here, and another one is paired. */
  protected readonly others = signal(false);
  /** This computer, once the list was read. */
  protected readonly self = signal<KnownComputers['self'] | null>(null);
  /** The choice that runs a role here whatever its template names. */
  protected readonly HERE = '\u0000here';

  /** The template chosen, as it is saved. (Read again and the same, it is the
   * same: what was chosen for it stays.) */
  private readonly saved = computed(
    () => this.templates().find((t) => t.id === this.templateId()) ?? this.templates()[0],
    { equal: (a, b) => a === b || (!!a && !!b && templateJson(a) === templateJson(b)) },
  );
  /** … as it is changed for this team alone: until another one is chosen,
   * or this one is saved anew. */
  protected readonly adapted = linkedSignal<TemplateEntry | undefined, Adapted | null>({
    source: () => this.saved(),
    computation: () => null,
  });
  /** The template the team starts from. */
  protected readonly template = computed<TemplateEntry | undefined>(() => {
    const [saved, own] = [this.saved(), this.adapted()?.template];
    return saved && own ? { ...own, builtin: saved.builtin, report: saved.report } : saved;
  });
  /** Which one it is, whatever is changed in it. */
  private readonly templateKey = computed(() => this.template()?.id ?? '');
  /** How a request names it. */
  private readonly named = computed(() => {
    const own = this.adapted()?.template;
    return { template: this.saved()?.id ?? '', ...(own ? { adapted: own } : {}) };
  });
  /** The whole template, being changed for this team. */
  protected readonly adapting = signal<(TeamDraft & StartingTeam) | null>(null);
  /** The templates under their headings, as the Templates page lists them. */
  protected readonly groups = computed(() => templateGroups(this.templates()));
  /** The template's examples, to start the brief from. */
  protected readonly examples = computed<TemplateExample[]>(() => this.template()?.examples ?? []);
  /** The example the brief is, word for word: what it needs and gives. */
  protected readonly chosen = computed(() => {
    const brief = this.brief().trim();
    return brief ? (this.examples().find((x) => x.brief.trim() === brief) ?? null) : null;
  });
  /** `os:` choices for the OSes the paired computers run. */
  protected readonly oses = computed(() => {
    const seen = new Set(this.peers().map((p) => p.os));
    return (['windows', 'macos', 'linux'] as const)
      .filter((os) => seen.has(os))
      .map((os) => ({ spec: `os:${os}`, label: machineWords(`os:${os}`) }));
  });
  /** The template's folders besides the project. */
  protected readonly slots = computed<FolderSlot[]>(() => this.template()?.folders ?? []);
  /** The required folders nobody said where they are, by their titles. */
  protected readonly missing = computed(() =>
    this.slots()
      .filter((s) => !s.optional && !this.folders()[s.id]?.path?.trim())
      .map((s) => s.title),
  );
  /** The roles whose folder is on a paired computer: they work there. */
  protected readonly inPlace = computed(() =>
    (this.template()?.roles ?? []).filter(
      (r) => !!r.folder && !!this.folders()[r.folder]?.machine && !!this.folders()[r.folder]?.path,
    ),
  );
  /** The template's roles, each with somebody to run it: one that prefers
   * ChatGPT is its as the person said, else where a computer has it. */
  private readonly settled = computed(() =>
    (this.template()?.roles ?? []).map((r) => {
      const said = this.overrides()[r.id]?.assistant ?? this.who()[r.id];
      return settleRole(r, said ? said === 'chatgpt' : !!this.places.forRole());
    }),
  );
  /** Who the server says would run each role that prefers ChatGPT, where
   * its team works; none until it said so. */
  private readonly who = signal<Record<string, RoleRunner>>({});
  /** … as the choices made here have them. */
  protected readonly effective = computed(() => applyOverrides(this.settled(), this.overrides()));
  /** The template as *How this team works* walks through it. */
  protected readonly walked = computed(() => {
    const t = this.template();
    return t && asChosen({ ...t, roles: this.effective() }, this.overrides());
  });
  /** The ones Claude runs: they have an account. */
  protected readonly claudes = computed(() => this.effective().filter((r) => !byChatGpt(r)));
  /** The ones ChatGPT runs, by title. */
  protected readonly theirs = computed(() =>
    this.effective()
      .filter(byChatGpt)
      .map((r) => r.title)
      .join(', '),
  );
  /** What of the sessions it may ask goes to OpenAI. */
  protected readonly crosses = computed(() => sourcesCross(this.sources(), !!this.theirs()));
  /** Whose ChatGPT plan that uses, or that there is none to use: a sentence
   * for each computer they go to. */
  protected readonly planWords = computed(() => {
    const roles = this.effective().filter(byChatGpt);
    const at = new Map<string, { place: ChatGptPlace | null; roles: RoleDef[] }>();
    for (const r of roles) {
      const place = this.places.forRole(this.computerOf(r));
      const key = place ? place.machine : 'none';
      const one = at.get(key) ?? { place, roles: [] };
      one.roles.push(r);
      at.set(key, one);
    }
    const all = [...at.values()];
    const claude = !!this.places.at(null).view()?.fallback?.on;
    const words = (x: (typeof all)[number]) =>
      this.planOf(x.place, claude && !x.roles.every((r) => r.awaitsChatgpt));
    if (all.length === 1) return words(all[0]);
    return all.map((x) => `${x.roles.map((r) => r.title).join(', ')}: ${words(x)}`).join(' ');
  });
  /** A role has an account of its own. */
  protected readonly ownAccounts = computed(() =>
    Object.values(this.overrides()).some((o) => !!o.account),
  );
  /** An example folder in this computer's form. */
  protected readonly example = computed(() => folderExample(this.auth.hostOs(), 'project'));
  protected readonly parentExample = computed(() => folderExample(this.auth.hostOs(), 'projects'));
  /** Why the New project box cannot make its folder yet ('' when it can). */
  protected readonly newProblem = computed(() => {
    const parent = this.newParent().trim();
    const name = this.newName().trim();
    if (parent) {
      const why = folderPathProblem(parent, this.auth.hostOs(), { home: false });
      if (why) return why;
    }
    return name ? projectNameProblem(name) : '';
  });
  protected readonly canMake = computed(
    () =>
      !this.making() && !!this.newParent().trim() && !!this.newName().trim() && !this.newProblem(),
  );
  /** The roles that would run on another computer. */
  protected readonly remote = computed(() => {
    const away = !this.places.here() && !!this.places.elsewhere().length;
    return this.effective().filter(
      (r) => !r.lead && (!!r.machine?.trim() || (byChatGpt(r) && away)),
    );
  });
  /** Any of the person's computers, and one with each program some has. */
  protected readonly anywhere = computed(() => openChoices(this.resources.view()));
  /** What new teams do unless the person says otherwise; null: not known. */
  private readonly spreads = signal<boolean | null>(null);
  /** Its workers go where there is room: as said, else as this template's
   * last team here, else as set for new teams. */
  protected readonly spread = linkedSignal<boolean>(
    () => spreadBefore()[this.template()?.id ?? ''] ?? this.spreads() ?? false,
  );
  /** Some role may go to a computer that is chosen as it starts. */
  protected readonly roomy = computed(() => {
    const workers = this.effective().filter((r) => !r.lead && !byChatGpt(r));
    return workers.some((r) => !!needsOf(r.machine) || this.goesAnywhere(r));
  });
  protected readonly dangerous = computed(() => needsDangerous(this.effective()));
  /** Mother Claude runs its gate unasked: the start confirms the command,
   * and needs the dangerous right. */
  protected readonly gateUnasked = computed(() => {
    const t = this.template();
    return !!t && runsGateUnasked(t);
  });
  /** The checks that name a computer Mother Claude would run, each with
   * the ones it may run on and the one it does: this computer when it is
   * what the check names, else the only one paired that is. None until the
   * computers are known (the server settles it then). */
  protected readonly checkRows = computed(() => {
    const t = this.template();
    const self = this.self();
    if (!t || !self || !this.gateUnasked()) return [];
    const has = (id?: string) => this.resources.of(id)?.has;
    const all = { self, peers: this.peers(), has };
    return checksElsewhere(t.integration).map((c) => {
      const choices = computersFor(c.machine ?? '', all);
      const only = choices[0]?.here || choices.length === 1 ? choices[0].id : '';
      return {
        id: c.id,
        name: c.title?.trim() || c.id,
        cmd: c.cmd.trim(),
        spec: machineWords(c.machine),
        open: !!needsOf(c.machine),
        choices,
        picked: this.checkMachines()[c.id] ?? only,
      };
    });
  });
  protected readonly canStart = computed(
    () =>
      !this.busy() &&
      // (What none is known to have now, the server looks for again.)
      this.checkRows().every((c) => !!c.picked || (c.open && !c.choices.length)) &&
      (this.linked()?.ready() ?? true) &&
      (this.inCopy() || !!this.project().trim()) &&
      !!this.template() &&
      !this.missing().length &&
      !((this.dangerous() || this.gateUnasked()) && !this.auth.canDangerous()),
  );
  /** What the final review choice means for this template. */
  protected readonly finishHint = computed(() =>
    finalReviewWords(this.template(), this.finisher()),
  );

  constructor() {
    // Opened from a template or one of its examples: that template, and
    // the example's brief.
    effect(() => {
      const preset = this.preset();
      if (!this.open() || !preset) return;
      untracked(() => {
        this.useTemplate(preset.template);
        if (preset.brief !== undefined) this.brief.set(preset.brief);
      });
    });
    effect(() => {
      this.named();
      untracked(() => this.asks.clear());
    });
    // A role that goes to the other one as that becomes known (ChatGPT is
    // ready now): what was chosen for the one before goes, as by hand.
    const ran = new Map<string, boolean>();
    effect(() => {
      const [key, roles] = [this.templateKey(), this.effective()];
      untracked(() => {
        for (const r of roles) {
          const [at, now] = [`${key} ${r.id}`, byChatGpt(r)];
          const o = this.overrides()[r.id];
          if ((ran.get(at) ?? now) !== now && !o?.assistant) {
            for (const what of ['model', 'effort', 'permissionMode'] as const) {
              if (o?.[what]) this.set(r.id, what, '');
            }
          }
          ran.set(at, now);
        }
      });
    });
    // Who runs the roles that prefer ChatGPT, asked again as what it hangs
    // on changes: the project, the folders, their computers, a ChatGPT.
    effect((done) => {
      const t = this.template();
      if (!this.open() || !t?.roles.some(prefersChatGpt)) return;
      this.places.here();
      this.places.elsewhere();
      const machines = Object.entries(this.overrides())
        .filter(([, o]) => o.machine !== undefined)
        .map(([role, { machine }]) => [role, { machine }] as const);
      const ask = {
        ...this.named(),
        project: this.project().trim(),
        folders: this.folders(),
        overrides: Object.fromEntries(machines),
      };
      const timer = setTimeout(() => {
        this.api.teamAssistants(ask).then(
          (who) => this.who.set(who),
          // An older server: what is known here says it.
          () => this.who.set({}),
        );
      }, ASK_AFTER_MS);
      done(() => clearTimeout(timer));
    });
    // The tools of other apps it names, and whether their servers are there:
    // asked again as the project, an account or a computer changes.
    effect((done) => {
      const t = this.template();
      // (What was ticked is for the team that was being started.)
      if (!this.open()) return untracked(() => this.ticked.set([]));
      if (!t?.outsideTools?.length) return untracked(() => this.asked.set(null));
      const ask = {
        ...this.named(),
        project: this.project().trim(),
        ...(this.account() ? { account: this.account() } : {}),
        folders: this.folders(),
        overrides: this.overrides(),
        spread: this.others() && this.spread(),
      };
      const timer = setTimeout(() => {
        this.api.toolsBefore(ask).then(
          (tools) => this.asked.set({ template: t.id, tools }),
          // (Without an answer none is offered: each asks.)
          () => this.asked.set(null),
        );
      }, ASK_AFTER_MS);
      done(() => clearTimeout(timer));
    });
    // What each role would really run with, asked again as anything it hangs
    // on changes: what is chosen here, the project, an account, the pace.
    effect((done) => {
      if (!this.open() || !this.template()) return;
      const ask = {
        ...this.named(),
        project: this.project().trim(),
        ...(this.account() ? { account: this.account() } : {}),
        folders: this.folders(),
        overrides: this.overrides(),
        quick: this.quick(),
      };
      let current = true;
      const timer = setTimeout(() => {
        this.api.modelsBefore(ask).then(
          (models) => current && this.models.set(models),
          // (An older server does not say: nor does the sheet.)
          () => current && this.models.set(null),
        );
      }, ASK_AFTER_MS);
      done(() => {
        current = false;
        clearTimeout(timer);
      });
    });
    // What each computer has, kept up to date while the sheet shows it.
    effect((done) => {
      if (this.open()) done(this.resources.watch());
    });
    effect(() => {
      if (!this.open()) return;
      this.error.set('');
      void this.loadProjects();
      void this.loadPeers();
      void this.loadLeaders();
      untracked(() => {
        this.places.follow();
        void this.loadSpread();
      });
      // The per-role accounts need the list: with only the Default nothing
      // sent it.
      untracked(() => void this.accounts.ensureLoaded());
    });
  }

  /** Start from template `id`: what was chosen for another one goes. */
  protected useTemplate(id: string): void {
    if (id === this.templateId() || !id) return;
    this.templateId.set(id);
    this.overrides.set({});
    this.folders.set({});
    this.ticked.set([]);
  }

  /** The whole template in its editor, as this team would have it now. */
  protected adapt(): void {
    const t = this.template();
    if (!t) return;
    const chosen: Record<string, RoleChosen> = {};
    const accounts: Record<string, string> = {};
    const rest: Record<string, RoleOverride> = {};
    for (const [role, { model, effort, account, ...more }] of Object.entries(this.overrides())) {
      chosen[role] = { ...(model ? { model } : {}), ...(effort ? { effort } : {}) };
      if (account) accounts[role] = account;
      rest[role] = more;
    }
    const own: TeamTemplate = {
      ...t,
      roles: applyOverrides(this.settled(), rest),
      approvals: { ...t.approvals, plan: this.approver(), finish: this.finisher() },
    };
    this.adapting.set({
      template: JSON.parse(templateJson(own)) as TeamTemplate,
      chosen,
      accounts,
      account: this.account() || this.accounts.accountFor(this.project().trim()).id,
      spread: this.others() && this.spread(),
    });
  }

  /** The team starts from what the editor made of it: what was set here for a
   * role is in it now, but for what is chosen beside a template. */
  protected takeDraft({ template, chosen, accounts }: TeamDraft): void {
    const own: Record<string, RoleOverride> = {};
    for (const { id } of template.roles) {
      const account = accounts[id];
      const o: RoleOverride = { ...chosen[id], ...(account ? { account } : {}) };
      if (Object.keys(o).length) own[id] = o;
    }
    const before = this.adapted()?.before ?? {
      overrides: this.overrides(),
      plan: this.approver(),
      finish: this.finisher(),
      routines: this.picked(),
    };
    // (Its routines are picked by their places in it.)
    const routines = JSON.stringify(this.template()?.routines);
    if (JSON.stringify(template.routines) !== routines) this.picked.set([]);
    this.adapted.set({ template, before });
    this.overrides.set(own);
    this.adapting.set(null);
  }

  /** Back to the saved template, with what was chosen here before it was
   * changed. */
  protected undoAdapt(): void {
    const before = this.adapted()?.before;
    if (!before) return;
    this.adapted.set(null);
    this.overrides.set(before.overrides);
    this.approver.set(before.plan);
    this.finisher.set(before.finish);
    this.picked.set(before.routines);
  }

  private async loadSpread(): Promise<void> {
    try {
      this.spreads.set(!!(await this.api.getCapacity()).settings.spreadTeams);
    } catch {
      // They stay here unless the person says so, and the start says it.
      this.spreads.set(null);
    }
  }

  /** Said for this team, and remembered for the template's next one. */
  protected setSpread(on: boolean): void {
    this.spread.set(on);
    const id = this.template()?.id;
    if (id) storageSet(SPREAD_KEY, JSON.stringify({ ...spreadBefore(), [id]: on }));
  }

  private async loadLeaders(): Promise<void> {
    try {
      const { teams } = await this.api.getTeams();
      this.leaders.set(teams.filter((t) => !t.stopped && !t.ledBy));
    } catch {
      // The teams could not be read: it starts on its own.
      this.leaders.set([]);
    }
  }

  /** An example's brief in the brief, after asking before it replaces
   * words of your own. */
  protected useExample(x: TemplateExample): void {
    const now = this.brief().trim();
    if (now && now !== x.brief.trim() && !this.examples().some((e) => e.brief.trim() === now)) {
      if (
        !confirm(tr('Replace the brief you wrote with the example “{title}”?', { title: x.title }))
      ) {
        return;
      }
    }
    this.brief.set(x.brief);
  }

  /** Who works in folder `s`, and who uses it: "Backend works here · Lead
   * uses it". */
  protected slotRoles(s: FolderSlot): string {
    const roles = this.template()?.roles ?? [];
    const works = roles.filter((r) => r.folder === s.id).map((r) => r.title);
    const uses = roles
      .filter((r) => r.folder !== s.id && (r.addFolders ?? []).includes(s.id))
      .map((r) => r.title);
    const parts: string[] = [];
    if (works.length) parts.push(tr('{roles} works here', { roles: works.join(', ') }));
    if (uses.length) parts.push(tr('{roles} uses it', { roles: uses.join(', ') }));
    return parts.join(' · ');
  }

  /** The title of the folder a role works in, when it is not the project. */
  protected slotTitle(r: RoleDef): string {
    if (!r.folder) return '';
    return this.slots().find((s) => s.id === r.folder)?.title ?? r.folder;
  }

  /** The folders offered for slot `id`: the projects of the computer it is
   * on. */
  protected slotChoices(id: string): string[] {
    const machine = this.folders()[id]?.machine;
    if (machine) return this.peerProjects()[machine] ?? [];
    return this.projects().map((p) => p.path);
  }

  protected setFolderPath(id: string, path: string): void {
    this.folders.update((f) => ({ ...f, [id]: { ...(f[id] ?? { path: '' }), path } }));
  }

  /** Another computer for folder `id` (`''`: this one): its path starts
   * over, and that computer's projects are read once. */
  protected setFolderMachine(id: string, machine: string): void {
    this.folders.update((f) => {
      const next: FolderBinding = { path: '' };
      if (machine) next.machine = machine;
      return { ...f, [id]: next };
    });
    if (machine && !this.peerProjects()[machine]) void this.loadPeerProjects(machine);
  }

  private async loadPeerProjects(machine: string): Promise<void> {
    try {
      const { projects } = await this.scopes.api(machine).getProjects();
      const paths = [...(projects ?? [])]
        .sort((a, b) => (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0))
        .map((p) => p.path);
      this.peerProjects.update((m) => ({ ...m, [machine]: paths }));
    } catch {
      // Not allowed to see its projects, or not reachable: the path is typed.
      this.peerProjects.update((m) => ({ ...m, [machine]: [] }));
    }
  }

  protected async chooseProject(): Promise<void> {
    const picked = await this.picker.pick(this.project());
    if (picked) this.project.set(picked);
  }

  protected async chooseFolder(id: string): Promise<void> {
    const picked = await this.picker.pick(this.folders()[id]?.path);
    if (picked) this.setFolderPath(id, picked);
  }

  protected async chooseParent(): Promise<void> {
    const picked = await this.picker.pick(this.newParent());
    if (picked) this.newParent.set(picked);
  }

  /** Open or close the New project box; opened, it offers the folder the
   * project (or the latest one) is in. */
  protected toggleNew(): void {
    const open = !this.newOpen();
    this.newOpen.set(open);
    if (open && !this.newParent().trim()) {
      const near = this.project().trim() || this.projects()[0]?.path || '';
      if (near) this.newParent.set(folderAbove(near));
    }
  }

  /** Make the new project's folder; the team then starts in it. */
  protected async makeProject(): Promise<void> {
    if (!this.canMake()) return;
    this.making.set(true);
    this.makeError.set('');
    try {
      const made = await this.api.createTeamProject({
        parent: this.newParent().trim(),
        name: this.newName().trim(),
      });
      this.made.set(made.path);
      this.project.set(made.path);
      this.newName.set('');
      this.newOpen.set(false);
    } catch (e) {
      this.makeError.set(describeError(e).text);
    } finally {
      this.making.set(false);
    }
  }

  private async loadPeers(): Promise<void> {
    try {
      const v = await this.api.getMachines();
      this.peers.set(v.peers ?? []);
      this.others.set(!!v.enabled && !!v.peers?.length);
      this.self.set(v.self ?? null);
    } catch {
      // Machines unavailable (an older server, a phone without it): no
      // computer choice.
      this.peers.set([]);
      this.others.set(false);
      this.self.set(null);
    }
  }

  protected setCheckMachine(check: string, id: string): void {
    this.checkMachines.update((m) => ({ ...m, [check]: id }));
  }

  /** "This Mac", "DESKTOP-PC", "DESKTOP-PC (off now)". */
  protected computerWords(c: CheckComputer): string {
    if (c.here) return tr('This {computer}', { computer: computerNoun() });
    return c.online ? c.name : tr('{name} (off now)', { name: c.name });
  }

  /** The role as the template has it, given to whoever runs it now: what
   * "no change" stands for. */
  protected offered(r: RoleDef): RoleDef {
    const o = this.overrides()[r.id];
    const as = this.settled().find((x) => x.id === r.id) ?? r;
    return o?.assistant ? giveTo(as, o.assistant) : as;
  }

  /** What the template names for a role, as the "no change" choice. */
  protected templateMachine(r: RoleDef): string {
    const words = machineWords(r.machine);
    if (words) return tr('{computer} (template)', { computer: words });
    if (byChatGpt(r)) return tr('The computer that has ChatGPT');
    return this.goesAnywhere(r)
      ? tr('Where there is room')
      : tr('This {computer}', { computer: computerNoun() });
  }

  /** The team spreads, and this role goes where there is room. */
  protected goesAnywhere(r: RoleDef): boolean {
    const open = !r.lead && !r.stays && !r.machine?.trim() && !byChatGpt(r);
    return open && this.spread() && this.others();
  }

  /** The paired computer a role works on, when its folder or the choice made
   * for it says so (its id). */
  private computerOf(r: RoleDef): string | undefined {
    const folder = r.folder ? this.folders()[r.folder]?.machine : undefined;
    const named = folder || r.machine?.trim();
    if (!named) return undefined;
    const is = (p: PeerMachine) => p.id === named || p.name === named || `os:${p.os}` === named;
    return this.peers().find(is)?.id ?? (needsOf(named) ? undefined : named);
  }

  /** (`claude`: Claude has its roles while its plan is used up.) */
  private planOf(p: ChatGptPlace | null, claude: boolean): string {
    if (!p) {
      return tr(
        'No computer of yours has a ChatGPT that is ready: they wait until one has, or give them to Claude.',
      );
    }
    if (p.usedUp) {
      const time = resetClock(p.usedUpUntil);
      if (claude) {
        return time
          ? tr('Its plan is used up until {time}: Claude has them until then.', { time })
          : tr('Its plan is used up for now: Claude has them until there is room again.');
      }
      return time
        ? tr('Its plan is used up until {time}: they wait until then.', { time })
        : tr('Its plan is used up for now: they wait until there is room again.');
    }
    return p.plan
      ? tr('They use the ChatGPT plan of {computer} ({plan}).', { computer: p.name, plan: p.plan })
      : tr('They use the ChatGPT plan of {computer}.', { computer: p.name });
  }

  /** The Claude account a role runs under: its own, else the team's. */
  protected accountOf(r: RoleDef): string {
    return this.overrides()[r.id]?.account || this.teamAccount();
  }

  /** The team's Claude account: the one chosen, else the project's. */
  protected teamAccount(): string {
    return this.account() || this.accounts.accountFor(this.project().trim()).id;
  }

  /** The ChatGPT that would run it, where it works. */
  protected chatGptOf(r: RoleDef): ChatGptService {
    return this.places.at(this.places.forRole(this.computerOf(r)));
  }

  /** The person's model rules have a say in what a role runs with. */
  private ruled(r: RoleDef): boolean {
    return !byChatGpt(r) && byRules(this.models()?.[r.id]);
  }

  /** What a role would run with, and who says so ('' while nobody said). */
  protected runsWith(r: RoleDef): string {
    const m = this.models()?.[r.id];
    if (!m || byChatGpt(r)) return '';
    const list = this.launchDefaults.of(this.accountOf(r))();
    return runsWords(m, (model) => modelNow(list, model));
  }

  /** The "no change" choice for a role's effort. */
  protected templateEffort(r: RoleDef): string {
    if (this.ruled(r)) return tr('By your rules');
    return this.offered(r).effort || tr('default');
  }

  /** … and for its model: the person's model rules where they have a say,
   * else what the template names. */
  protected templateModel(r: RoleDef): string {
    if (this.ruled(r)) return tr('By your rules');
    const model = this.offered(r).model;
    const list = this.launchDefaults.of(this.accountOf(r))();
    if (model) return tr('{model} (template)', { model: modelNow(list, model) });
    return byChatGpt(r) ? tr('ChatGPT’s own') : tr('default');
  }

  /** Why its model may not run: a template from a file may name any. */
  protected modelProblem(r: RoleDef): string {
    const model = r.model ?? '';
    return byChatGpt(r)
      ? chatGptModelProblem(this.chatGptOf(r).models(), model)
      : claudeModelProblem(this.launchDefaults.of(this.accountOf(r))(), model);
  }

  /** The efforts its model takes: all of them while the task decides. */
  protected effortsOf(r: RoleDef): readonly string[] {
    return byChatGpt(r)
      ? effortsFor(this.chatGptOf(r).models(), r.model)
      : claudeEfforts(this.launchDefaults.of(this.accountOf(r))(), r.model ?? '');
  }

  protected offeredEfforts(r: RoleDef): readonly string[] {
    return withEffort(this.effortsOf(r), this.overrides()[r.id]?.effort);
  }

  /** The roles Claude runs whose model takes an effort at all. */
  private readonly withEfforts = computed(() =>
    this.claudes().filter((r) => this.effortsOf(r).length),
  );
  /** The efforts all of them take. */
  protected readonly sharedEfforts = computed(() => {
    const [first, ...rest] = this.withEfforts().map((r) => this.effortsOf(r));
    return (first ?? []).filter((e) => rest.every((l) => l.includes(e)));
  });

  /** What `same` says of roles that differ. */
  protected readonly mixed = '-';

  /** What was chosen for every role Claude runs ('': nothing; `mixed`: not the
   * same). */
  protected same(key: 'model' | 'effort' | 'permissionMode'): string {
    const roles = key === 'effort' ? this.withEfforts() : this.claudes();
    const [first = '', ...rest] = roles.map((r) => this.overrides()[r.id]?.[key] ?? '');
    return rest.every((v) => v === first) ? first : this.mixed;
  }

  /** … chosen for each of them now ('': what each has by itself). */
  protected setAll(key: 'model' | 'effort' | 'permissionMode', value: string): void {
    for (const r of key === 'effort' ? this.withEfforts() : this.claudes()) {
      if (key === 'model') this.setModel(r, value);
      else this.set(r.id, key, value);
    }
  }

  /** Another model may not take the effort chosen. */
  protected setModel(r: RoleDef, model: string): void {
    this.set(r.id, 'model', model);
    const now = this.effective().find((x) => x.id === r.id);
    const effort = this.overrides()[r.id]?.effort;
    if (now && effort && !this.effortsOf(now).includes(effort)) this.set(r.id, 'effort', '');
  }

  /** Claude or ChatGPT runs `role`: what was chosen for the one before goes. */
  protected setRunner(role: string, to: RoleRunner): void {
    const template = this.template()?.roles.find((r) => r.id === role);
    this.overrides.update((o) => {
      const { machine, autostart } = o[role] ?? {};
      const next: RoleOverride = {};
      if (machine !== undefined) next.machine = machine;
      if (autostart !== undefined) next.autostart = autostart;
      const asked = template && prefersChatGpt(template);
      if (asked || byChatGpt(template) !== (to === 'chatgpt')) next.assistant = to;
      return { ...o, [role]: next };
    });
  }

  /** The select's value for a role's computer override. */
  protected machineChoice(role: string): string {
    const m = this.overrides()[role]?.machine;
    if (m === undefined) return '';
    return m === '' ? this.HERE : m;
  }

  protected setMachine(role: string, value: string): void {
    this.overrides.update((o) => {
      const next: RoleOverride = { ...(o[role] ?? {}) };
      if (!value) {
        delete next.machine;
      } else {
        next.machine = value === this.HERE ? '' : value;
      }
      return { ...o, [role]: next };
    });
  }

  private async loadProjects(): Promise<void> {
    try {
      const { projects } = await this.api.getProjects();
      this.projects.set(
        [...projects].sort((a, b) => (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0)),
      );
    } catch (e) {
      this.error.set(tr('Could not load the projects: {error}', { error: describeError(e).text }));
    }
  }

  protected set(
    role: string,
    key: 'model' | 'effort' | 'permissionMode' | 'account',
    value: string,
  ): void {
    this.overrides.update((o) => {
      const next: RoleOverride = { ...(o[role] ?? {}) };
      const v = value.trim();
      if (v) {
        next[key] = v;
      } else {
        delete next[key];
      }
      return { ...o, [role]: next };
    });
  }

  protected setAutostart(role: string, value: boolean, template: boolean): void {
    this.overrides.update((o) => {
      const next: RoleOverride = { ...(o[role] ?? {}) };
      if (value === template) {
        delete next.autostart;
      } else {
        next.autostart = value;
      }
      return { ...o, [role]: next };
    });
  }

  protected pick(n: number, on: boolean): void {
    this.picked.update((p) =>
      on ? [...new Set([...p, n])].sort((a, b) => a - b) : p.filter((x) => x !== n),
    );
  }

  protected repeatWords(r: TemplateRoutine): string {
    return repeatText(r.repeat);
  }

  /** The model the template names for a routine's own task; none where one is
   * chosen for its role, which holds for that task too. */
  protected routineRuns(r: TemplateRoutine): string {
    const { model, effort } = this.overrides()[r.task.role ?? ''] ?? {};
    const own = r.task.model as ModelChoice | undefined;
    return own?.model && !model && !effort ? choiceLabel(own) : '';
  }

  protected roleTitle(id: string): string {
    return this.template()?.roles.find((r) => r.id === id)?.title ?? id;
  }

  /** The copy the team works in, made now unless it was. */
  private async copyFor(link: StartLinkComponent): Promise<string> {
    this.copying.set(true);
    try {
      return await link.prepare();
    } finally {
      this.copying.set(false);
    }
  }

  /** Start the team; `accept`: the SHA-256 of the commands the person
   * confirmed. */
  protected async start(accept?: string): Promise<void> {
    const t = this.template();
    if (!this.canStart() || !t) return;
    this.busy.set(true);
    this.error.set('');
    // (Its roles may have changed since one was chosen for.)
    const roles = new Set(t.roles.map((r) => r.id));
    const overrides = Object.fromEntries(
      Object.entries(this.overrides()).filter(
        ([role, o]) => roles.has(role) && Object.keys(o).length > 0,
      ),
    ) as Record<string, RoleOverride>;
    // Who runs a role that prefers ChatGPT: whoever was shown here.
    for (const r of t.roles.filter(prefersChatGpt)) {
      const assistant = this.effective().some((e) => e.id === r.id && byChatGpt(e));
      overrides[r.id] = { assistant: assistant ? 'chatgpt' : 'claude', ...overrides[r.id] };
    }
    const folders: Record<string, FolderBinding> = {};
    for (const s of this.slots()) {
      const f = this.folders()[s.id];
      const path = f?.path?.trim();
      if (!path) continue;
      folders[s.id] = f?.machine ? { path, machine: f.machine } : { path };
    }
    // Where several computers are what a check names, the one shown.
    const chosen = Object.fromEntries(
      this.checkRows()
        .filter((c) => c.choices.length > 1)
        .map((c) => [c.id, c.picked]),
    );
    const answer = this.asks.answer(accept);
    const checkMachines = { ...chosen, ...answer.checkMachines };
    try {
      const link = this.linked();
      const project = link?.inCopy() ? await this.copyFor(link) : this.project().trim();
      const ledBy = link?.link();
      const team = await this.api.startTeam({
        project,
        ...this.named(),
        ...(ledBy ? { ledBy } : {}),
        ...(this.account() ? { account: this.account() } : {}),
        ...(Object.keys(overrides).length ? { overrides } : {}),
        ...(Object.keys(folders).length ? { folders } : {}),
        ...(this.brief().trim() ? { brief: this.brief().trim() } : {}),
        // Only choices other than the template's own: the template's
        // approvals with them, which the team keeps in their place.
        ...(this.approver() !== (t.approvals?.plan ?? 'lead') ||
        this.finisher() !== (t.approvals?.finish ?? 'lead')
          ? { approvals: { ...t.approvals, plan: this.approver(), finish: this.finisher() } }
          : {}),
        ...answer,
        ...(Object.keys(checkMachines).length ? { checkMachines } : {}),
        ...(this.picked().length ? { routines: this.picked() } : {}),
        ...(this.sources().length ? { sources: asSources(this.sources()) } : {}),
        ...(this.allowedTools().length ? { allowTools: [...this.allowedTools()] } : {}),
        // As shown, unless the workers stay here as they do anyway.
        ...(this.others() && (this.spread() || this.spreads() !== false)
          ? { spread: this.spread() }
          : {}),
        ...(this.quick() ? { quick: true } : {}),
        ...(this.unasked() && this.unprompted().length ? { unasked: true } : {}),
      });
      this.brief.set('');
      this.sources.set([]);
      this.ticked.set([]);
      this.overrides.set({});
      this.folders.set({});
      this.checkMachines.set({});
      this.adapted.set(null);
      this.asks.clear();
      this.started.emit(team);
    } catch (e) {
      if (!this.asks.asked(e, accept)) this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
