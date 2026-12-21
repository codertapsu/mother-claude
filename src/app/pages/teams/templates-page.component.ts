import { Component, DestroyRef, computed, inject, signal, viewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';

import { ApiService, describeError } from '../../core/api.service';
import { FileSaverService } from '../../core/file-saver.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { RealtimeService } from '../../core/realtime.service';
import {
  TeamTemplate,
  TemplateEntry,
  TemplateProposal,
  machineWords,
  templateGroups,
} from '../../core/teams';
import {
  TEMPLATE_FILE_MAX_BYTES,
  TemplateImport,
  planImport,
  planProposal,
  readTemplateFile,
  templateFileName,
  templateFileText,
} from '../../core/template-file';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { StartPreset } from './start-team-sheet.component';
import { flowSummary } from './template-graph';
import { TemplateImportSheetComponent } from './template-import-sheet.component';
import { TemplateSheetComponent, TemplateSheetMode } from './template-sheet.component';
import { TeamsHeadComponent } from './teams-head.component';

/**
 * *Teams › Templates* (docs/TEAMS.md "Templates"): the workflows a team
 * starts from — the built-in ones by what they are for (viewed: how their
 * team works and their examples first; duplicated) and your own (edited
 * on a canvas or as JSON, duplicated, deleted), any of them started from
 * here — each with its roles, models
 * and where they run, its flow, and a template's problems; any of them
 * exported to a file, and one imported from a file once read whole
 * ("A template to and from a file"). Kept current by `teams` frames that
 * say the templates changed.
 */
@Component({
  selector: 'mc-team-templates',
  imports: [
    IconComponent,
    TeamsHeadComponent,
    TemplateImportSheetComponent,
    TemplateSheetComponent,
    TimeAgoComponent,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-teams-head />

      @if (error()) {
        <p class="notice error" role="alert">{{ error() }}</p>
      }
      @if (notice()) {
        <p class="notice info done" role="status">{{ notice() }}</p>
      }

      <div class="row section-head">
        <h2>{{ 'Templates' | t }}</h2>
        <span class="spacer"></span>
        <button class="btn small" type="button" name="import" (click)="file.click()">
          <mc-icon name="upload" [size]="14" /> {{ 'Import…' | t }}
        </button>
        <input
          #file
          class="file"
          type="file"
          name="import-file"
          accept=".json,application/json"
          tabindex="-1"
          aria-hidden="true"
          (change)="picked(file)"
        />
        <button class="btn small" type="button" (click)="openTemplate(null, 'new')">
          <mc-icon name="plus" [size]="14" /> {{ 'New template' | t }}
        </button>
      </div>
      @if (proposals().length) {
        <h3 class="group-head">{{ 'Proposed by your sessions' | t }}</h3>
        <div class="card list proposals">
          @for (p of proposals(); track p.id) {
            <div class="list-row proposal" [attr.data-proposal]="p.id">
              <div class="grow">
                <strong class="name">{{ p.template.name }}</strong>
                <div class="small why">{{ p.why }}</div>
                <div class="small muted">{{ proposedBy(p) }} · <mc-time [ms]="p.at" /></div>
                @if (p.report?.errors?.length) {
                  <div class="small warn-line">
                    {{
                      'A save would refuse it now: {problem}'
                        | t: { problem: p.report!.errors[0].message }
                    }}
                  </div>
                }
              </div>
              <button
                class="btn small"
                type="button"
                name="open-proposal"
                (click)="openProposal(p)"
              >
                {{ 'Read it whole' | t }}
              </button>
              <button
                class="btn small ghost"
                type="button"
                name="dismiss-proposal"
                (click)="dismissProposal(p)"
              >
                {{ 'Dismiss||a proposed template' | t }}
              </button>
            </div>
          }
        </div>
      }
      @if (templates().length) {
        @for (g of groups(); track g.key) {
          <h3 class="group-head">{{ g.label }}</h3>
          <div class="card list">
            @for (t of g.templates; track t.id) {
              <div class="list-row template">
                <div class="grow">
                  <div class="row">
                    <strong>{{ t.name }}</strong>
                    @if (t.builtin) {
                      <span class="badge info">{{ 'built in' | t }}</span>
                    }
                    @if (t.report.errors.length) {
                      <span class="badge danger">{{
                        t.report.errors.length === 1
                          ? ('1 problem' | t)
                          : ('{n} problems' | t: { n: t.report.errors.length })
                      }}</span>
                    }
                  </div>
                  @if (t.description) {
                    <div class="muted small">{{ t.description }}</div>
                  }
                  <div class="small roles-line">{{ rolesLine(t) }}</div>
                  @if (flowLine(t); as flow) {
                    <div class="small flow-line" [title]="'Where finished work goes next' | t">
                      <mc-icon name="workflow" [size]="13" />
                      <span>{{ flow }}</span>
                    </div>
                  }
                </div>
                <div class="row actions">
                  <button
                    class="btn small"
                    type="button"
                    name="start"
                    [disabled]="t.report.errors.length > 0"
                    [attr.aria-label]="'Start a team from {name}' | t: { name: t.name }"
                    (click)="startFrom({ template: t.id })"
                  >
                    <mc-icon name="play" [size]="14" /> {{ 'Start…' | t }}
                  </button>
                  <button
                    class="btn small"
                    type="button"
                    (click)="openTemplate(t, t.builtin ? 'view' : 'edit')"
                  >
                    {{ t.builtin ? ('View' | t) : ('Edit' | t) }}
                  </button>
                  <button class="btn small" type="button" (click)="duplicate(t)">
                    {{ 'Duplicate' | t }}
                  </button>
                  <button
                    class="btn small"
                    type="button"
                    name="export"
                    [attr.aria-label]="'Export {name} to a file' | t: { name: t.name }"
                    (click)="exportTemplate(t)"
                  >
                    <mc-icon name="download" [size]="14" /> {{ 'Export' | t }}
                  </button>
                  @if (!t.builtin) {
                    <button
                      class="btn small ghost"
                      type="button"
                      [attr.aria-label]="'Delete {name}' | t: { name: t.name }"
                      (click)="remove(t)"
                    >
                      <mc-icon name="trash" [size]="14" />
                    </button>
                  }
                </div>
              </div>
            }
          </div>
        }
      } @else if (loading()) {
        <p class="muted" role="status">{{ 'Loading…' | t }}</p>
      }
    </div>

    <mc-template-sheet
      [open]="!!editing()"
      [entry]="editing()?.entry ?? null"
      [mode]="editing()?.mode ?? 'view'"
      (closed)="editing.set(null)"
      (saved)="load()"
      (duplicated)="load()"
      (startWith)="startFrom($event)"
    />
    <mc-template-import-sheet
      [open]="!!importing()"
      [plan]="importing()"
      (closed)="importing.set(null)"
      (imported)="imported($event)"
    />
  `,
  styles: [
    `
      .section-head h2 {
        margin: 0;
      }
      .section-head {
        margin: 1.25rem 0 0.55rem;
      }
      .group-head {
        margin: 1rem 0 0.4rem;
        font-size: 0.8rem;
        font-weight: 600;
        letter-spacing: 0.04em;
        text-transform: uppercase;
        color: var(--muted);
      }
      .list {
        padding-top: 0;
        padding-bottom: 0;
      }
      .template {
        flex-wrap: wrap;
        gap: 0.4rem 0.75rem;
      }
      .grow {
        flex: 1 1 16rem;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .roles-line {
        color: var(--muted);
        margin-top: 0.2rem;
      }
      .flow-line {
        display: flex;
        align-items: center;
        gap: 0.35rem;
        margin-top: 0.15rem;
        color: var(--accent-text);
      }
      .flow-line mc-icon {
        flex: none;
      }
      .actions {
        gap: 0.35rem;
        flex-wrap: wrap;
      }
      .file {
        display: none;
      }
    `,
  ],
})
export class TemplatesPageComponent {
  private api = inject(ApiService);
  private files = inject(FileSaverService);

  protected readonly templates = signal<TemplateEntry[]>([]);
  /** The templates under their headings: the built-ins by what they are
   * for, then yours. */
  protected readonly groups = computed(() => templateGroups(this.templates()));
  private readonly head = viewChild.required(TeamsHeadComponent);
  protected readonly loading = signal(true);
  protected readonly error = signal('');
  /** What an export or an import did. */
  protected readonly notice = signal('');
  /** A file's template, read and waiting to be imported. */
  protected readonly importing = signal<TemplateImport | null>(null);
  /** The templates sessions proposed, newest first. */
  protected readonly proposals = signal<TemplateProposal[]>([]);
  protected readonly editing = signal<{
    entry: TemplateEntry | null;
    mode: TemplateSheetMode;
  } | null>(null);

  constructor() {
    void this.load();
    const realtime = inject(RealtimeService);
    const destroyRef = inject(DestroyRef);
    realtime.teams$.pipe(takeUntilDestroyed(destroyRef)).subscribe((f) => {
      if (f.templates || f.proposals) void this.load();
    });
    realtime.refetch$.pipe(takeUntilDestroyed(destroyRef)).subscribe(() => void this.load());
  }

  /** "Lead (lead) · opus  ·  Developer (on DESKTOP-PC) · sonnet". */
  protected rolesLine(t: TemplateEntry): string {
    return t.roles
      .map((r) => {
        const name = r.lead ? tr('{role} (lead)', { role: r.title }) : r.title;
        const where = machineWords(r.machine);
        const named = where ? `${name} (${tr('on {computer}', { computer: where })})` : name;
        return r.model ? `${named} · ${r.model}` : named;
      })
      .join('  ·  ');
  }

  /** "Scriptwriter → Designer → QA": where finished work goes next. */
  protected flowLine(t: TemplateEntry): string {
    return flowSummary(t);
  }

  protected async load(): Promise<void> {
    // An older server keeps no proposals: the templates load all the same.
    void this.api.teamTemplateProposals().then(
      (r) => this.proposals.set(r.proposals ?? []),
      () => this.proposals.set([]),
    );
    try {
      this.templates.set((await this.api.getTeamTemplates()).templates);
      this.error.set('');
    } catch (e) {
      this.error.set(tr('Could not load the templates: {error}', { error: describeError(e).text }));
    } finally {
      this.loading.set(false);
    }
  }

  /** *Start a team* on a template, with an example's brief when one was
   * chosen. */
  protected startFrom(preset: StartPreset): void {
    this.editing.set(null);
    this.head().start(preset);
  }

  protected openTemplate(entry: TemplateEntry | null, mode: TemplateSheetMode): void {
    this.editing.set({ entry, mode });
  }

  protected async duplicate(t: TemplateEntry): Promise<void> {
    try {
      const copy = await this.api.duplicateTeamTemplate(t.id);
      await this.load();
      const entry = this.templates().find((x) => x.id === copy.id) ?? null;
      this.editing.set({ entry, mode: 'edit' });
    } catch (e) {
      this.error.set(tr('Could not duplicate it: {error}', { error: describeError(e).text }));
    }
  }

  /** Save the template to a file: the desktop asks where, a browser
   * downloads it. */
  protected async exportTemplate(t: TemplateEntry): Promise<void> {
    const name = templateFileName(t);
    this.error.set('');
    this.notice.set('');
    try {
      const out = await this.files.save(name, templateFileText(t));
      if (out.kind === 'saved') {
        this.notice.set(tr('Saved "{name}" to {path}.', { name: t.name, path: out.path }));
      } else if (out.kind === 'downloaded') {
        this.notice.set(tr('Exported "{name}" as {file}.', { name: t.name, file: name }));
      }
    } catch (e) {
      this.error.set(tr('Could not export it: {error}', { error: describeError(e).text }));
    }
  }

  /** A file chosen to import: read, then shown whole before anything is
   * saved. */
  protected async picked(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    this.error.set('');
    this.notice.set('');
    const fail = (error: string) =>
      this.error.set(tr('Could not import {file}: {error}', { file: file.name, error }));
    if (file.size > TEMPLATE_FILE_MAX_BYTES) {
      fail(tr('it is larger than a template can be (1 MB).'));
      return;
    }
    let text: string;
    try {
      text = await file.text();
    } catch (e) {
      fail(describeError(e).text);
      return;
    }
    const read = readTemplateFile(text);
    if (!read.template) {
      fail(read.error ?? '');
      return;
    }
    this.importing.set(planImport(read.template, this.templates()));
  }

  /** Imported: listed, and opened to edit (its computers, its layout). */
  protected async imported(t: TeamTemplate): Promise<void> {
    const proposal = this.importing()?.proposal;
    this.importing.set(null);
    if (proposal) this.proposals.update((list) => list.filter((x) => x.id !== proposal.id));
    this.notice.set(
      proposal
        ? tr(
            'Saved "{name}", the template a session proposed. Nothing runs until you start a team from it.',
            { name: t.name },
          )
        : tr('Imported "{name}". Nothing runs until you start a team from it.', { name: t.name }),
    );
    await this.load();
    const entry = this.templates().find((x) => x.id === t.id) ?? null;
    if (entry) this.editing.set({ entry, mode: 'edit' });
  }

  protected proposedBy(p: TemplateProposal): string {
    if (!p.sessionName) return tr('Proposed by a session');
    return p.projectName
      ? tr('Proposed by {session} in {project}', { session: p.sessionName, project: p.projectName })
      : tr('Proposed by {session}', { session: p.sessionName });
  }

  /** Read it whole in the import sheet, as a file's template is. */
  protected openProposal(p: TemplateProposal): void {
    this.notice.set('');
    this.importing.set(planProposal(p, this.templates()));
  }

  protected async dismissProposal(p: TemplateProposal): Promise<void> {
    const ask = tr('Dismiss “{name}”, the template a session proposed? Nothing of it is saved.', {
      name: p.template.name,
    });
    if (!confirm(ask)) return;
    try {
      await this.api.dismissTeamTemplateProposal(p.id);
      this.proposals.update((list) => list.filter((x) => x.id !== p.id));
    } catch (e) {
      this.error.set(tr('Could not dismiss it: {error}', { error: describeError(e).text }));
    }
  }

  protected async remove(t: TemplateEntry): Promise<void> {
    const ask = tr('Delete the template "{name}"? Teams started from it keep running.', {
      name: t.name,
    });
    if (!confirm(ask)) return;
    try {
      await this.api.deleteTeamTemplate(t.id);
      this.templates.update((list) => list.filter((x) => x.id !== t.id));
    } catch (e) {
      this.error.set(tr('Could not delete it: {error}', { error: describeError(e).text }));
    }
  }
}
