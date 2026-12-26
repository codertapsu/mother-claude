import { ChangeDetectionStrategy, Component, inject, input, model } from '@angular/core';

import { FolderPickerService } from '../../core/folder-picker.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  ExtensionSetting,
  SettingValue,
  SettingValues,
  settingProblem,
} from '../../core/plugin-directory';

/** A default as a person reads it: `${HOME}/Documents` is `~/Documents`. */
export function defaultText(v: SettingValue | undefined): string {
  if (v === undefined) return '';
  const text = Array.isArray(v) ? v.join(', ') : String(v);
  return text
    .replaceAll('${HOME}', '~')
    .replaceAll('${DESKTOP}', '~/Desktop')
    .replaceAll('${DOCUMENTS}', '~/Documents')
    .replaceAll('${DOWNLOADS}', '~/Downloads');
}

/**
 * What a desktop extension asks for (docs/PLUGINS.md): a field for each
 * setting. A secret is never shown: one Claude Code has already stays when
 * its field is left empty.
 */
@Component({
  selector: 'mc-extension-settings',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @for (s of settings(); track s.key) {
      <div class="field" [attr.data-key]="s.key">
        @if (s.kind === 'switch') {
          <label class="check">
            <input
              type="checkbox"
              [checked]="on(s)"
              [attr.aria-describedby]="'xd-' + s.key"
              (change)="set(s, $any($event.target).checked)"
            />
            <span>{{ s.title }}</span>
          </label>
        } @else {
          <label class="field-label" [attr.for]="'xs-' + s.key">
            {{ s.title }}
            @if (!s.required) {
              <span class="muted">({{ 'optional' | t }})</span>
            }
          </label>
          @if (s.multiple) {
            <textarea
              rows="3"
              spellcheck="false"
              [id]="'xs-' + s.key"
              [placeholder]="shown(s)"
              [attr.aria-describedby]="'xd-' + s.key"
              [attr.aria-invalid]="!!problem(s)"
              [value]="lines(s)"
              (input)="setLines(s, $any($event.target).value)"
            ></textarea>
          } @else {
            <input
              [type]="s.secret ? 'password' : s.kind === 'number' ? 'number' : 'text'"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
              [id]="'xs-' + s.key"
              [attr.min]="s.min"
              [attr.max]="s.max"
              [attr.step]="s.kind === 'number' ? 'any' : null"
              [placeholder]="kept(s) ? ('Saved: leave empty to keep it' | t) : shown(s)"
              [attr.aria-describedby]="'xd-' + s.key"
              [attr.aria-invalid]="!!problem(s)"
              [value]="text(s)"
              (input)="set(s, $any($event.target).value)"
            />
          }
          @if (s.kind === 'folder' && canPick) {
            <button class="btn ghost small pick" type="button" (click)="pick(s)">
              {{ s.multiple ? ('Add a folder…' | t) : ('Choose a folder…' | t) }}
            </button>
          }
        }
        <div [id]="'xd-' + s.key">
          @if (s.multiple) {
            <span class="field-hint">{{ 'One on each line.' | t }}</span>
          }
          @if (s.description) {
            <span class="field-hint">{{ s.description }}</span>
          }
          @if (kept(s) && !s.required) {
            <span class="field-hint">{{
              'To delete the saved one, remove the extension and add it again.' | t
            }}</span>
          }
          @if (problem(s); as p) {
            <span class="field-hint problem" role="alert">{{ p }}</span>
          }
        </div>
      </div>
    }
  `,
  styles: [
    `
      .field {
        margin: 0.6rem 0;
      }
      .check {
        display: flex;
        gap: 0.5rem;
        align-items: baseline;
      }
      input:not([type='checkbox']),
      textarea {
        width: 100%;
        font: inherit;
      }
      .pick {
        align-self: flex-start;
      }
      .field-hint {
        display: block;
        overflow-wrap: anywhere;
      }
      .problem {
        color: var(--red);
      }
    `,
  ],
})
export class ExtensionSettingsComponent {
  private readonly folders = inject(FolderPickerService);

  readonly settings = input.required<ExtensionSetting[]>();
  /** What is filled in; a setting left empty is not in it. */
  readonly values = model<SettingValues>({});
  /** The secrets Claude Code has. */
  readonly secrets = input<string[]>([]);
  /** Say what is still missing (the person tried to go on). */
  readonly tried = input(false);

  protected readonly canPick = this.folders.available();

  protected kept(s: ExtensionSetting): boolean {
    return s.secret && this.secrets().includes(s.key);
  }

  protected on(s: ExtensionSetting): boolean {
    return (this.values()[s.key] ?? s.default) === true;
  }

  protected text(s: ExtensionSetting): string {
    const v = this.values()[s.key];
    return v === undefined || Array.isArray(v) ? '' : String(v);
  }

  protected lines(s: ExtensionSetting): string {
    const v = this.values()[s.key];
    return Array.isArray(v) ? v.join('\n') : '';
  }

  protected shown(s: ExtensionSetting): string {
    const d = defaultText(s.default);
    return d ? tr('Usually {value}', { value: d }) : '';
  }

  protected problem(s: ExtensionSetting): string {
    const v = this.values()[s.key];
    if (v === undefined && !this.tried()) return '';
    return settingProblem(s, v, this.kept(s));
  }

  protected set(s: ExtensionSetting, v: string | boolean): void {
    this.put(s.key, v === '' ? undefined : v);
  }

  /** `undefined`: not filled in. */
  private put(key: string, v: SettingValue | undefined): void {
    const rest = Object.entries(this.values()).filter(([k]) => k !== key);
    this.values.set(Object.fromEntries(v === undefined ? rest : [...rest, [key, v]]));
  }

  protected setLines(s: ExtensionSetting, text: string): void {
    // (An empty line stays while it is typed; the server leaves it out.)
    this.put(s.key, text ? text.split('\n') : undefined);
  }

  protected async pick(s: ExtensionSetting): Promise<void> {
    const at = await this.folders.pick(s.multiple ? undefined : this.text(s));
    if (!at) return;
    if (!s.multiple) return this.set(s, at);
    const before = this.lines(s).split('\n').filter(Boolean);
    this.setLines(s, [...before.filter((b) => b !== at), at].join('\n'));
  }
}
