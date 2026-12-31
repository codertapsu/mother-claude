import { Injectable, computed, inject, signal } from '@angular/core';

import { ApiService } from './api.service';
import { ChatGptBrowser, ChatGptFallback, ChatGptModel, ChatGptView } from './chatgpt';
import { RealtimeService } from './realtime.service';

/** While the account is being read, it is asked again this soon, this often. */
const LOOK_AGAIN_MS = 1500;
const LOOKS = 20;
/** Its models are good this long: a form that opens later asks again. */
const MODELS_FRESH_MS = 5 * 60_000;

/**
 * ChatGPT on the computer this dashboard shows (`GET /api/chatgpt`): loaded
 * on first use, refetched on each `{t:'chatgpt'}` frame about it and after a
 * reconnect. Another computer's scope has one of its own (`machine-scope.ts`):
 * whether ChatGPT is there, and its models.
 */
@Injectable({ providedIn: 'root' })
export class ChatGptService {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);

  readonly view = signal<ChatGptView | null>(null);
  /** Turned on and signed in: a conversation can start. */
  readonly ready = computed(() => this.view()?.state === 'ready');
  /** It is on this computer, turned on or not. */
  readonly here = computed(() => {
    const state = this.view()?.state;
    return !!state && state !== 'missing';
  });

  /** What a conversation can run with (`ensureModels`); none until read. */
  readonly models = signal<ChatGptModel[]>([]);
  /** They are being read for the first time. */
  readonly asking = signal(false);

  private started = false;
  private loading: Promise<void> | null = null;
  private askedAt = 0;
  private askingFor: Promise<void> | null = null;
  private again = false;
  /** Looked again while the account was still being read. */
  private looks = 0;

  constructor() {
    this.realtime.chatgpt$.subscribe((f) => {
      if (this.started && f.what === 'status') void this.load();
    });
    this.realtime.refetch$.subscribe(() => {
      if (this.started) void this.load();
    });
  }

  /** Load once; frames keep it current from then on. */
  ensureLoaded(): void {
    if (this.started) return;
    this.started = true;
    void this.load();
  }

  /** Load it again, also when it was: no frame says when another computer's
   * changed. */
  look(): void {
    this.started = true;
    void this.load();
  }

  /** Read the models unless they are fresh; a failure is asked again the
   * next time, and what is known stays offered meanwhile. */
  ensureModels(): Promise<void> {
    const known = this.models().length > 0;
    if (known && Date.now() - this.askedAt < MODELS_FRESH_MS) return Promise.resolve();
    this.asking.set(!known);
    this.askingFor ??= this.api
      .getChatGptModels()
      .then((models) => {
        this.askedAt = Date.now();
        this.models.set(models);
      })
      .catch(() => undefined)
      .finally(() => {
        this.askingFor = null;
        this.asking.set(false);
      });
    return known ? Promise.resolve() : this.askingFor;
  }

  /** Desktop: *Use ChatGPT in Mother Claude*. */
  async setEnabled(enabled: boolean): Promise<void> {
    this.view.set(await this.api.setChatGpt(enabled));
  }

  /** Desktop: where conversations without a project work. */
  async setFolder(folder: string): Promise<void> {
    this.view.set(await this.api.setChatGptFolder(folder));
  }

  /** Desktop: how Claude goes on once the plan is used up. */
  async setFallback(fallback: ChatGptFallback): Promise<void> {
    this.view.set(await this.api.setChatGptFallback(fallback));
  }

  /** Look for it and read its account now. */
  async refresh(): Promise<void> {
    this.view.set(await this.api.refreshChatGpt());
  }

  /** Desktop: open ChatGPT's sign-in page. */
  async signIn(): Promise<void> {
    await this.api.signInChatGpt();
    await this.load();
  }

  /** Desktop: open the waiting sign-in's page again, in that browser. */
  async openSignIn(browser: ChatGptBrowser): Promise<void> {
    await this.api.openChatGptSignIn(browser);
  }

  async cancelSignIn(): Promise<void> {
    await this.api.cancelChatGptSignIn();
    await this.load();
  }

  /** The view (one load at a time; a request meanwhile asks again). */
  load(): Promise<void> {
    if (this.loading) {
      this.again = true;
      return this.loading;
    }
    this.loading = this.fetch().finally(() => {
      this.loading = null;
      if (this.again) {
        this.again = false;
        void this.load();
      }
    });
    return this.loading;
  }

  private async fetch(): Promise<void> {
    try {
      const view = await this.api.getChatGpt();
      this.view.set(view);
      // The account is read behind this answer. A frame says when it is
      // there, but not another computer's, and not while Limited.
      if (view.state !== 'checking') this.looks = 0;
      else if (this.looks < LOOKS) {
        this.looks++;
        setTimeout(() => void this.load(), LOOK_AGAIN_MS);
      }
    } catch {
      // An older server without ChatGPT, or offline: nothing to show.
    }
  }
}
