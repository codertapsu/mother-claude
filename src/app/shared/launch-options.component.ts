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
import { FormsModule } from '@angular/forms';

import { AuthService } from '../core/auth.service';
import { DefaultsService } from '../core/defaults.service';
import { TPipe } from '../core/i18n/t.pipe';
import { claudeEfforts, modelNow, notOffered, usualModel } from '../core/model-options';
import { LaunchOverrides, PermissionMode } from '../core/models';
import { ModelSelectComponent } from './model-select.component';
import { PERMISSION_MODES, effortLabel } from './util';

/**
 * Model / Effort / Permission-mode selectors for launching or continuing a
 * session. "Default" (empty) inherits the user's own Claude settings — exactly
 * what they last picked in VS Code or the CLI — shown inline so the
 * inheritance is visible. Parents read the chosen overrides via `value()`
 * (or the `changed` output). "Bypass permissions" is only offered to clients
 * allowed to take dangerous actions. The models are the ones Claude Code
 * lists for `account`, on the computer `service` is of.
 */
@Component({
  selector: 'mc-launch-options',
  imports: [FormsModule, ModelSelectComponent, TPipe],
  template: `
    <div class="launch-opts">
      <label class="field">
        <span class="field-label">{{ 'Model' | t }}</span>
        <mc-model-select
          name="model"
          [value]="model()"
          [none]="
            usual() ? ('Default — {value}' | t: { value: usual() }) : ('Default||setting' | t)
          "
          [account]="account()"
          [defaults]="from()"
          (picked)="pickModel($event)"
        />
      </label>
      <label class="field">
        <span class="field-label">{{ 'Effort' | t }}</span>
        <select
          name="effort"
          [disabled]="!efforts().length"
          [title]="efforts().length ? '' : ('This model has no effort levels.' | t)"
          [ngModel]="effort()"
          (ngModelChange)="effort.set($event)"
        >
          <option value="">
            {{
              defaults()?.effort
                ? ('Default — {value}' | t: { value: label(defaults()!.effort!) })
                : ('Default||setting' | t)
            }}
          </option>
          @for (e of efforts(); track e) {
            <option [value]="e">{{ label(e) }}</option>
          }
        </select>
      </label>
      @if (showMode()) {
        <label class="field">
          <span class="field-label">{{ 'Permissions' | t }}</span>
          <select [ngModel]="mode()" (ngModelChange)="mode.set($event)">
            <option value="">{{ 'Default — your settings' | t }}</option>
            @for (m of modes; track m.value) {
              <option [value]="m.value" [disabled]="m.dangerous && !canDangerous()">
                {{ m.label | t }} — {{ m.hint | t }}
              </option>
            }
          </select>
        </label>
      }
    </div>
    @if (showMode() && !canDangerous()) {
      <p class="field-hint">
        {{
          '“Bypass permissions” can only be chosen on the desktop (or on a device allowed to take dangerous actions).'
            | t
        }}
      </p>
    }
  `,
  styles: [
    `
      .launch-opts {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
        gap: 0.75rem;
      }
      .field-hint {
        margin: 0.4rem 0 0;
      }
    `,
  ],
})
export class LaunchOptionsComponent {
  private auth = inject(AuthService);
  private own = inject(DefaultsService);

  /** Offer the permission-mode selector. */
  readonly showMode = input(true);
  /** The Claude account it runs under ('': the Default's). */
  readonly account = input('');
  /** Another computer's, when it starts there. */
  readonly service = input<DefaultsService | null>(null);

  protected readonly modes = PERMISSION_MODES;
  protected readonly canDangerous = this.auth.canDangerous;
  protected readonly from = computed(() => this.service() ?? this.own);
  protected readonly defaults = computed(() => this.from().of(this.account())());
  /** What runs when none is chosen here. */
  protected readonly usual = computed(() => modelNow(this.defaults(), usualModel(this.defaults())));
  protected readonly model = signal('');
  protected readonly effort = signal('');
  protected readonly mode = signal<PermissionMode | ''>('');

  protected readonly efforts = computed(() =>
    claudeEfforts(this.defaults(), this.model() || usualModel(this.defaults())),
  );

  /** Emitted on every change so parents can keep the overrides even if this
   * component is destroyed (e.g. the containing card unrenders on tab switch). */
  readonly changed = output<LaunchOverrides>();

  /** The overrides to send — only what differs from "Default". */
  readonly value = computed<LaunchOverrides>(() => {
    const out: LaunchOverrides = {};
    if (this.model()) out.model = this.model();
    if (this.effort()) out.effort = this.effort();
    const mode = this.mode();
    if (mode && this.showMode()) out.permissionMode = mode;
    return out;
  });

  constructor() {
    effect(() => {
      const [from, account] = [this.from(), this.account()];
      untracked(() => void from.load(account));
    });
    // Another computer's, or another account's: what was chosen may be none
    // of its models.
    effect(() => {
      const listed = this.defaults();
      // (Nor the effort one that its default model takes.)
      untracked(() => this.pickModel(notOffered(listed, this.model()) ? '' : this.model()));
    });
    effect(() => this.changed.emit(this.value()));
  }

  /** Another model may not take the effort chosen. */
  protected pickModel(model: string): void {
    this.model.set(model);
    if (!this.efforts().includes(this.effort())) this.effort.set('');
  }

  protected label(effort: string): string {
    return effortLabel(effort);
  }
}
