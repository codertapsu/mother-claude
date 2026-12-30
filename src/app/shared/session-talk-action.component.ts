import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { TPipe } from '../core/i18n/t.pipe';
import { runsUnapproved, sessionTalkInput, sessionTalkLeaves } from '../core/session-talk';
import { IconComponent } from './icon.component';

/**
 * What a session asks to do with another one (the pending card's body for
 * a `session` card, docs/MCP.md "Sessions working together"): which session
 * — its project, folder and computer, whether it runs — and what it would
 * read, send or ask, or where a new session would start with what.
 */
@Component({
  selector: 'mc-session-talk-action',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    @if (view(); as v) {
      @if (leaves()) {
        <p class="leaves"><mc-icon name="info" [size]="14" /> {{ leaves() }}</p>
      }
      <dl class="kv">
        @if (v.session) {
          <dt>{{ 'Session' | t }}</dt>
          <dd>
            {{ v.sessionName }}
            <span class="muted small">{{ v.live ? ('running' | t) : ('not running' | t) }}</span>
            <span class="mono muted small block">{{ v.session }}</span>
          </dd>
        }
        @if (v.sessionProject) {
          <dt>{{ 'Project' | t }}</dt>
          <dd>{{ v.sessionProject }}</dd>
        }
        @if (v.folder) {
          <dt>{{ 'Folder' | t }}</dt>
          <dd class="mono">{{ v.folder }}</dd>
        }
        <dt>{{ 'Computer' | t }}</dt>
        <dd>{{ v.here ? ('This one' | t) : v.computer }}</dd>
        @switch (v.action) {
          @case ('list') {
            <dt>{{ 'Sees' | t }}</dt>
            <dd>
              {{ 'Your sessions’ names, projects and computers, and whether they run' | t }}
              <span class="muted small block">{{
                'Not what was said in them: each of those is asked about.' | t
              }}</span>
            </dd>
          }
          @case ('read') {
            <dt>{{ 'Reads' | t }}</dt>
            <dd>
              {{ 'Its last {n} messages' | t: { n: v.last ?? 10 } }}
              @if (v.tools) {
                <span class="block">{{
                  'With what its tools did and returned: commands, files, pages.' | t
                }}</span>
              }
              <span class="muted small block">{{ 'Nothing is sent to it.' | t }}</span>
            </dd>
          }
          @case ('picture') {
            <dt>{{ 'Picture' | t }}</dt>
            <dd>
              <pre class="msg">{{ v.message }}</pre>
              <span class="muted small block">{{
                v.here
                  ? ('Saved in the folder above, never over a file. It uses your ChatGPT plan.' | t)
                  : ('Saved in the folder above on this computer, never over a file. It uses the ChatGPT plan signed in on {computer}.'
                    | t: { computer: v.computer })
              }}</span>
            </dd>
          }
          @case ('start') {
            <dt>{{ 'First message' | t }}</dt>
            <dd>
              <pre class="msg">{{ v.message }}</pre>
              <span class="muted small block">{{
                (v.toChatGpt
                  ? 'A new ChatGPT conversation Mother Claude runs, in the folder above.'
                  : 'A new session Mother Claude runs, in the folder above.'
                ) | t
              }}</span>
            </dd>
          }
          @default {
            <dt>{{ v.action === 'ask' ? ('Question' | t) : ('Message' | t) }}</dt>
            <dd>
              <pre class="msg">{{ v.message }}</pre>
              <span class="muted small block">{{
                (v.action !== 'ask'
                  ? 'It reaches the session saying which session sent it and how to answer.'
                  : v.later
                    ? 'It reaches the session saying which session asks; the answer comes to this session by itself, as a message.'
                    : 'It reaches the session saying which session asks; this session waits for the answer.'
                ) | t
              }}</span>
              @if (v.live === false) {
                <span class="muted small block">{{
                  'It is not running: the message continues it as a session Mother Claude runs.' | t
                }}</span>
              }
            </dd>
          }
        }
        @if (v.permissionMode) {
          <dt>{{ 'Permission mode' | t }}</dt>
          <dd [class.warn]="unapproved()">
            <span class="mono">{{ v.permissionMode }}</span>
          </dd>
        }
      </dl>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .kv {
        margin: 0;
      }
      dd {
        overflow-wrap: anywhere;
      }
      .block {
        display: block;
      }
      .leaves {
        display: flex;
        gap: 0.35rem;
        align-items: baseline;
        margin: 0 0 0.5rem;
        font-size: 0.85rem;
      }
      .leaves mc-icon {
        flex: none;
        align-self: center;
      }
      .warn {
        color: var(--red);
      }
      .msg {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        max-height: 16rem;
        overflow: auto;
        margin: 0;
        font-size: 0.8rem;
        font-family: inherit;
      }
    `,
  ],
})
export class SessionTalkActionComponent {
  readonly input = input<unknown>(undefined);

  protected readonly view = computed(() => sessionTalkInput(this.input()));
  protected readonly leaves = computed(() => {
    const v = this.view();
    return v ? sessionTalkLeaves(v) : '';
  });
  protected readonly unapproved = computed(() => runsUnapproved(this.view()?.permissionMode ?? ''));
}
