import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { browserActionView, fileSize } from '../core/browser';
import { tr } from '../core/i18n/i18n';
import { TPipe } from '../core/i18n/t.pipe';
import { IconComponent } from './icon.component';

/** English: translated where they are read (`verb`). */
const VERBS: Record<string, string> = {
  navigate: 'Open a page',
  'tabs.open': 'Open a page in a new tab',
  click: 'Click',
  dblclick: 'Double-click',
  hover: 'Hover',
  type: 'Type text',
  fill: 'Fill a form',
  select: 'Choose an option',
  check: 'Check a box',
  press: 'Press a key',
  dialog: 'Answer a dialog',
  eval: 'Run a script in the page',
  upload: 'Upload files',
  scroll: 'Scroll',
  cookies: 'Read cookie values',
};

/**
 * What a browser approval would do (the pending card's body for items whose
 * source is `browser`): the action, the page, the element, what would be
 * typed (never into a secret field: those are refused), what is written on a
 * page where it could go out in your name, the script, the
 * files, the browser (and whether the tab is in a private window). Read
 * tolerantly from the item's `input`.
 */
@Component({
  selector: 'mc-browser-action',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    @if (view(); as v) {
      <dl class="kv">
        <dt>{{ 'Action' | t }}</dt>
        <dd>{{ verb() }}</dd>
        @if (v.url || v.origin) {
          <dt>{{ 'Page' | t }}</dt>
          <dd class="mono">{{ v.url || v.origin }}</dd>
        }
        @if (v.element) {
          <dt>{{ 'Element' | t }}</dt>
          <dd>
            @if (v.element.name) {
              “{{ v.element.name }}”
            }
            <span class="muted small">{{ v.element.role }} · {{ v.element.ref }}</span>
          </dd>
        } @else if (v.selector) {
          <dt>{{ 'Element' | t }}</dt>
          <dd class="mono">{{ v.selector }}</dd>
        }
        @if (v.text !== undefined) {
          <dt>{{ 'Text' | t }}</dt>
          <dd class="mono">{{ v.text }}</dd>
        }
        @if (v.written.length) {
          <dt>{{ 'Written on the page' | t }}</dt>
          @for (w of v.written; track $index) {
            <dd>
              @if (w.name && v.written.length > 1) {
                <span class="field">{{ w.name }}</span>
              }
              <span class="written">{{ w.text }}</span>
            </dd>
          }
          @if (v.writtenMore) {
            <dd class="muted">{{ 'And in {n} more fields.' | t: { n: v.writtenMore } }}</dd>
          }
        }
        @if (v.fields.length) {
          <dt>{{ 'Fields' | t }}</dt>
          <dd>
            <ul class="fields">
              @for (f of v.fields; track $index) {
                <li>
                  {{ f.name || f.ref }}: <span class="mono">{{ f.value }}</span>
                </li>
              }
            </ul>
          </dd>
        }
        @if (v.submit) {
          <dt>{{ 'Then' | t }}</dt>
          <dd>{{ 'submits the form' | t }}</dd>
        }
        @if (v.key) {
          <dt>{{ 'Key' | t }}</dt>
          <dd class="mono">{{ v.key }}</dd>
        }
        @if (v.names.length) {
          <dt>{{ 'Cookies' | t }}</dt>
          <dd class="mono">{{ v.names.join(', ') }}</dd>
        }
        @if (v.files.length) {
          <dt>{{ 'Files' | t }}</dt>
          <dd>
            <ul class="fields">
              @for (f of v.files; track $index) {
                <li>
                  <span class="mono">{{ f.name }}</span>
                  <span class="muted small">{{ size(f.size) }}</span>
                </li>
              }
            </ul>
          </dd>
        }
        @if (v.browser || v.private) {
          <dt>{{ 'Browser' | t }}</dt>
          <dd>
            {{ v.browser }}
            @if (v.private) {
              <span class="priv">
                <mc-icon name="eyeOff" [size]="13" /> {{ 'private window' | t }}</span
              >
            }
          </dd>
        }
      </dl>
      @if (v.expression) {
        <pre class="mono script">{{ v.expression }}</pre>
        @if (v.touchesStorage) {
          <p class="warn small">
            <mc-icon name="alert" [size]="13" />
            {{ 'It mentions cookies, storage or credentials.' | t }}
          </p>
        }
      }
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
      .fields {
        margin: 0;
        padding-left: 1rem;
      }
      .written {
        white-space: pre-wrap;
      }
      .field {
        display: block;
        color: var(--muted);
        font-size: 0.8rem;
      }
      .priv {
        display: inline-flex;
        align-items: center;
        gap: 0.2rem;
        margin-left: 0.3rem;
      }
      .script {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        max-height: 14rem;
        overflow: auto;
        margin: 0.5rem 0 0;
        font-size: 0.8rem;
      }
      .warn {
        color: var(--danger, #c0392b);
        display: flex;
        align-items: center;
        gap: 0.3rem;
        margin: 0.4rem 0 0;
      }
    `,
  ],
})
export class BrowserActionComponent {
  readonly input = input<unknown>(undefined);

  protected readonly view = computed(() => browserActionView(this.input()));
  protected readonly verb = computed(() => {
    const v = this.view();
    const a = v?.action ?? '';
    if (a === 'cookies' && v?.export) return tr('Save cookies to a file for a program');
    return VERBS[a] ? tr(VERBS[a]) : a;
  });

  protected size(bytes: number | undefined): string {
    return fileSize(bytes);
  }
}
