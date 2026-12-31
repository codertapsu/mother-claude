import {
  Component,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { formatBytes } from '../../core/data-jobs';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  ACCEPTANCE_LABELS,
  AcceptanceResult,
  DELIVERED_LABELS,
  DeliverableItem,
  DeliveredState,
  Evidence,
  PRIORITY_LABELS,
  STATUS_LABELS,
  TaskPatch,
  TeamGoal,
  TeamMessage,
  TeamTask,
  TeamView,
  WorkChanged,
  acceptanceOf,
  deliverablesOf,
  isProposal,
  isReview,
  mergeLine,
  messageAuthor,
  messageRecipient,
  parseDepends,
  roleTitles,
  startLine,
  teamKinds,
  mayReadDeliverable,
  unmerged,
  setAside,
  tasksNamed,
  waitLine,
  waitsForBoard,
} from '../../core/teams';
import { LinksAsk } from '../../core/team-links';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { LinkedTextComponent } from '../../shared/linked-text.component';
import { DeliverableViewComponent } from './deliverable-view.component';
import { LinksAskComponent } from './links-ask.component';
import { TaskGateComponent } from './task-gate.component';
import { TaskReviewComponent, verdictIsYours } from './task-review.component';
import { WorkDiffComponent } from './work-diff.component';

/** The role select's value for "any role of this kind". */
const KIND = 'kind:';

/** One task: its goal, what it builds on and waits for, its packet (each
 * acceptance criterion with its role's answer, each file it must deliver
 * with what Mother Claude found of it, readable here once found), the code
 * its role started it from, progress, the team's messages about it, its
 * result (with the concerns and the evidence its holder reported, apart
 * from the gate runs Mother Claude made itself, and what Mother Claude read
 * its work to have changed: the files its task does not name among them),
 * whether that work is in the team's code, the gate Mother Claude ran on
 * it, its review and what its work changed, and its history; and what the
 * user can do with it (reprioritise, reassign, change what it builds on,
 * note, answer what its holder needs, accept or decline a proposal, give a
 * verdict, accept, send back, say it is merged, cancel, reopen). A review
 * task names the task it reviews. */
@Component({
  selector: 'mc-task-sheet',
  imports: [
    LinkedTextComponent,
    DeliverableViewComponent,
    FormsModule,
    LinksAskComponent,
    RouterLink,
    SheetComponent,
    TaskGateComponent,
    TaskReviewComponent,
    TimeAgoComponent,
    TPipe,
    WorkDiffComponent,
  ],
  template: `
    <mc-sheet [open]="open()" [title]="heading()" (closed)="closed.emit()">
      @if (task(); as t) {
        <div class="stack">
          <div class="row">
            <span [class]="'badge ' + tone(t)">{{ statusLabel(t) }}</span>
            @if (t.role) {
              <span class="badge">{{ t.role }}</span>
            } @else if (t.kind) {
              <span class="badge">{{ 'any {kind}' | t: { kind: t.kind } }}</span>
            } @else if (t.team) {
              <span class="badge">{{ 'team {name}' | t: { name: t.team.label } }}</span>
            }
            @if (t.class) {
              <span class="badge">{{ t.class }}</span>
            }
            @if (t.escalations) {
              <span class="badge info">{{ 'escalated {n}' | t: { n: t.escalations } }}</span>
            }
            @if (t.claimedBy) {
              <a class="small mono" [routerLink]="['/session', t.claimedBy]">{{
                holder(t.claimedBy)
              }}</a>
            }
          </div>
          @if (t.reviewOf !== undefined) {
            <div class="small reviews">
              {{ 'Reviews' | t }}
              <button class="link" type="button" (click)="openTask.emit(t.reviewOf)">
                <span class="faint">#{{ t.reviewOf }}</span> {{ titleOf(t.reviewOf) }}
              </button>
            </div>
          } @else if (t.reviewOfGoal !== undefined) {
            <div class="small reviews">
              {{ 'The final review of the goal' | t }}
              <button class="link" type="button" (click)="openGoal.emit(t.reviewOfGoal)">
                <span class="faint">#{{ t.reviewOfGoal }}</span> {{ goalTitle(t.reviewOfGoal) }}
              </button>
            </div>
          }
          @if (goalOf(t); as g) {
            <div class="small">
              {{ 'For the goal' | t }}
              <button class="link" type="button" (click)="openGoal.emit(g.id)">
                <span class="faint">#{{ g.id }}</span> {{ g.title }}
              </button>
            </div>
          }
          @if (t.team; as x) {
            <div class="small for-team">
              {{ 'For the {team} team' | t: { team: x.label } }} ·
              <a [routerLink]="['/teams', x.id]" [queryParams]="x.goal ? { goal: x.goal } : {}">{{
                x.goal ? ('its goal #{id} there' | t: { id: x.goal }) : ('Open that team' | t)
              }}</a>
            </div>
          }
          @if (t.proposedBy) {
            <div class="small muted">
              {{ 'Proposed by {role}' | t: { role: roleName(t.proposedBy) } }}
              @if (t.parent !== undefined) {
                ·
                <button class="link" type="button" (click)="openTask.emit(t.parent)">
                  {{ 'from #{id}' | t: { id: t.parent } }}
                </button>
              }
            </div>
          }
          @if (deps().length) {
            <div>
              <div class="field-label">{{ 'Builds on' | t }}</div>
              <ul class="deps">
                @for (d of deps(); track d.id) {
                  <li class="small">
                    @if (d.task; as dt) {
                      <button class="link" type="button" (click)="openTask.emit(dt.id)">
                        <span class="faint">#{{ dt.id }}</span> {{ dt.title }}</button
                      >{{ ' '
                      }}<span
                        [class.muted]="dt.status === 'done' && !toMerge(dt)"
                        [class.warn-line]="dt.status !== 'done' || toMerge(dt)"
                        >· {{ statusOf(dt) }}</span
                      >
                    } @else {
                      <span class="faint">#{{ d.id }}</span>
                    }
                  </li>
                }
              </ul>
            </div>
          }
          @if (wait(); as line) {
            <p class="notice" [class.warn]="!waitsQuietly()">{{ line }}</p>
          }
          @if (t.wait?.forUser; as line) {
            <p class="notice warn" data-role="for-user">
              {{ 'For you to do elsewhere:' | t }} <mc-linked-text [text]="line" />
            </p>
          }
          @if (t.goal) {
            <p class="goal">{{ t.goal }}</p>
          }
          @if (acceptance().length) {
            <div class="acceptance">
              <div class="field-label">{{ 'Acceptance' | t }}</div>
              <ul>
                @for (a of acceptance(); track $index) {
                  <li [class.stale]="a.text === undefined">
                    {{ a.text ?? ('Criterion {n}, no longer in its list' | t: { n: a.item }) }}
                    @if (a.answer; as r) {
                      {{ ' '
                      }}<span [class]="'badge ' + acceptanceTone(r)">{{ acceptanceLabel(r) }}</span>
                      @if (r.note) {
                        <div class="small muted wrap">{{ r.note }}</div>
                      }
                    }
                  </li>
                }
              </ul>
              @if (answered()) {
                <div class="small faint">
                  {{ 'The answers are its role’s, given when it finished.' | t }}
                </div>
              }
            </div>
          }
          @if (t.files?.length) {
            <div>
              <div class="field-label">{{ 'Files' | t }}</div>
              <div class="mono small wrap">{{ t.files.join(', ') }}</div>
            </div>
          }
          @if (deliverables().length) {
            <div class="deliverables">
              <div class="field-label">{{ 'Deliverables' | t }}</div>
              <ul class="files">
                @for (d of deliverables(); track d.n) {
                  <li [attr.data-deliverable]="d.n">
                    <div class="row file">
                      <span class="mono small wrap path">{{ d.path }}</span>
                      @if (d.found; as f) {
                        {{ ' '
                        }}<span
                          [class]="'badge ' + deliveredTone(f.state)"
                          [attr.title]="deliveredWhy(f.state)"
                          >{{ deliveredLabel(f.state) }}</span
                        >
                        @if (f.bytes) {
                          {{ ' ' }}<span class="small faint">{{ size(f.bytes) }}</span>
                        }
                      }
                      <span class="spacer"></span>
                      @if (mayRead(t, d)) {
                        <button
                          class="btn small"
                          type="button"
                          [attr.aria-expanded]="reading() === d.n"
                          (click)="read(d.n)"
                        >
                          {{ reading() === d.n ? ('Hide' | t) : ('Read' | t) }}
                        </button>
                      }
                    </div>
                    @if (reading() === d.n) {
                      <mc-deliverable-view
                        [team]="team().id"
                        [task]="t.id"
                        [n]="d.n"
                        [version]="t.updatedAt"
                      />
                    }
                  </li>
                }
              </ul>
              @if (!t.result) {
                <div class="small faint">
                  {{ 'Mother Claude checks each one when the task is finished.' | t }}
                </div>
              }
            </div>
          }
          @if (t.constraints?.length) {
            <div>
              <div class="field-label">{{ 'Constraints' | t }}</div>
              <ul>
                @for (c of t.constraints; track $index) {
                  <li>{{ c }}</li>
                }
              </ul>
            </div>
          }
          @if (t.packetOnly) {
            <div class="small muted" data-packet-only>
              {{
                'Its role gets this packet alone: not the goal, nor what the tasks before it found.'
                  | t
              }}
            </div>
          }
          @if (t.model) {
            <div class="small muted">
              {{ t.model.model }}{{ t.model.effort ? ' @ ' + t.model.effort : '' }}
              @if (t.modelReason) {
                — {{ t.modelReason }}
              }
            </div>
          }
          @if (startText(); as line) {
            <div class="start-code">
              <div class="field-label">{{ 'The code it starts from' | t }}</div>
              <div class="small wrap">{{ line }}</div>
              @if (t.start?.commands?.length) {
                <details class="small">
                  <summary class="muted">
                    {{ 'What its role runs first in its worktree' | t }}
                  </summary>
                  <ol class="commands">
                    @for (c of t.start?.commands; track $index) {
                      <li class="mono wrap">{{ c }}</li>
                    }
                  </ol>
                </details>
              }
            </div>
          }
          @if (t.result) {
            <div class="card result">
              <div class="field-label">{{ 'Result' | t }}</div>
              <p class="goal">{{ t.result.summary }}</p>
              @if (t.result.branch) {
                <div class="mono small">{{ 'branch {name}' | t: { name: t.result.branch } }}</div>
              }
              @if (t.result.changed; as c) {
                <div class="changed">
                  <div class="field-label">{{ 'What it changed, read by Mother Claude' | t }}</div>
                  @if (c.files) {
                    <div class="small">
                      <span>{{ filesLine(c.files) }}</span>{{ ' '
                      }}<span class="add">+{{ c.added }}</span
                      >{{ ' ' }}<span class="del">−{{ c.removed }}</span>
                    </div>
                    @if (c.names?.length) {
                      <div class="mono small wrap names">{{ namesLine(c) }}</div>
                    }
                    @if (c.outsideTotal) {
                      <div class="small warn-line wrap outside">{{ outsideLine(c) }}</div>
                    }
                    @if (c.beside) {
                      <div class="small muted beside">
                        {{ 'Another role works in this folder too, so some of it may be its.' | t }}
                      </div>
                    }
                    @if (c.meanwhile?.length) {
                      <div class="small muted meanwhile">
                        {{
                          'Its role did {tasks} meanwhile, so some of it may belong there.'
                            | t: { tasks: meanwhileNames(c) }
                        }}
                      </div>
                    }
                  } @else {
                    <div class="small muted">
                      {{ 'No change: its work ends where it started.' | t }}
                    </div>
                  }
                </div>
              } @else if (t.result.changedFiles?.length) {
                <div class="mono small wrap">{{ t.result.changedFiles.join(', ') }}</div>
              }
              @if (t.result.concerns?.length) {
                <div class="concerns">
                  <div class="field-label">{{ 'Concerns' | t }}</div>
                  <ul>
                    @for (c of t.result.concerns; track $index) {
                      <li class="small">{{ c }}</li>
                    }
                  </ul>
                </div>
              }
              @for (group of evidence(); track group.verified) {
                <div class="evidence" [class.verified]="group.verified">
                  <div class="field-label">{{ group.label }}</div>
                  @for (e of group.runs; track $index) {
                    <details class="run">
                      <summary class="small">
                        <span class="mono">{{ e.cmd }}</span>
                        @if (e.on) {
                          {{ ' '
                          }}<span class="muted on">{{
                            'on {computer}' | t: { computer: e.on }
                          }}</span>
                        }
                        @if (e.exit !== undefined) {
                          <span
                            class="badge"
                            [class.ok]="e.exit === 0"
                            [class.danger]="e.exit !== 0"
                            >{{ 'exit {code}' | t: { code: e.exit } }}</span
                          >
                        }
                      </summary>
                      @if (e.tail) {
                        <pre class="tail">{{ e.tail }}</pre>
                      } @else {
                        <p class="small muted">{{ 'It reported no output.' | t }}</p>
                      }
                    </details>
                  }
                </div>
              }
              @if (t.remote; as w) {
                <div class="small muted">
                  {{ 'Done on {computer}' | t: { computer: w.machineName } }}
                  @if (w.inPlace) {
                    · {{ 'its work stays there' | t }}
                  } @else if (w.branch) {
                    ·
                    {{
                      w.uncommitted
                        ? ('{commits} commits and uncommitted changes, {files} files'
                          | t: { commits: w.commits, files: w.files })
                        : ('{commits} commits, {files} files'
                          | t: { commits: w.commits, files: w.files })
                    }}
                  }
                </div>
                @if (w.inPlace && w.folder) {
                  <div class="mono small wrap">{{ w.folder }}</div>
                }
                @if (w.inPlace && w.branch) {
                  <div class="mono small wrap">
                    {{
                      w.tip
                        ? ('branch {name} at {commit}'
                          | t: { name: w.branch, commit: w.tip.slice(0, 12) })
                        : ('branch {name}' | t: { name: w.branch })
                    }}
                  </div>
                }
                @if (w.note) {
                  <div class="small warn-line wrap">{{ w.note }}</div>
                }
              }
            </div>
          }
          @if (mergeText(); as line) {
            <div class="merge" [attr.data-merge]="t.merge?.state">
              <div class="field-label">{{ 'In the team’s code' | t }}</div>
              <div class="small wrap">{{ line }}</div>
              @if (toMerge(t)) {
                <div class="row said">
                  <button
                    class="btn small"
                    type="button"
                    name="merged"
                    [disabled]="busy()"
                    (click)="sayMerged()"
                  >
                    {{ 'It is merged' | t }}
                  </button>
                  <span class="small muted">{{
                    'For a squash or a rebase, which git cannot tell, or work nobody is to merge.'
                      | t
                  }}</span>
                </div>
              }
            </div>
          }
          @if (t.gate) {
            <mc-task-gate [team]="team()" [task]="t" (changed)="changed.emit($event)" />
          }
          @if (!review()) {
            <mc-task-review
              [team]="team()"
              [task]="t"
              [tasks]="tasks()"
              (changed)="changed.emit($event)"
              (openTask)="openTask.emit($event)"
            />
          }
          @if (showsWork()) {
            <mc-work-diff
              [team]="team().id"
              [task]="t.id"
              [version]="workVersion()"
              [reviewed]="reviewed()"
            />
          }
          @if (t.progress?.length) {
            <div>
              <div class="field-label">{{ 'Progress' | t }}</div>
              @for (n of t.progress; track $index) {
                <div class="small note">
                  <mc-time class="faint" [ms]="n.at" />{{ ' ' }}<strong>{{ n.by }}</strong>
                  {{ n.text }}
                </div>
              }
            </div>
          }

          @if (about().length) {
            <div>
              <div class="field-label">{{ 'Messages' | t }}</div>
              @for (m of about(); track m.id) {
                <div class="small note message" [attr.data-message]="m.id">
                  <div>
                    <mc-time class="faint" [ms]="m.at" />{{ ' ' }}<strong>{{ author(m) }}</strong> →
                    {{ recipient(m) }}
                  </div>
                  <div class="text">{{ m.text }}</div>
                </div>
              }
            </div>
          }

          <div class="grid">
            <label class="field">
              <span class="field-label">{{ 'Priority' | t }}</span>
              <select
                [disabled]="busy() || ended()"
                [ngModel]="t.priority"
                (ngModelChange)="patch({ priority: +$event })"
              >
                @for (p of priorities; track $index) {
                  <option [value]="$index">{{ p | t }}</option>
                }
              </select>
            </label>
            @if (!t.team) {
              <label class="field">
                <span class="field-label">{{ 'Role' | t }}</span>
                <select
                  [disabled]="busy() || ended() || review()"
                  [ngModel]="roleValue(t)"
                  (ngModelChange)="reassign($event)"
                >
                  @for (r of team().roles; track r.id) {
                    <option [value]="r.id">{{ r.title }}</option>
                  }
                  @for (k of kinds(); track k) {
                    <option [value]="kindValue(k)">{{ 'Any {kind}' | t: { kind: k } }}</option>
                  }
                </select>
              </label>
            }
            <label class="field">
              <span class="field-label">{{ 'Builds on (task numbers)' | t }}</span>
              <input
                name="depends-on"
                inputmode="numeric"
                [disabled]="busy() || ended() || review()"
                [attr.aria-invalid]="!!depends().problem"
                [ngModel]="dependsText()"
                (ngModelChange)="dependsText.set($event)"
                (change)="saveDepends()"
              />
              @if (depends().problem) {
                <span class="problem" role="alert">{{ depends().problem }}</span>
              }
            </label>
          </div>
          @if (!t.team || t.status === 'review') {
            <label class="field">
              <span class="field-label">{{
                needsAnswer()
                  ? ('Your answer' | t)
                  : t.team
                    ? ('What to change (to send it back)' | t)
                    : ('Note to the session' | t)
              }}</span>
              <textarea
                name="note"
                rows="2"
                [ngModel]="note()"
                (ngModelChange)="note.set($event)"
              ></textarea>
            </label>
          }
          @if (t.status === 'review' && !verdictHere() && !t.team && setByYou()) {
            <p class="small muted" data-role="set-by-you">
              {{
                'You chose this role’s model and effort: sent back, the task runs with the same. Change the team to choose others.'
                  | t
              }}
            </p>
          } @else if (t.status === 'review' && !verdictHere() && !t.team) {
            <label class="check small">
              <input
                type="checkbox"
                [ngModel]="escalate()"
                (ngModelChange)="escalate.set($event)"
              />
              <span>{{ 'Sending it back: give it a stronger model or more effort' | t }}</span>
            </label>
          }
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <mc-links-ask [ask]="ending" [busy]="busy()" />
          <div class="row actions">
            @if (!t.team) {
              <button
                class="btn small"
                type="button"
                [disabled]="busy() || !note().trim()"
                (click)="addNote()"
              >
                {{ 'Add note' | t }}
              </button>
            }
            @if (needsAnswer()) {
              <button
                class="btn small primary"
                type="button"
                [disabled]="busy() || !note().trim()"
                (click)="answer()"
              >
                {{ 'Answer' | t }}
              </button>
            } @else if (aside()) {
              <button
                class="btn small"
                type="button"
                name="look-now"
                [disabled]="busy()"
                (click)="lookNow()"
              >
                {{ t.wait?.forUser ? ('Done' | t) : ('Look now' | t) }}
              </button>
            } @else if (t.blocked && !proposal() && !boardWait()) {
              <button
                class="btn small"
                type="button"
                [disabled]="busy()"
                (click)="patch({ blocked: '' })"
              >
                {{ 'Unblock' | t }}
              </button>
            }
            <span class="spacer"></span>
            @if (proposal()) {
              <button class="btn small" type="button" [disabled]="busy()" (click)="decline()">
                {{ 'Decline' | t }}
              </button>
              <button
                class="btn small ok"
                type="button"
                [disabled]="busy()"
                (click)="patch({ blocked: '' })"
              >
                {{ 'Accept the proposal' | t }}
              </button>
            }
            @if (t.status === 'review' && !verdictHere()) {
              <button class="btn small" type="button" [disabled]="busy()" (click)="sendBack()">
                {{ 'Send back' | t }}
              </button>
              <button
                class="btn small ok"
                type="button"
                [disabled]="busy()"
                [attr.title]="t.review ? ('It ends its review at every stage.' | t) : null"
                (click)="patch({ status: 'done' })"
              >
                {{ t.review ? ('Accept outright' | t) : ('Accept' | t) }}
              </button>
            }
            @if (ended()) {
              <button
                class="btn small"
                type="button"
                [disabled]="busy()"
                (click)="patch({ status: 'todo' })"
              >
                {{ 'Reopen' | t }}
              </button>
            } @else if (!proposal()) {
              <button class="btn small danger" type="button" [disabled]="busy()" (click)="cancel()">
                {{ 'Cancel task' | t }}
              </button>
            }
          </div>
          @if (t.history?.length) {
            <details>
              <summary class="muted small">{{ 'History' | t }}</summary>
              @for (h of t.history; track $index) {
                <div class="small note">
                  <mc-time class="faint" [ms]="h.at" /> {{ h.by }} · {{ h.action }}
                  @if (h.detail) {
                    <span class="muted"> — {{ h.detail }}</span>
                  }
                </div>
              }
            </details>
          }
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .goal {
        white-space: pre-wrap;
        margin: 0;
      }
      ul {
        margin: 0.2rem 0 0;
        padding-left: 1.2rem;
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .note {
        margin-top: 0.2rem;
        overflow-wrap: anywhere;
      }
      .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
        gap: 0.5rem;
        /* A label that wraps keeps its field in line with the others. */
        align-items: end;
      }
      .check {
        display: inline-flex;
        gap: 0.4rem;
        align-items: center;
      }
      .actions {
        gap: 0.35rem;
      }
      .result {
        margin: 0;
      }
      .files {
        list-style: none;
        padding: 0;
      }
      .files li + li {
        margin-top: 0.3rem;
      }
      .file {
        gap: 0.35rem;
        flex-wrap: wrap;
        min-width: 0;
      }
      .path {
        min-width: 0;
      }
      .warn-line {
        color: var(--amber);
      }
      .problem {
        font-size: 0.8rem;
        color: var(--red);
      }
      .message + .message {
        margin-top: 0.4rem;
      }
      .message .text {
        white-space: pre-wrap;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        cursor: pointer;
        text-align: left;
      }
      .link:hover {
        text-decoration: underline;
      }
      .deps {
        list-style: none;
        padding: 0;
      }
      .concerns ul {
        color: var(--amber);
      }
      .evidence,
      .concerns,
      .changed {
        margin-top: 0.4rem;
      }
      .acceptance li + li {
        margin-top: 0.15rem;
      }
      .commands li + li {
        margin-top: 0.2rem;
      }
      .said {
        margin-top: 0.3rem;
        gap: 0.35rem 0.5rem;
        flex-wrap: wrap;
      }
      .said .muted {
        flex: 1 1 12rem;
        min-width: 0;
      }
      .acceptance .stale {
        color: var(--muted);
      }
      .add {
        color: var(--green);
      }
      .del {
        color: var(--red);
      }
      .run summary {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.35rem;
        cursor: pointer;
        overflow-wrap: anywhere;
      }
      .tail {
        margin: 0.3rem 0 0;
        padding: 0.4rem 0.5rem;
        max-height: 14rem;
        overflow: auto;
        font-size: 0.78rem;
        background: var(--panel-2);
        border-radius: var(--radius);
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class TaskSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  readonly task = input<TeamTask | null>(null);
  /** The board's tasks: what this one builds on. */
  readonly tasks = input<TeamTask[]>([]);
  /** The board's goals: the one it is for. */
  readonly goals = input<TeamGoal[]>([]);
  /** The team's thread: the messages about this task show here. */
  readonly messages = input<TeamMessage[]>([]);
  readonly closed = output<void>();
  readonly changed = output<TeamTask>();
  /** A task it builds on, or the one it was proposed from, was clicked. */
  readonly openTask = output<number>();
  /** Its goal was clicked. */
  readonly openGoal = output<number>();

  protected readonly priorities = PRIORITY_LABELS;
  protected readonly note = signal('');
  protected readonly escalate = signal(false);
  /** The person chose its role's model and effort in this team: a stronger one
   * is theirs to choose. */
  protected readonly setByYou = computed(() => {
    const role = this.team().roles.find((r) => r.id === this.task()?.role);
    return !!role?.chosen?.model && !!role.chosen.effort;
  });
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** What cancelling it asks first when another team works on it. */
  protected readonly ending = new LinksAsk();

  protected readonly heading = computed(() => {
    const t = this.task();
    return t ? `#${t.id} ${t.title}` : tr('Task');
  });
  protected readonly ended = computed(() =>
    ['done', 'failed', 'cancelled'].includes(this.task()?.status ?? ''),
  );
  /** What it builds on, each with the task when the board has it. */
  protected readonly deps = computed(() =>
    (this.task()?.dependsOn ?? []).map((id) => ({
      id,
      task: this.tasks().find((t) => t.id === id),
    })),
  );
  protected readonly wait = computed(() => {
    const t = this.task();
    return t ? waitLine(t, this.team()) : '';
  });
  /** The code its role started it from. */
  protected readonly startText = computed(() => {
    const t = this.task();
    return t ? startLine(t) : '';
  });
  /** Done: whether its work is in the team's code, and what waits for it. */
  protected readonly mergeText = computed(() => {
    const t = this.task();
    return t ? mergeLine(t, this.tasks()) : '';
  });
  /** Only Mother Claude ends its wait (its goal's plan, what it builds
   * on): nobody unblocks it by hand. */
  protected readonly boardWait = computed(() => {
    const t = this.task();
    return !!t && waitsForBoard(t);
  });
  /** …and nothing it builds on ended without being done: it just waits. */
  protected readonly waitsQuietly = computed(
    () => this.aside() || (this.boardWait() && !this.task()?.wait?.ended?.length),
  );
  /** The task and what it builds on: the field starts again from them. */
  private readonly dependsKey = computed(() => {
    const t = this.task();
    return t ? `${t.id}|${(t.dependsOn ?? []).join(', ')}` : '|';
  });
  /** What it builds on, as typed. */
  protected readonly dependsText = linkedSignal({
    source: this.dependsKey,
    computation: (key: string) => key.slice(key.indexOf('|') + 1),
  });
  protected readonly depends = computed(() => parseDepends(this.dependsText()));
  protected readonly proposal = computed(() => {
    const t = this.task();
    return !!t && isProposal(t) && t.status === 'todo';
  });
  /** Its role set it aside until a time: you may have it look at once. */
  protected readonly aside = computed(() => {
    const t = this.task();
    return !!t && setAside(t);
  });
  /** Its holder asked a question: the user may answer it. */
  protected readonly needsAnswer = computed(() => {
    const t = this.task();
    return !!t && t.wait?.kind === 'need' && !!t.blocked;
  });
  protected readonly kinds = computed(() => teamKinds(this.team()));
  /** It is a review task: Mother Claude keeps who reviews it and for what. */
  protected readonly review = computed(() => {
    const t = this.task();
    return !!t && isReview(t);
  });
  /** Its verdict is yours to give here: the review's form takes it, not
   * Accept and Send back. */
  protected readonly verdictHere = computed(() => {
    const t = this.task();
    return !!t && verdictIsYours(t);
  });
  /** Its work can be read: Mother Claude recorded where it started, or its
   * role reported a result. */
  protected readonly showsWork = computed(() => {
    const t = this.task();
    return !!t && !isReview(t) && (!!t.work || !!t.result);
  });
  /** Where its work is: a new end reads it again. */
  protected readonly workVersion = computed(() => {
    const t = this.task();
    return t ? `${t.work?.head ?? ''}|${t.status}` : '';
  });
  /** It has a verdict that recorded where its work was. */
  protected readonly reviewed = computed(() => !!this.task()?.verdicts?.some((v) => !!v.head));
  /** The files it must deliver, each with what Mother Claude found. */
  protected readonly deliverables = computed(() => {
    const t = this.task();
    return t ? deliverablesOf(t) : [];
  });
  /** The deliverable open for reading, by its number; another task's
   * sheet starts with none. */
  protected readonly reading = linkedSignal<number | undefined, number | null>({
    source: () => this.task()?.id,
    computation: () => null,
  });

  /** Its acceptance criteria, each with its role's answer. */
  protected readonly acceptance = computed(() => {
    const t = this.task();
    return t ? acceptanceOf(t) : [];
  });
  /** Its role answered at least one of them. */
  protected readonly answered = computed(() => this.acceptance().some((a) => !!a.answer));
  /** Its result's evidence: what its role says it ran — a claim — apart
   * from the gate runs Mother Claude made itself, which are verified. */
  protected readonly evidence = computed(() => {
    const all = this.task()?.result?.evidence ?? [];
    const groups: { verified: boolean; label: string; runs: Evidence[] }[] = [];
    const claimed = all.filter((e) => !e.verified);
    const verified = all.filter((e) => e.verified);
    if (claimed.length) {
      groups.push({
        verified: false,
        label: tr('Evidence, as the role reported it'),
        runs: claimed,
      });
    }
    if (verified.length) {
      groups.push({ verified: true, label: tr('Evidence, run by Mother Claude'), runs: verified });
    }
    return groups;
  });
  /** The thread's messages about this task, oldest first. */
  protected readonly about = computed(() => {
    const id = this.task()?.id;
    return id === undefined ? [] : this.messages().filter((m) => m.task === id);
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.error.set('');
        this.escalate.set(false);
        this.ending.clear();
      }
    });
  }

  protected statusLabel(t: TeamTask): string {
    return tr(STATUS_LABELS[t.status] ?? t.status);
  }

  protected mayRead(t: TeamTask, d: DeliverableItem): boolean {
    return mayReadDeliverable(t, d);
  }

  protected read(n: number): void {
    this.reading.update((now) => (now === n ? null : n));
  }

  protected deliveredLabel(s: DeliveredState): string {
    const known = DELIVERED_LABELS[s];
    return known ? tr(known) : s;
  }

  protected deliveredTone(s: DeliveredState): string {
    switch (s) {
      case 'ok':
        return 'ok';
      case 'notChecked':
        return '';
      default:
        return 'danger';
    }
  }

  /** What each state means, said on hover. */
  protected deliveredWhy(s: DeliveredState): string {
    switch (s) {
      case 'ok':
        return tr('There, not empty, and changed by its work.');
      case 'missing':
        return tr('Not there when its task finished.');
      case 'empty':
        return tr('There, with nothing in it.');
      case 'unchanged':
        return tr('The same as where its work started.');
      case 'notAFile':
        return tr('A link, a folder or a submodule, not a file.');
      default:
        return tr('Mother Claude could not check it: it kept nothing from being done.');
    }
  }

  protected size(n: number): string {
    return formatBytes(n);
  }

  protected acceptanceLabel(r: AcceptanceResult): string {
    return tr(ACCEPTANCE_LABELS[r.status] ?? ACCEPTANCE_LABELS.notRun);
  }

  protected acceptanceTone(r: AcceptanceResult): string {
    switch (r.status) {
      case 'passed':
        return 'ok';
      case 'failed':
        return 'danger';
      case 'blocked':
        return 'warn';
      default:
        return '';
    }
  }

  protected filesLine(n: number): string {
    return n === 1 ? tr('1 file') : tr('{n} files', { n });
  }

  /** The files its work changed, as far as Mother Claude named them. */
  protected namesLine(c: WorkChanged): string {
    const names = (c.names ?? []).join(', ');
    const more = c.files - (c.names?.length ?? 0);
    return more > 0 ? tr('{files} and {n} more', { files: names, n: more }) : names;
  }

  /** The tasks its role did meanwhile that some of the change may be of. */
  protected meanwhileNames(c: WorkChanged): string {
    return tasksNamed(c.meanwhile ?? []);
  }

  /** The files it changed that its task does not name. */
  protected outsideLine(c: WorkChanged): string {
    const files = (c.outside ?? []).join(', ');
    const more = (c.outsideTotal ?? 0) - (c.outside?.length ?? 0);
    return more > 0
      ? tr('Not among the files its task names: {files} and {n} more', { files, n: more })
      : tr('Not among the files its task names: {files}', { files });
  }

  /** A task it builds on: its status, and that its work waits to be
   * merged. */
  protected statusOf(t: TeamTask): string {
    return this.toMerge(t)
      ? tr('{status}, to be merged', { status: this.statusLabel(t) })
      : this.statusLabel(t);
  }

  protected toMerge(t: TeamTask): boolean {
    return unmerged(t);
  }

  /** A task's title, when the board has it. */
  protected titleOf(id: number): string {
    return this.tasks().find((t) => t.id === id)?.title ?? '';
  }

  protected goalTitle(id: number): string {
    return this.goals().find((g) => g.id === id)?.title ?? '';
  }

  protected goalOf(t: TeamTask): TeamGoal | undefined {
    return t.goalId === undefined ? undefined : this.goals().find((g) => g.id === t.goalId);
  }

  protected roleName(id: string): string {
    return roleTitles(this.team(), [id]);
  }

  /** The role select's value: its role, else its kind. */
  protected roleValue(t: TeamTask): string {
    if (t.role) return t.role;
    return t.kind ? this.kindValue(t.kind) : '';
  }

  protected kindValue(kind: string): string {
    return KIND + kind;
  }

  /** Give it to a role, or back to any role of a kind. */
  protected reassign(value: string): void {
    void this.patch(value.startsWith(KIND) ? { kind: value.slice(KIND.length) } : { role: value });
  }

  protected tone(t: TeamTask): string {
    switch (t.status) {
      case 'done':
        return 'ok';
      case 'failed':
        return 'danger';
      case 'review':
        return 'warn';
      case 'claimed':
      case 'in_progress':
        return 'working';
      default:
        return '';
    }
  }

  protected author(m: TeamMessage): string {
    return messageAuthor(this.team(), m);
  }

  protected recipient(m: TeamMessage): string {
    return messageRecipient(this.team(), m);
  }

  /** The role whose session holds it, else the session's short id. */
  protected holder(session: string): string {
    const r = this.team().roles.find((x) => x.sessionId === session);
    return r ? r.sessionName : session.slice(0, 8);
  }

  protected async patch(patch: TaskPatch): Promise<void> {
    const t = this.task();
    if (!t || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.updateTeamTask(this.team().id, t.id, patch));
    } catch (e) {
      const again = () => void this.patch({ ...patch, confirmLinks: true });
      if (!this.ending.asked(e, 'task', again)) this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected async addNote(): Promise<void> {
    await this.patch({ note: this.note().trim() });
    if (!this.error()) this.note.set('');
  }

  /** Its role looks at the task it set aside now, with what the note says. */
  protected async lookNow(): Promise<void> {
    const note = this.note().trim();
    const toldAt = this.task()?.toldUser?.at;
    await this.patch({ later: 'now', toldAt, ...(note ? { note } : {}) });
    if (!this.error()) this.note.set('');
  }

  protected async sendBack(): Promise<void> {
    await this.patch({
      status: 'todo',
      ...(this.note().trim() ? { note: this.note().trim() } : {}),
      ...(this.escalate() ? { escalate: true } : {}),
    });
    if (!this.error()) this.note.set('');
  }

  /** What it builds on, as typed, once the field is left (or Enter). */
  protected async saveDepends(): Promise<void> {
    const t = this.task();
    const { ids, problem } = this.depends();
    if (!t || problem) return;
    const now = t.dependsOn ?? [];
    if (ids.length === now.length && ids.every((d, i) => d === now[i])) return;
    await this.patch({ dependsOn: ids });
  }

  /** Answer what its holder needs: the answer goes to it as a note. */
  protected async answer(): Promise<void> {
    const text = this.note().trim();
    if (!text) return;
    await this.patch({ blocked: '', note: text });
    if (!this.error()) this.note.set('');
  }

  /** Decline a worker's proposal (the note, if any, says why). */
  protected async decline(): Promise<void> {
    await this.patch({
      status: 'cancelled',
      ...(this.note().trim() ? { note: this.note().trim() } : {}),
    });
    if (!this.error()) this.note.set('');
  }

  /** Its work is merged as another commit, or is not to be merged. */
  protected async sayMerged(): Promise<void> {
    const sure = tr(
      'Say that its work is merged, or is not to be? What waits for it then starts from the team’s code as it is now.',
    );
    if (confirm(sure)) await this.patch({ merged: true });
  }

  protected async cancel(): Promise<void> {
    // (Another team's work on it is asked about by itself.)
    const ask = tr('Cancel this task? Its session is told to stop working on it.');
    if (!this.task()?.team && !confirm(ask)) return;
    await this.patch({ status: 'cancelled' });
  }
}
