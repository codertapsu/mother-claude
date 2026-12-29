import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  linkedSignal,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';

import { DEFAULT_ACCOUNT } from '../../core/accounts';
import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { AccountsService } from '../../core/accounts.service';
import { ListDetailService } from '../../core/list-detail';
import { ProjectSettingsService, projectRef } from '../../core/project-settings';
import { MachineContext } from '../../core/machine-context';
import { accountLocation, anyTarget } from '../../core/move-data';
import { StorageService } from '../../core/storage.service';
import { NoticeService } from '../../core/notice.service';
import { PinsService } from '../../core/pins.service';
import { PushService } from '../../core/push.service';
import { RealtimeService, connectionDetail, connectionLabel } from '../../core/realtime.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { JobView, LaunchOverrides, SessionPushPref, SessionSummary } from '../../core/models';
import { AccountChipComponent } from '../../shared/account-chip.component';
import { ActivityLineComponent } from '../../shared/activity-line.component';
import { capRename, capTerminal } from '../../shared/caps';
import { ChipComponent } from '../../shared/chip.component';
import { ContinueOnSheetComponent, canContinue } from '../../shared/continue-on-sheet.component';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { IconComponent } from '../../shared/icon.component';
import { KeepCopySheetComponent } from '../../shared/keep-copy-sheet.component';
import { LaunchOptionsComponent } from '../../shared/launch-options.component';
import {
  DeleteDataSheetComponent,
  DeleteStart,
  deletedIds,
} from '../../shared/delete-data-sheet.component';
import { MoveDataSheetComponent, MoveStart } from '../../shared/move-data-sheet.component';
import { MoveSessionSheetComponent } from '../../shared/move-session-sheet.component';
import { MachinesService } from '../../core/machines.service';
import { MovesService } from '../../core/moves.service';
import { RemoteSessionsService } from '../../core/remote-sessions.service';
import { sessionLink } from '../../core/session-links';
import { SheetComponent } from '../../shared/sheet.component';
import { StatusPillComponent } from '../../shared/status-pill.component';
import { runningTasks, switchMode } from '../../shared/switch-account';
import { SwitchAccountSheetComponent } from '../../shared/switch-account-sheet.component';
import { SwitchPendingComponent } from '../../shared/switch-pending.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { UsagePausedLineComponent } from '../../shared/usage-paused-line.component';
import { sessionName } from '../../shared/util';
import { PauseSheetComponent } from './pause-sheet.component';
import { SessionContext } from './session-context';

/**
 * The session page's sticky top row: back, name, status, the Claude
 * account (while there are several) and what it is doing right now (with
 * elapsed time), the connection state when it isn't Live, and a ⋮ menu in
 * four headed groups (docs/UI-REDESIGN.md §6.8). Under it, a switch of
 * account waiting for the turn's end, and a pause holding the session —
 * near a plan limit or by hand (`mc-usage-paused-line`, with *Resume this
 * session*). The menu's groups:
 *
 * - **Continue** — *Continue here* (as a new session while it runs where
 *   it is; a sheet with the launch options), *Bring back to this …*,
 *   *Switch account…*, *Continue on another account…*, *Continue on
 *   another computer…*, *Keep a copy on…*;
 * - **Organize** — *Pin to the top* (of Sessions) or *Unpin*, *Rename…*,
 *   *Move or copy…* it or its project to
 *   another account or a storage, *Project settings…* (its project's
 *   settings sheet, docs/UI-REDESIGN.md §9), *Delete…*;
 * - **This session** — *Pause this session* (at a safe moment; the sheet
 *   asks first while work runs, `mc-pause-sheet`) or *Resume this
 *   session*, its notifications (a phone), *Terminal view*, *Open in VS
 *   Code*, *Session info*, the resume command to copy;
 * - **Its process** — a background job's *Stop*, *Restart* and *Remove*.
 *
 * Beside its list on a wide screen (docs/UI-REDESIGN.md §9) back is ✕,
 * which closes it (as Esc does) and leaves the list on its own.
 *
 * 48 px tall on phones. Another computer's session shows that computer's
 * chip, and its menu leaves out what only that computer does (its
 * accounts, moving, copying, deleting, removing, notifications here),
 * saying so in one line. The sheet that moves a session to another
 * computer lives here (docs/PLAN-MACHINES.md §5.8): the *Lives on …*
 * banner opens it too, and it outlives the banner.
 */
@Component({
  selector: 'mc-session-header',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    FormsModule,
    RouterLink,
    AccountChipComponent,
    ActivityLineComponent,
    ChipComponent,
    ContinueOnSheetComponent,
    CopyButtonComponent,
    IconComponent,
    KeepCopySheetComponent,
    LaunchOptionsComponent,
    DeleteDataSheetComponent,
    PauseSheetComponent,
    MoveDataSheetComponent,
    MoveSessionSheetComponent,
    SheetComponent,
    StatusPillComponent,
    SwitchAccountSheetComponent,
    SwitchPendingComponent,
    TimeAgoComponent,
    TPipe,
    UsagePausedLineComponent,
  ],
  template: `
    @if (ctx.session(); as s) {
      <div class="bar">
        @if (beside()) {
          <button
            class="btn ghost icon-only back"
            type="button"
            [attr.aria-label]="'Close' | t"
            [title]="'Close (Esc)' | t"
            (click)="closeBeside()"
          >
            <mc-icon name="x" />
          </button>
        } @else {
          <a
            class="btn ghost icon-only back"
            routerLink="/"
            [attr.aria-label]="'Back to sessions' | t"
          >
            <mc-icon name="back" />
          </a>
        }
        <div class="titles">
          <div class="nameline">
            <h1 class="name">{{ name() }}</h1>
            <mc-status-pill
              class="pill"
              [status]="s.status"
              [live]="s.live"
              [activity]="s.activity"
            />
            @if (ctx.chatGpt()) {
              <mc-chip class="gchip" tone="green">ChatGPT</mc-chip>
            }
            @if (machine; as m) {
              <mc-chip class="mchip" icon="monitor" [attr.title]="m.name()">{{ m.name() }}</mc-chip>
            }
            @if (s.account; as a) {
              <mc-account-chip class="acct" [account]="a" />
            }
          </div>
          <mc-activity-line class="act" [activity]="s.activity" />
        </div>
        @if (connection() !== 'open') {
          <button
            type="button"
            class="conn"
            [attr.data-state]="connection()"
            [attr.aria-label]="'Connection: {state}' | t: { state: connText() }"
            (click)="connSheet.set(true)"
          >
            <span class="conn-dot" aria-hidden="true"></span>
            <span class="conn-text">{{ connText() }}</span>
          </button>
        } @else {
          <span class="conn live" data-state="open" [title]="'Live' | t">
            <span class="conn-dot" aria-hidden="true"></span>
            <span class="visually-hidden">{{
              'Connection: {state}' | t: { state: ('Live' | t) }
            }}</span>
          </span>
        }
        <button
          class="btn ghost icon-only"
          type="button"
          [attr.aria-label]="'Session menu' | t"
          aria-haspopup="dialog"
          (click)="openMenu()"
        >
          <mc-icon name="moreV" />
        </button>
      </div>
      <mc-switch-pending [session]="s" />
      <!-- Held by a pause: near a plan limit, or by hand. Its Resume
           resumes this session alone. -->
      <mc-usage-paused-line
        [session]="s"
        [machine]="!!machine"
        [busy]="ctx.pauseBusy()"
        [canAct]="ctx.canAct()"
        (askResume)="ctx.resumePaused()"
        (askPauseNow)="ctx.pauseNow()"
      />

      <mc-sheet [open]="menu()" [title]="name()" (closed)="menu.set(false)">
        <div class="menu">
          <!-- Where it goes on: here, on another account or computer. -->
          @if (continueGroup()) {
            <h2 class="group">{{ 'Continue' | t }}</h2>
            @if (chatGptOffered()) {
              <button class="item" type="button" data-act="chatgpt" (click)="workWithChatGpt()">
                <mc-icon name="chat" [size]="18" />
                <span>{{ 'Work with ChatGPT on this…' | t }}</span>
              </button>
            }
            @if (continueHereOffered()) {
              <button class="item" type="button" (click)="openContinueHere()">
                <mc-icon name="play" [size]="18" />
                <span>{{ continueHereLabel() }}</span>
              </button>
            }
            @if (ctx.chatGpt()) {
              <button class="item" type="button" data-act="copy" (click)="goOnInACopy()">
                <mc-icon name="copy" [size]="18" />
                <span>{{ 'Go on in a copy' | t }}</span>
                <span class="note">{{ 'this one stays as it is' | t }}</span>
              </button>
            }
            @if (bringBackOffered()) {
              <button class="item" type="button" (click)="openComputerMove('back')">
                <mc-icon name="download" [size]="18" />
                <span>{{ bringBackLabel() }}</span>
              </button>
            }
            @if (switchOffered()) {
              <button class="item" type="button" (click)="openSwitch()">
                <mc-icon name="refresh" [size]="18" />
                <span>{{ 'Switch account…' | t }}</span>
              </button>
            }
            @if (continueOnOffered()) {
              <button class="item" type="button" (click)="openContinueOn()">
                <mc-icon name="user" [size]="18" />
                <span>{{ 'Continue on another account…' | t }}</span>
              </button>
            }
            @if (computerMoveOffered()) {
              <button class="item" type="button" (click)="openComputerMove('away')">
                <mc-icon name="monitor" [size]="18" />
                <span>{{ 'Continue on another computer…' | t }}</span>
              </button>
            }
            @if (keepCopyOffered()) {
              <button class="item" type="button" (click)="openKeepCopy()">
                <mc-icon name="copy" [size]="18" />
                <span>{{ 'Keep a copy on…' | t }}</span>
              </button>
            }
          }

          <!-- Its name and its data. -->
          <h2 class="group">{{ 'Organize' | t }}</h2>
          <button class="item" type="button" [attr.aria-pressed]="pinned()" (click)="togglePin()">
            <mc-icon name="pin" [size]="18" />
            <span>{{ pinned() ? ('Unpin' | t) : ('Pin to the top' | t) }}</span>
          </button>
          <button class="item" type="button" (click)="startRename()">
            <mc-icon name="edit" [size]="18" />
            <span>{{ 'Rename…' | t }}</span>
            @if (renameMode() === 'alias') {
              <span class="note">{{ 'only in Mother Claude' | t }}</span>
            }
          </button>
          @if (moveOffered()) {
            <button class="item" type="button" (click)="openMoveCopy('session')">
              <mc-icon name="move" [size]="18" />
              <span>{{ 'Move or copy…' | t }}</span>
            </button>
            <button class="item" type="button" (click)="openMoveCopy('project')">
              <mc-icon name="folder" [size]="18" />
              <span>{{ 'Move or copy this project…' | t }}</span>
            </button>
          }
          @if (!machine) {
            <button class="item" type="button" (click)="openProjectSettings()">
              <mc-icon name="settings" [size]="18" />
              <span>{{ 'Project settings…' | t }}</span>
            </button>
          }
          @if (ctx.chatGpt()) {
            @if (!machine) {
              <button class="item" type="button" data-act="forget" (click)="takeOut()">
                <mc-icon name="xCircle" [size]="18" />
                <span>{{ 'Take it out of this list' | t }}</span>
                <span class="note">{{ 'ChatGPT keeps it' | t }}</span>
              </button>
            }
          } @else if (machine; as m) {
            <p class="item static elsewhere">
              <mc-icon name="monitor" [size]="18" />
              <span>{{
                'Switching its account, moving, copying and deleting it are done on {name}.'
                  | t: { name: m.name() }
              }}</span>
            </p>
          } @else {
            <button class="item" type="button" (click)="openDelete()">
              <mc-icon name="trash" [size]="18" />
              <span>{{ 'Delete…' | t }}</span>
            </button>
          }

          <!-- Pausing it, looking at it, and being told about it. -->
          <h2 class="group">{{ 'This session' | t }}</h2>
          @if (ctx.paused(); as p) {
            <button
              class="item"
              type="button"
              data-act="resume"
              [disabled]="ctx.pauseBusy() || !ctx.canAct()"
              (click)="resumeFromMenu()"
            >
              <mc-icon name="play" [size]="18" />
              <span>{{
                p.state === 'pausing' ? ("Don't pause" | t) : ('Resume this session' | t)
              }}</span>
            </button>
          } @else if (ctx.pauseOffered()) {
            <button
              class="item"
              type="button"
              data-act="pause"
              [disabled]="ctx.pauseBusy() || !ctx.canAct()"
              (click)="pauseFromMenu()"
            >
              <mc-icon name="pauseCircle" [size]="18" />
              <span>{{ 'Pause this session' | t }}</span>
              <span class="note">{{ 'at a safe moment' | t }}</span>
            </button>
          }
          @if (pushAvailable()) {
            <div class="item static">
              <mc-icon [name]="pushPref() === 'mute' ? 'bellOff' : 'bell'" [size]="18" />
              <span class="push-label">{{ 'Notifications' | t }}</span>
              <div
                class="segmented"
                role="group"
                [attr.aria-label]="'Notifications for this session' | t"
              >
                <button
                  type="button"
                  [attr.aria-pressed]="pushPref() === 'follow'"
                  (click)="setPush('follow')"
                >
                  {{ 'Follow' | t }}
                </button>
                <button
                  type="button"
                  [attr.aria-pressed]="pushPref() === ''"
                  (click)="setPush(null)"
                >
                  {{ 'Default||setting' | t }}
                </button>
                <button
                  type="button"
                  [attr.aria-pressed]="pushPref() === 'mute'"
                  (click)="setPush('mute')"
                >
                  {{ 'Mute' | t }}
                </button>
              </div>
            </div>
            @if (s.live && s.status !== 'idle' && s.status !== 'ended') {
              <button class="item" type="button" (click)="toggleTurnFinished()">
                <mc-icon name="bell" [size]="18" />
                <span>{{
                  turnArmed()
                    ? ("Don't notify when this turn finishes" | t)
                    : ('Notify me when this turn finishes' | t)
                }}</span>
              </button>
            }
          }
          @if (terminal()) {
            <button class="item" type="button" (click)="openTerminal()">
              <mc-icon name="terminal" [size]="18" />
              <span>{{ 'Terminal view' | t }}</span>
            </button>
          }
          @if (vscodeUrl(); as url) {
            <a class="item" [href]="url">
              <mc-icon name="external" [size]="18" />
              <span>{{ 'Open in VS Code' | t }}</span>
            </a>
          }
          <!-- Another computer's: whether it shows on this one (this
               computer's choice; it goes on there either way). -->
          @if (machine; as m) {
            @if (shownHere() === false) {
              <button class="item" type="button" (click)="setShownHere(true)">
                <mc-icon name="download" [size]="18" />
                <span>{{ 'Sync to this {computer}' | t: { computer: computer() } }}</span>
              </button>
            } @else {
              <button class="item" type="button" (click)="setShownHere(false)">
                <mc-icon name="xCircle" [size]="18" />
                <span>{{ 'Stop syncing to this {computer}' | t: { computer: computer() } }}</span>
                <span class="note">{{ 'it goes on on {name}' | t: { name: m.name() } }}</span>
              </button>
            }
          }
          <button class="item" type="button" (click)="showInfo()">
            <mc-icon name="info" [size]="18" />
            <span>{{ 'Session info' | t }}</span>
          </button>
          @if (ctx.chatGpt()) {
            @if (s.control.lifecycle.stop) {
              <button class="item" type="button" data-act="close" (click)="lifecycle('stop')">
                <mc-icon name="stop" [size]="18" />
                <span>{{ 'Close it here' | t }}</span>
                <span class="note">{{ 'the ChatGPT app can write in it then' | t }}</span>
              </button>
            }
          } @else {
            <div class="item static">
              <mc-icon name="terminal" [size]="18" />
              <span class="mono ellipsis">claude --resume {{ s.id.slice(0, 8) }}…</span>
              <mc-copy-button [text]="'claude --resume ' + s.id" [label]="'Copy' | t" />
            </div>
          }

          <!-- The process that runs it: a background job's. -->
          @if (
            !ctx.chatGpt() &&
            (s.control.lifecycle.stop || s.control.lifecycle.respawn || rmOffered())
          ) {
            <h2 class="group">{{ 'Its process' | t }}</h2>
            <div class="lifecycle">
              @if (s.control.lifecycle.stop) {
                <button class="btn" type="button" (click)="lifecycle('stop')">
                  <mc-icon name="stop" [size]="14" /> {{ 'Stop' | t }}
                </button>
              }
              @if (s.control.lifecycle.respawn) {
                <button class="btn" type="button" (click)="lifecycle('respawn')">
                  <mc-icon name="refresh" [size]="14" /> {{ 'Restart' | t }}
                </button>
              }
              @if (rmOffered()) {
                <button
                  class="btn danger"
                  type="button"
                  [disabled]="!ctx.canDangerous()"
                  (click)="remove()"
                >
                  <mc-icon name="trash" [size]="14" />
                  {{ confirmRm() ? ('Tap again to remove' | t) : ('Remove' | t) }}
                </button>
              }
            </div>
            @if (rmOffered() && !ctx.canDangerous()) {
              <p class="muted small why">
                {{
                  'Removing needs the {computer}, or a device allowed to take dangerous actions.'
                    | t: { computer: computer() }
                }}
              </p>
            }
          }
        </div>
      </mc-sheet>

      <!-- Continue here: as a new session while it runs where it is, with
           launch options. -->
      <mc-sheet
        [open]="continuing()"
        [title]="continueHereLabel()"
        (closed)="continuing.set(false)"
      >
        <!-- Made when it opens: the launch options read the defaults. -->
        @if (continuing()) {
          <div class="continue">
            <p class="muted">
              {{
                s.live
                  ? ('It keeps running where it is; you drive a copy from here, with full control.'
                    | t)
                  : s.role
                    ? ('It goes on as the {role} role of the team on {team}, with the team’s settings for it.'
                      | t: { role: s.role.title, team: s.role.label })
                    : ('Resume this conversation as a session Mother Claude controls fully.' | t)
              }}
            </p>
            @if (s.live || !s.role) {
              <details class="copts">
                <summary>{{ 'Launch options (model · effort · mode)' | t }}</summary>
                <mc-launch-options [account]="s.account?.id ?? ''" (changed)="overrides = $event" />
              </details>
            }
            <div class="row">
              <button class="btn primary" type="button" (click)="continueHere()">
                {{ continueHereLabel() }}
              </button>
              <button class="btn ghost" type="button" (click)="continuing.set(false)">
                {{ 'Cancel' | t }}
              </button>
            </div>
          </div>
        }
      </mc-sheet>

      <mc-sheet [open]="renaming()" [title]="'Rename session' | t" (closed)="renaming.set(false)">
        @if (renameMode() === 'none') {
          <p class="muted">{{ "This session can't be renamed from here." | t }}</p>
        } @else {
          <form class="rename" (submit)="saveRename($event)">
            <label class="field">
              <span class="field-label">{{ 'Name' | t }}</span>
              <input
                name="name"
                [ngModel]="renameText()"
                (ngModelChange)="renameText.set($event)"
                maxlength="120"
                autocomplete="off"
              />
            </label>
            @if (renameMode() === 'alias') {
              <p class="muted small">
                {{
                  'Only in Mother Claude: this session belongs to {app}, which keeps its own name.'
                    | t: { app: s.surface === 'vscode' ? 'VS Code' : ('another program' | t) }
                }}
              </p>
            }
            <div class="row">
              <button class="btn primary" type="submit" [disabled]="!renameText().trim()">
                {{ 'Save' | t }}
              </button>
              <button class="btn ghost" type="button" (click)="renaming.set(false)">
                {{ 'Cancel' | t }}
              </button>
            </div>
          </form>
        }
      </mc-sheet>

      <!-- Continue on another computer, or bring it back (docs/PLAN-MACHINES.md
           §5.8): started on the computer it lives on. -->
      <mc-move-session-sheet
        [open]="computerMove() !== null"
        [session]="computerMoveSession()"
        [at]="computerMoveAt()"
        [to]="computerMove() === 'back' ? moves.selfId() : null"
        [since]="computerMove() === 'back' ? leftHereAt() : null"
        (closed)="computerMove.set(null)"
      />

      <!-- Pause: what runs in it, to confirm. -->
      <mc-pause-sheet />

      <!-- Keep a copy on another computer (docs/PLAN-MACHINES.md §5.9). -->
      <mc-keep-copy-sheet [open]="keepCopy()" [session]="s.id" (closed)="keepCopy.set(false)" />

      <mc-sheet [open]="connSheet()" [title]="'Connection' | t" (closed)="connSheet.set(false)">
        <p>
          <strong>{{ connText() }}</strong> — {{ connDetail() }}
        </p>
        @if (lastData()) {
          <p class="muted small">{{ 'Updated' | t }} <mc-time [ms]="lastData()" /></p>
        }
        <button class="btn" type="button" (click)="reconnect()">
          <mc-icon name="refresh" [size]="15" /> {{ 'Reconnect now' | t }}
        </button>
      </mc-sheet>

      @if (!machine) {
        <!-- This computer's accounts and data: another computer's session
             has none of them here. -->
        <mc-continue-on-sheet
          [open]="continueOn()"
          [sessions]="continueOnSessions()"
          [suggested]="continueOnSuggestion()"
          (closed)="continueOn.set(false)"
        />
        <mc-switch-account-sheet
          [open]="switching()"
          [sessions]="continueOnSessions()"
          [suggested]="continueOnSuggestion()"
          [tasks]="taskCount()"
          (closed)="switching.set(false)"
        />

        @if (moveOffered()) {
          <mc-move-data-sheet
            [open]="!!ctx.moveCopy()"
            [start]="moveStart()"
            (closed)="ctx.moveCopy.set(null)"
          />
        }
        <mc-delete-data-sheet
          [open]="!!deleteStart()"
          [start]="deleteStart()"
          (closed)="deleteClosed($event)"
        />
      }
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .bar {
        display: flex;
        align-items: center;
        gap: 0.35rem;
        min-height: 48px;
        padding: 0 0.25rem;
      }
      .titles {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        justify-content: center;
      }
      .nameline {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        min-width: 0;
      }
      .name {
        margin: 0;
        font-size: 1rem;
        line-height: 1.25;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        min-width: 0;
      }
      /* The title gives way first; a long account name ellipses at 45 %. */
      .acct {
        flex: 0 0 auto;
        max-width: 45%;
      }
      .gchip {
        flex: 0 0 auto;
      }
      .mchip {
        flex: 0 1 auto;
        max-width: 35%;
      }
      .item.elsewhere {
        margin: 0;
        font-size: 0.85rem;
        color: var(--muted);
      }
      .act {
        font-size: 0.75rem;
      }
      .conn {
        appearance: none;
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
        min-height: var(--tap);
        padding: 0 0.35rem;
        border: 0;
        background: none;
        font: inherit;
        font-size: 0.72rem;
        color: var(--muted);
        white-space: nowrap;
        cursor: pointer;
      }
      .conn.live {
        min-width: 1rem;
        justify-content: center;
        cursor: default;
      }
      .conn-dot {
        width: 0.55rem;
        height: 0.55rem;
        border-radius: 50%;
        background: var(--faint);
      }
      [data-state='open'] .conn-dot {
        background: var(--green);
      }
      [data-state='limited'] .conn-dot {
        background: var(--blue);
      }
      [data-state='connecting'] .conn-dot,
      [data-state='reconnecting'] .conn-dot {
        background: var(--amber);
        color: var(--amber);
        animation: mc-pulse 1.4s ease-out infinite;
      }
      [data-state='offline'] .conn-dot,
      [data-state='unreachable'] .conn-dot,
      [data-state='unpaired'] .conn-dot {
        background: var(--red);
      }
      .menu {
        display: flex;
        flex-direction: column;
      }
      .item {
        appearance: none;
        display: flex;
        align-items: center;
        gap: 0.75rem;
        min-height: var(--tap);
        padding: 0.4rem 0.25rem;
        border: 0;
        border-top: 1px solid var(--border);
        background: none;
        color: var(--text);
        font: inherit;
        text-align: left;
        text-decoration: none;
        cursor: pointer;
        flex-wrap: wrap;
      }
      .item:first-child {
        border-top: 0;
      }
      .item.static {
        cursor: default;
      }
      .item > span {
        flex: 1;
        min-width: 0;
      }
      /* Its name stays on one line: the choices go under it when both
         don't fit (longer names, as in Vietnamese). */
      .item > .push-label {
        flex: 1 0 auto;
      }
      .item mc-icon {
        color: var(--muted);
      }
      .note {
        flex: 0 0 auto !important;
        font-size: 0.75rem;
        color: var(--faint);
      }
      /* A group's heading; the items under it are divided by lines. */
      .group {
        margin: 1.1rem 0 0.15rem;
      }
      .group:first-child {
        margin-top: 0;
      }
      .group + .item {
        border-top: 0;
      }
      .lifecycle {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        padding-top: 0.4rem;
      }
      .why {
        margin: 0.5rem 0 0;
      }
      .continue {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .continue p {
        margin: 0;
      }
      .copts summary {
        cursor: pointer;
        font-size: 0.85rem;
        color: var(--muted);
        min-height: 32px;
      }
      .rename {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }
      @media (max-width: 767px) {
        .pill {
          display: none;
        }
      }
      @media (min-width: 768px) {
        .bar {
          min-height: 60px;
        }
        .name {
          font-size: 1.15rem;
        }
        .act {
          font-size: 0.85rem;
        }
      }
    `,
  ],
})
export class SessionHeaderComponent {
  protected readonly ctx = inject(SessionContext);
  /** Another computer's session (none: this computer's). */
  protected readonly machine = inject(MachineContext, { optional: true });
  private realtime = inject(RealtimeService);
  private push = inject(PushService);
  private notices = inject(NoticeService);
  private accounts = inject(AccountsService);
  private storage = inject(StorageService);
  private router = inject(Router);
  private listDetail = inject(ListDetailService);
  private projectSettings = inject(ProjectSettingsService);
  /** It shows beside its list (wide screens): ✕ closes it. */
  protected readonly beside = this.listDetail.split;
  /** The delete dialog with this conversation (null: closed). */
  protected readonly deleteStart = signal<DeleteStart | null>(null);

  private readonly chatGptPlaces = inject(ChatGptPlacesService);
  protected readonly menu = signal(false);
  private readonly pins = inject(PinsService);
  /** Pinned to the top of Sessions. */
  protected readonly pinned = computed(() =>
    this.pins.isPinned(this.ctx.id(), this.machine?.id ?? null),
  );
  /** The *Continue here* sheet is open. */
  protected readonly continuing = signal(false);
  /** Its launch options (model, effort, mode). */
  protected overrides: LaunchOverrides = {};
  /** The "Continue on another account" choice is open. */
  protected readonly continueOn = signal(false);
  protected readonly renaming = signal(false);
  protected readonly renameText = signal('');
  protected readonly confirmRm = signal(false);
  protected readonly connSheet = signal(false);
  private rmTimer?: ReturnType<typeof setTimeout>;

  protected readonly name = computed(() => {
    const s = this.ctx.session();
    return s ? sessionName(s) : '';
  });
  protected readonly connection = this.realtime.connection;
  protected readonly connText = computed(() => connectionLabel(this.connection()));
  protected readonly connDetail = computed(() => connectionDetail(this.connection()));
  protected readonly lastData = this.realtime.lastDataAt;
  protected readonly renameMode = computed(() => {
    const s = this.ctx.session();
    return capRename(s?.control, s?.owned);
  });
  protected readonly terminal = computed(() => {
    const s = this.ctx.session();
    return capTerminal(s?.control, s);
  });
  protected readonly pushPref = computed<SessionPushPref | ''>(() =>
    this.push.sessionPref(this.ctx.id()),
  );
  /** Push is per device: the desktop app shows everything live instead.
   * Another computer's sessions notify where they run. */
  protected readonly pushAvailable = computed(() => !this.ctx.isDesktop() && !this.machine);
  protected readonly turnArmed = computed(() => this.push.turnFinishedArmed(this.ctx.id()));
  /** VS Code on this computer: never another computer's session. */
  protected readonly vscodeUrl = computed(() => {
    const s = this.ctx.session();
    return s?.surface === 'vscode' && this.ctx.isDesktop() && !this.machine
      ? `vscode://anthropic.claude-code/open?session=${encodeURIComponent(s.id)}`
      : '';
  });
  /** The desktop's computer, in sentences. */
  protected readonly computer = computerNoun;
  /** *Continue here*: a session Mother Claude doesn't run, with a
   * conversation to go on from. */
  protected readonly continueHereOffered = computed(() => {
    const s = this.ctx.session();
    return !!s && !s.owned && (s.control.fork || s.control.continueOwned);
  });
  /** While it runs where it is, it goes on here as a new session. */
  protected readonly continueHereLabel = computed(() =>
    this.ctx.session()?.live ? tr('Continue here, as a new session') : tr('Continue here'),
  );
  /** A ChatGPT conversation can start that asks this session: one of
   * Claude's, and there is a ChatGPT to use. */
  protected readonly chatGptOffered = computed(
    () => !!this.ctx.session() && !this.ctx.chatGpt() && !!this.chatGptPlaces.best(),
  );
  /** The menu's Continue group has something in it. */
  protected readonly continueGroup = computed(
    () =>
      this.ctx.chatGpt() ||
      this.chatGptOffered() ||
      this.continueHereOffered() ||
      this.bringBackOffered() ||
      this.switchOffered() ||
      this.continueOnOffered() ||
      this.computerMoveOffered() ||
      this.keepCopyOffered(),
  );
  /** Removing a background job: this computer's only. */
  protected readonly rmOffered = computed(
    () => !!this.ctx.session()?.control.lifecycle.rm && !this.machine,
  );
  /** Sessions name an account only while more than the Default exists. */
  protected readonly continueOnOffered = computed(() => {
    const s = this.ctx.session();
    return !!s?.account && !this.machine && canContinue(s);
  });
  /** Switch account: a session that runs here or not at all, or (another
   * app runs it) Continue on instead — while there are several accounts. */
  protected readonly switchOffered = computed(() => {
    const s = this.ctx.session();
    return !!s?.account && !this.machine && (switchMode(s) !== 'elsewhere' || canContinue(s));
  });
  protected readonly switching = signal(false);
  /** The background tasks a switch stops (the detail's, when read). */
  protected readonly taskCount = computed(() => {
    const s = this.ctx.session();
    return s ? runningTasks(s, this.ctx.detail()) : 0;
  });
  protected readonly continueOnSessions = computed(() => {
    const s = this.ctx.session();
    return s ? [s] : [];
  });
  protected readonly continueOnSuggestion = computed(() => {
    const a = this.ctx.session()?.account;
    return a ? (this.accounts.suggestionFor(a)?.id ?? null) : null;
  });
  /** Somewhere to move it: another account, or a storage (the desktop
   * and paired phones alike, docs/ACCOUNTS.md §13.9). */
  protected readonly moveOffered = computed(
    () =>
      !!this.ctx.session() &&
      !this.ctx.chatGpt() &&
      !this.machine &&
      anyTarget(this.accounts.list(), this.storage.list() ?? []),
  );
  /** Move data with the conversation, or every conversation of its folder. */
  /** Move data with the conversation, or every conversation of its folder:
   * taken when it opens (from this menu or the Info tab), as the session
   * may move away, or change account, while it runs. */
  protected readonly moveStart = linkedSignal<'session' | 'project' | null, MoveStart | null>({
    source: () => this.ctx.moveCopy(),
    computation: (kind) => {
      const s = untracked(() => this.ctx.session());
      if (!kind || !s) return null;
      const from = accountLocation(s.account?.id ?? DEFAULT_ACCOUNT);
      return kind === 'project'
        ? { from, what: 'projects', projects: [s.cwd], known: [s] }
        : { from, what: 'sessions', sessions: [s.id], known: [s] };
    },
  });

  // ── Another computer (docs/PLAN-MACHINES.md §5.8, spikes/machines/UX.md §0) ──
  protected readonly moves = inject(MovesService);
  private readonly remoteSessions = inject(RemoteSessionsService);
  /** The move sheet: away to another computer, or back to this one (the
   * *Lives on …* banner opens it too). */
  protected readonly computerMove = this.ctx.computerMove;
  /** Where the session lives now: its lease's computer for this computer's
   * copy of a session that moved away, else the page's own computer. */
  private readonly livesAt = computed<string | null>(() => {
    const lives = this.ctx.session()?.livesOn;
    if (!this.machine && lives) return lives.machine;
    return this.machine?.id ?? null;
  });
  /** …as it was when the sheet opened: the move itself changes it. */
  protected readonly computerMoveAt = linkedSignal<'away' | 'back' | null, string | null>({
    source: () => this.computerMove(),
    computation: () => untracked(() => this.livesAt()),
  });
  /** The session as the computer it lives on shows it. */
  protected readonly computerMoveSession = computed<SessionSummary | null>(() => {
    const s = this.ctx.session() ?? null;
    const at = this.computerMoveAt();
    if (!s || !at || this.machine) return s;
    return (
      this.remoteSessions
        .byId()
        .get(at)
        ?.sessions.find((x) => x.id === s.id) ?? s
    );
  });
  /** When it left this computer, for *Bring back* (this computer's copy
   * says, whichever page shows it). */
  protected readonly leftHereAt = computed(() => {
    const id = this.ctx.id();
    const mine = this.machine ? this.moves.localCopy(id) : this.ctx.session();
    return mine?.livesOn?.since ?? null;
  });
  /** Moves between computers: Machines on here and a computer paired. */
  private readonly computersMove = computed(
    () => this.moves.enabled() && this.moves.peers().length > 0,
  );
  /** *Bring back to this {computer}*: a session another computer runs, or
   * this computer's copy of one that moved away. */
  protected readonly bringBackOffered = computed(() => {
    const s = this.ctx.session();
    // ChatGPT keeps its conversations where they are.
    if (!s || this.ctx.chatGpt() || !this.computersMove() || !this.moves.selfId()) return false;
    const at = this.livesAt();
    if (!at || at === this.moves.selfId()) return false;
    // Another computer's copy of a session that lives elsewhere moves from
    // where it lives.
    if (this.machine && s.livesOn) return false;
    return this.moves.peers().some((p) => p.id === at) && !this.moves.current(s.id);
  });
  protected readonly bringBackLabel = computed(() => {
    const s = this.ctx.session();
    const computer = computerNoun();
    return s && (!this.machine || this.moves.leftHere(s.id))
      ? tr('Bring back to this {computer}', { computer })
      : tr('Continue on this {computer}…', { computer });
  });
  /** *Continue on another computer…*: from where it lives, to the others. */
  protected readonly computerMoveOffered = computed(() => {
    const s = this.ctx.session();
    if (!s || this.ctx.chatGpt() || !this.computersMove()) return false;
    if (s.livesOn || this.moves.current(s.id)) return false;
    const at = this.machine?.id ?? null;
    const self = this.moves.selfId();
    return this.moves.peers().some((p) => p.id !== at && p.id !== self);
  });

  /** *Keep a copy on …*: a session that lives where this page shows it,
   * while Machines is on here and a computer is paired. */
  protected readonly keepCopyOffered = computed(() => {
    const s = this.ctx.session();
    if (!s || this.ctx.chatGpt()) return false;
    return this.computersMove() && !s.livesOn && /^[0-9a-f-]{36}$/.test(s.id);
  });
  protected readonly keepCopy = signal(false);

  constructor() {
    // Whether it is pinned (the menu says Pin or Unpin).
    this.pins.ensureLoaded();
    // Where things can be moved to: the storages count too.
    if (!this.machine) void this.storage.ensureLoaded();
    // Who is paired, for the moves to another computer.
    this.moves.ensureMachines();
    // The composer's `/rename` lands here.
    effect(() => {
      if (this.ctx.openPicker() !== 'rename') return;
      untracked(() => {
        this.ctx.openPicker.set(null);
        this.startRename();
      });
    });
    // Another computer's page of a session that came to this computer
    // while it was open (brought back here, the sheet closed before the
    // move ended): that copy has ended, so its settings and composer are
    // locked. This computer's page takes over, where it runs now. A page
    // opened on such a copy stays (its banner says where it lives); the
    // move sheet, while open, follows on its own when it closes.
    if (this.machine) {
      let seenElsewhere = false;
      effect(() => {
        const s = this.ctx.session();
        const self = this.moves.selfId();
        if (!s || !self) return;
        if (s.livesOn?.machine !== self) {
          seenElsewhere = true;
          return;
        }
        if (!seenElsewhere || this.computerMove()) return;
        seenElsewhere = false;
        untracked(() => void this.router.navigate(sessionLink(s.id, null), { replaceUrl: true }));
      });
    }
  }

  protected openMenu(): void {
    this.menu.set(true);
    if (this.machine) return;
    void this.storage.ensureLoaded();
    if (!this.push.prefs()) void this.push.loadPrefs();
  }

  /** *Work with ChatGPT on this…*: New session, with ChatGPT, told which
   * session to ask. */
  protected workWithChatGpt(): void {
    this.menu.set(false);
    void this.router.navigate(['/new'], {
      queryParams: { assistant: 'chatgpt', about: this.ctx.id(), on: this.machine?.id },
    });
  }

  /** Pin it to the top of Sessions, or unpin it. */
  protected togglePin(): void {
    this.menu.set(false);
    void this.pins.toggle(this.ctx.id(), this.machine?.id ?? null, this.name());
  }

  startRename(): void {
    this.menu.set(false);
    this.renameText.set(this.name());
    this.renaming.set(true);
  }

  protected async saveRename(e: Event): Promise<void> {
    e.preventDefault();
    const name = this.renameText().trim();
    if (!name) return;
    if (await this.ctx.rename(name)) this.renaming.set(false);
  }

  protected openContinueHere(): void {
    this.menu.set(false);
    // The options start from the defaults again, as the sheet shows them.
    this.overrides = {};
    this.continuing.set(true);
  }

  protected continueHere(): void {
    this.continuing.set(false);
    void this.ctx.continueHere(this.overrides);
  }

  /** A ChatGPT conversation: a copy goes on, this one stays as it is. */
  protected goOnInACopy(): void {
    this.menu.set(false);
    void this.ctx.copy();
  }

  /** A ChatGPT conversation out of Mother Claude's list: ChatGPT keeps it,
   * and it can be brought in again (New session). */
  protected takeOut(): void {
    this.menu.set(false);
    void this.ctx.lifecycle('rm');
  }

  protected openContinueOn(): void {
    this.menu.set(false);
    this.continueOn.set(true);
  }

  protected openSwitch(): void {
    this.menu.set(false);
    this.switching.set(true);
  }

  protected openComputerMove(kind: 'away' | 'back'): void {
    this.menu.set(false);
    this.computerMove.set(kind);
  }

  protected openKeepCopy(): void {
    this.menu.set(false);
    this.keepCopy.set(true);
  }

  // ── Another computer's session: whether it shows on this one ──
  private readonly machinesService = inject(MachinesService);
  /** Null while that computer's list has not arrived. */
  protected readonly shownHere = computed(() => {
    const id = this.ctx.id();
    return this.machine && id ? this.remoteSessions.shownHere(this.machine.id, id) : null;
  });

  /** Sync it to this computer, or stop (it goes on there either way; this
   * computer's choice, saved on this computer). */
  protected async setShownHere(synced: boolean): Promise<void> {
    const m = this.machine;
    const id = this.ctx.id();
    if (!m || !id) return;
    this.menu.set(false);
    const words = {
      title: this.name() || id.slice(0, 8),
      computer: computerNoun(),
      name: m.name(),
    };
    try {
      await this.machinesService.setSessionSynced(m.id, id, synced);
      if (synced) {
        this.notices.success(tr('{title} shows on this {computer} again.', words));
      } else {
        this.notices.success(
          tr('{title} no longer shows on this {computer}. It goes on on {name}.', words),
          { action: { label: tr('Undo'), run: () => void this.setShownHere(true) } },
        );
      }
    } catch (e) {
      this.notices.error(
        e,
        undefined,
        synced ? tr('Sync to this {computer}', words) : tr('Stop syncing'),
      );
    }
  }

  /** Delete this conversation, from the account it is recorded as. */
  protected openDelete(): void {
    const s = this.ctx.session();
    this.menu.set(false);
    if (!s) return;
    const from = s.account?.id ?? (this.accounts.multi() ? undefined : DEFAULT_ACCOUNT);
    this.deleteStart.set({
      what: tr('this conversation'),
      groups: [{ ...(from ? { from } : {}), sessions: [s.id] }],
      known: [s],
    });
  }

  /** Deleted (and not undone): there is nothing left to show here. */
  protected deleteClosed(jobs: JobView[]): void {
    this.deleteStart.set(null);
    if (!deletedIds(jobs).has(this.ctx.id())) return;
    if (this.beside()) void this.listDetail.close();
    else void this.router.navigate(['/']);
  }

  protected closeBeside(): void {
    void this.listDetail.close();
  }

  protected openMoveCopy(kind: 'session' | 'project'): void {
    this.menu.set(false);
    this.ctx.moveCopy.set(kind);
  }

  /** Its project's settings sheet (this computer's sessions). */
  protected openProjectSettings(): void {
    const s = this.ctx.session();
    this.menu.set(false);
    if (s) this.projectSettings.open(projectRef(s.cwd, s.projectName));
  }

  protected openTerminal(): void {
    this.menu.set(false);
    this.ctx.terminalOpen.set(true);
  }

  /** *Pause this session*: at once when nothing important runs, else the
   * sheet asks. */
  protected pauseFromMenu(): void {
    this.menu.set(false);
    void this.ctx.pause();
  }

  /** *Resume this session* (or *Don't pause* while it waits for its
   * moment). */
  protected resumeFromMenu(): void {
    this.menu.set(false);
    void this.ctx.resumePaused();
  }

  protected showInfo(): void {
    this.menu.set(false);
    this.ctx.tab.set('info');
  }

  protected async setPush(pref: SessionPushPref | null): Promise<void> {
    try {
      await this.push.setSessionPref(this.ctx.id(), pref);
      this.notices.success(
        pref === 'follow'
          ? tr('You will be notified about everything in this session.')
          : pref === 'mute'
            ? tr('Notifications from this session are muted.')
            : tr('This session uses your notification settings.'),
      );
    } catch (e) {
      this.notices.error(e, undefined, tr('Notifications'));
    }
  }

  protected async toggleTurnFinished(): Promise<void> {
    const on = !this.turnArmed();
    this.menu.set(false);
    try {
      await this.push.setTurnFinished(this.ctx.id(), on);
      this.notices.success(
        on
          ? tr("You'll get a notification when this turn finishes (even if the session is muted).")
          : tr('No notification for this turn.'),
      );
    } catch (e) {
      this.notices.error(e, undefined, tr('Notifications'));
    }
  }

  protected lifecycle(action: 'stop' | 'respawn'): void {
    this.menu.set(false);
    void this.ctx.lifecycle(action);
  }

  protected remove(): void {
    if (!this.confirmRm()) {
      this.confirmRm.set(true);
      clearTimeout(this.rmTimer);
      this.rmTimer = setTimeout(() => this.confirmRm.set(false), 4000);
      return;
    }
    this.confirmRm.set(false);
    this.menu.set(false);
    void this.ctx.lifecycle('rm');
  }

  protected reconnect(): void {
    this.connSheet.set(false);
    this.realtime.reconnectNow();
  }
}
