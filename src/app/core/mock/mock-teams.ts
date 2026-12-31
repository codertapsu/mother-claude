// Dev-only: teams of sessions (docs/TEAMS.md) for `?mock=1` — the built-in
// templates and the user's own, a demo team on "storefront" with its roles
// in every state (running, idle, waiting for capacity with the reasons, not
// started), a board in every column with goals (one whose plan waits for
// you, one that comes after another, with the lead's questions for you),
// tasks that wait for others, a proposal, a question for you, a result with
// concerns and evidence, a task that delivered two files (a Markdown note
// and an image, readable from it), a task at its reviewer's stage (its
// gate passed, a verdict that sent it back once, its review task) and one
// at the lead's (your verdict), a goal whose final review waits for your
// verdict and one finished, a ruling and a thread, a role the lead asks
// for, two routines (one off), what needs you (computed as the server
// does), the team's activity and what each goal cost, and every
// `/api/team-templates*` and `/api/teams*` route with the server's refusals
// (the gate's command to confirm among them) and `teams` frames. Never
// bundled in production builds.

import { ACTIVITY_KINDS, ActivityEvent, ActivityKind } from '../activity';
import { ReportRow, RoutingPolicy } from '../capacity';
import { ProjectInfo, SessionSummary } from '../models';
import { ROUTINES_MAX, Routine, RoutineRun, RoutineTask, RoutineView } from '../routines';
import type { ChosenMarks, RoleChosen } from '../role-models';
import { Repeat, normalizeRepeat } from '../schedules';
import {
  CHECK_ID_MAX,
  Check,
  CheckPlace,
  Decision,
  GATE_CHECK,
  GoalRetrospective,
  GoalTime,
  GoalReview,
  GoalStatus,
  MAX_CHECKS,
  ObservedEvent,
  DANGEROUS_MODES,
  MAX_DEPENDS,
  MessageLater,
  MessageSent,
  RoleDef,
  RoleOverride,
  RoleView,
  TEAM_MESSAGE_MAX,
  THREAD_ALL,
  THREAD_KEPT,
  THREAD_USER,
  Ruling,
  TaskPatch,
  GateRun,
  GateStep,
  LogPage,
  TaskStatus,
  TaskWait,
  TeamGoal,
  TeamMessage,
  TeamTask,
  TimeParts,
  TeamTemplate,
  TeamView,
  TeamsFrame,
  TemplateEntry,
  TemplateIssue,
  TemplateProposal,
  TASK_STATUSES,
  TEAM_INTEGRATION,
  TEAM_SETTINGS,
  DeliverableView,
  DiffFile,
  ReviewStage,
  ReviewState,
  RoleRequest,
  RoleRetro,
  TeamNeed,
  TeamNeedOf,
  VerdictDraft,
  WorkDiff,
  byChatGpt,
  checkCommands,
  checksOf,
  gatePending,
  goalEnded,
  goalWaits,
  goalWorkUnderWay,
  goalsInOrder,
  isReview,
  unmerged,
  needsInOrder,
  needsOfTeam,
  openQuestions,
  runsGateUnasked,
  setAside,
  taskEnded,
  templateJson,
  verdictProblem,
  waitsForBoard,
} from '../teams';
import { type TeamTool, toolParts } from '../team-tools';
import { resetClock } from '../../shared/util';
import type { StartLink } from '../team-links';
import BUILTIN_TEMPLATES from './builtin-templates.json';
import { MockApplication } from './mock-application';
import { USED_UP } from './mock-chatgpt';
import { MockLinks } from './mock-links';
import { chosenIn, chosenNow, modelsOf } from './mock-role-models';

const M = 60_000;

const str = (v: unknown): string => (typeof v === 'string' ? v : '');
/** Which of a role's model and effort a body says the person chose. */
const marksIn = (b: Record<string, unknown>) => b['chosen'] as ChosenMarks | undefined;

/** The commits of the demo's work: where the backend's task started, where
 * it was at its first verdict, and where it ended. */
const BASE = '9fceb02d0ae598e95dc970b74767f19372d61af8';
const ROUND_1 = '5d41402abc4b2a76b9719d911017c592ae7d1f3a';
const HEAD = 'c3a1e5f04b2d6e8f9a0b1c2d3e4f5a6b7c8d9e0f';

/** What the demo's task that is set aside waits for. */
const ASIDE =
  'the domain is added at the mail service, and sends from it once it is confirmed there.';
/** Where the demo's one recording is played from. */
const MEDIA = '/api/media?ticket=mct_demo';

/** Turning *Never ask* on without the dangerous right. */
const UNASKED_REFUSED =
  'Never asking a team’s roles that run in Bypass permissions is restricted to the Mother Claude desktop app.';
/** Three seconds of a square that moves: the recording a demo task made. */
const RECORDING =
  'AAAAIGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDEAAAQGbW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAAC7gAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgAAAzB0cmFrAAAAXHRraGQAAAADAAAAAAAAAAAAAAABAAAAAAAAC7gAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAUAAAAC0AAAAAAAkZWR0cwAAABxlbHN0AAAAAAAAAAEAAAu4AAAQAAABAAAAAAKobWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAABAAAAAwABVxAAAAAAALWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABWaWRlb0hhbmRsZXIAAAACU21pbmYAAAAUdm1oZAAAAAEAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAhNzdGJsAAAAw3N0c2QAAAAAAAAAAQAAALNhdmMxAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAAUAAtABIAAAASAAAAAAAAAABFUxhdmM2Mi4yOC4xMDIgbGlieDI2NAAAAAAAAAAAAAAAGP//AAAAOWF2Y0MBZAAV/+EAG2dkABWscgRBQZ+fARAAAAMAEAAAAwEA8WLYRgEAB2joQ4OSyLD9+PgAAAAAEHBhc3AAAAABAAAAAQAAABRidHJ0AAAAAAAAC1UAAAAAAAAAGHN0dHMAAAAAAAAAAQAAABgAAAgAAAAAFHN0c3MAAAAAAAAAAQAAAAEAAAB4Y3R0cwAAAAAAAAANAAAAAQAAEAAAAAABAABQAAAAAAEAACAAAAAAAwAAAAAAAAAEAAAIAAAAAAEAAFAAAAAAAQAAIAAAAAADAAAAAAAAAAQAAAgAAAAAAQAAMAAAAAABAAAQAAAAAAEAAAAAAAAAAgAACAAAAAAcc3RzYwAAAAAAAAABAAAAAQAAABgAAAABAAAAdHN0c3oAAAAAAAAAAAAAABgAAALtAAAAEAAAAA4AAAAOAAAADgAAAA4AAAAOAAAADgAAAA4AAAAOAAAAFQAAAA4AAAAOAAAADgAAAA4AAAAOAAAADgAAAA4AAAAOAAAAFgAAAA4AAAAOAAAADgAAAA4AAAAUc3RjbwAAAAAAAAABAAAENgAAAGJ1ZHRhAAAAWm1ldGEAAAAAAAAAIWhkbHIAAAAAAAAAAG1kaXJhcHBsAAAAAAAAAAAAAAAALWlsc3QAAAAlqXRvbwAAAB1kYXRhAAAAAQAAAABMYXZmNjIuMTIuMTAyAAAACGZyZWUAAARIbWRhdAAAAq8GBf//q9xF6b3m2Ui3lizYINkj7u94MjY0IC0gY29yZSAxNjUgcjMyMjIgYjM1NjA1YSAtIEguMjY0L01QRUctNCBBVkMgY29kZWMgLSBDb3B5bGVmdCAyMDAzLTIwMjUgLSBodHRwOi8vd3d3LnZpZGVvbGFuLm9yZy94MjY0Lmh0bWwgLSBvcHRpb25zOiBjYWJhYz0xIHJlZj0xNiBkZWJsb2NrPTE6MDowIGFuYWx5c2U9MHgzOjB4MTMzIG1lPXVtaCBzdWJtZT0xMCBwc3k9MSBwc3lfcmQ9MS4wMDowLjAwIG1peGVkX3JlZj0xIG1lX3JhbmdlPTI0IGNocm9tYV9tZT0xIHRyZWxsaXM9MiA4eDhkY3Q9MSBjcW09MCBkZWFkem9uZT0yMSwxMSBmYXN0X3Bza2lwPTEgY2hyb21hX3FwX29mZnNldD0tMiB0aHJlYWRzPTYgbG9va2FoZWFkX3RocmVhZHM9MSBzbGljZWRfdGhyZWFkcz0wIG5yPTAgZGVjaW1hdGU9MSBpbnRlcmxhY2VkPTAgYmx1cmF5X2NvbXBhdD0wIGNvbnN0cmFpbmVkX2ludHJhPTAgYmZyYW1lcz04IGJfcHlyYW1pZD0yIGJfYWRhcHQ9MiBiX2JpYXM9MCBkaXJlY3Q9MyB3ZWlnaHRiPTEgb3Blbl9nb3A9MCB3ZWlnaHRwPTIga2V5aW50PTI1MCBrZXlpbnRfbWluPTggc2NlbmVjdXQ9NDAgaW50cmFfcmVmcmVzaD0wIHJjX2xvb2thaGVhZD02MCByYz1jcmYgbWJ0cmVlPTEgY3JmPTQwLjAgcWNvbXA9MC42MCBxcG1pbj0wIHFwbWF4PTY5IHFwc3RlcD00IGlwX3JhdGlvPTEuNDAgYXE9MToxLjAwAIAAAAA2ZYiBAAJ//m0LzLHXX9CPTXVEshGnUhCAR8wIt1GQADWR5V+gI3s5dEBigAAZEbFgH6YEggOzAAAADEGaCS2IJf8AAAMBiwAAAApBnhCHEEf/ABnxAAAACgGeGCaId/8AKmAAAAAKAZ4YRoh3/wAqYQAAAAoBnhhmiHf/ACphAAAACgGeGK1Id/8AKmEAAAAKAZ4YzUh3/wAqYQAAAAoBnhjtSHf/ACpgAAAACgGeGQ1Id/8AKmAAAAARQZoaSTUCAtEymBBH/wAABd0AAAAKQZ4hpcQR/wAZ8AAAAAoBnilFoh3/ACpgAAAACgGeKWWiHf8AKmEAAAAKAZ4phaId/wAqYQAAAAoBninMkh3/ACphAAAACgGeKeySHf8AKmAAAAAKAZ4qDJId/wAqYAAAAAoBnioskh3/ACphAAAAEkGaKum1AgLa0TKYAQ7/AAAsoAAAAApBnjKEsQ//ACVgAAAACgGeOmSoh38AKmEAAAAKAZ46rNId/wAqYAAAAAoBnjrM0h3/ACph';

/** What the demo's finished tasks delivered, as `GET …/deliverables/{n}`
 * shows each (the rest of its answer is the board's). */
const DELIVERED_FILES: Readonly<Record<string, Partial<DeliverableView>>> = {
  'docs/notes/auth-map.md': {
    kind: 'text',
    format: 'markdown',
    mime: 'text/markdown',
    text: "# Where auth lives\n\nThe scout's map of the sign-in code, for the login tasks.\n\n| Part | Where |\n| --- | --- |\n| Sessions | `src/server/auth/session.ts` (`MAX_AGE`: 30 days) |\n| Sign-out | `src/server/auth/logout.ts` |\n| Password hashes | none yet: the users table has no password column |\n\n## What the login tasks need\n\n- A `password_hash` column (a migration).\n- `bcrypt`, which the newsletter service uses already.\n- The cookie is `sid`, `HttpOnly`, `SameSite=Lax`.\n",
  },
  // Four bands: the browser, the server, the session store, the cookie.
  'docs/notes/auth-flow.png': {
    kind: 'image',
    mime: 'image/png',
    data: 'iVBORw0KGgoAAAANSUhEUgAAABgAAAAQCAIAAACDRijCAAAAKklEQVR42mOwbvpGFcQwjA1SOhqHFX2dx40VvXdxwYpGDRo1aNQgvAYBAMX8RP9ICDu+AAAAAElFTkSuQmCC',
  },
  'docs/notes/account-page.mp4': { kind: 'video', mime: 'video/mp4' },
};

/** Goal 3's whole change: where its plan was approved, and the tip of the
 * team's branch when its final review opened. */
/** The team's newest code when the login form was handed out. */
const NEWEST = '1f0e3dad99908345f7439f8ffabdffc4b1c9d2e7';
const GOAL3_BASE = '2c26b46b68ffc68ff99b453c1d30413413422d70';
const GOAL3_HEAD = 'e7f6c011776e8db7cd330b54174fd76f7d0216b6';
/** Goal 4's: the commit its final review approved. */
const GOAL4_BASE = '7b52009b64fd0a2a49e6d8a939753077792b0554';
const GOAL4_HEAD = 'b6589fc6ab0dc82cf12099d1c2d40ab994e8410c';
/** Goal 6's whole change, whose Windows check waits for its computer. */
const GOAL6_BASE = '356a192b7913b04c54574d18c28d46e6395428ab';
const GOAL6_HEAD = 'da4b9237bacccdf19c0760cab7aec4a8359010b0';

/** What the demo's gate printed last. */
const GATE_TAIL = ` ✓ src/server/auth/login.test.ts (9 tests) 48ms
 ✓ src/server/auth/password.test.ts (4 tests) 112ms

 Test Files  2 passed (2)
      Tests  13 passed (13)
   Duration  1.31s`;

/** The demo's changes, by file: its numbers and its patch. */
const PATCHES: Record<string, DiffFile> = {
  'src/server/auth/login.ts': {
    path: 'src/server/auth/login.ts',
    change: 'modified',
    added: 11,
    removed: 3,
    patch: `diff --git a/src/server/auth/login.ts b/src/server/auth/login.ts
index 3b18e51..9c2d1aa 100644
--- a/src/server/auth/login.ts
+++ b/src/server/auth/login.ts
@@ -38,6 +38,14 @@ export async function login(req: Request): Promise<Response> {
   const { email, password } = await req.json();
   const user = await users.byEmail(email);
-  if (!user || !(await verify(password, user.hash))) {
-    return new Response(null, { status: 401 });
-  }
+  if (!user || !(await verify(password, user.hash))) {
+    return problem(401, 'bad_credentials', 'Wrong email or password.');
+  }
+  if (user.lockedUntil && user.lockedUntil > Date.now()) {
+    return problem(423, 'account_locked', 'Too many tries: try again later.');
+  }
+  const session = await sessions.start(user.id);
+  return new Response(null, {
+    status: 204,
+    headers: { 'set-cookie': cookie(session) },
+  });
 }
`,
  },
  'src/server/auth/login.test.ts': {
    path: 'src/server/auth/login.test.ts',
    change: 'added',
    added: 12,
    removed: 0,
    patch: `diff --git a/src/server/auth/login.test.ts b/src/server/auth/login.test.ts
new file mode 100644
index 0000000..a1f0c3e
--- /dev/null
+++ b/src/server/auth/login.test.ts
@@ -0,0 +1,12 @@
+import { login } from './login';
+
+describe('login', () => {
+  it('answers 401 for a wrong password', async () => {
+    const res = await login(post({ email: 'a@b.c', password: 'nope' }));
+    expect(res.status).toBe(401);
+  });
+  it('answers 423 for a locked account', async () => {
+    const res = await login(post({ email: 'locked@b.c', password: 'right' }));
+    expect(res.status).toBe(423);
+  });
+});
`,
  },
  'src/server/auth/password.ts': {
    path: 'src/server/auth/password.ts',
    change: 'added',
    added: 6,
    removed: 0,
    patch: `diff --git a/src/server/auth/password.ts b/src/server/auth/password.ts
new file mode 100644
index 0000000..77ab0f2
--- /dev/null
+++ b/src/server/auth/password.ts
@@ -0,0 +1,6 @@
+import bcrypt from 'bcryptjs';
+
+/** Whether the password is the one the hash was made from. */
+export function verify(password: string, hash: string): Promise<boolean> {
+  return bcrypt.compare(password, hash);
+}
`,
  },
  // Outside the files its task names: what Mother Claude says of it.
  'package.json': {
    path: 'package.json',
    change: 'modified',
    added: 1,
    removed: 0,
    patch: `diff --git a/package.json b/package.json
index 3b18e51..9c0d2a4 100644
--- a/package.json
+++ b/package.json
@@ -12,2 +12,3 @@
   "dependencies": {
+    "bcryptjs": "^3.0.2",
     "hono": "^4.7.0",
`,
  },
};

/** Goal 3's change (signing out everywhere), by file. */
const SIGN_OUT: Record<string, DiffFile> = {
  'src/server/auth/logout.ts': {
    path: 'src/server/auth/logout.ts',
    change: 'modified',
    added: 7,
    removed: 1,
    patch: `diff --git a/src/server/auth/logout.ts b/src/server/auth/logout.ts
index 41c2d07..b83e5f1 100644
--- a/src/server/auth/logout.ts
+++ b/src/server/auth/logout.ts
@@ -4,5 +4,11 @@ import { sessions } from './sessions';
 export async function logout(req: Request): Promise<Response> {
   const session = await sessions.of(req);
-  if (session) await sessions.end(session.id);
+  if (!session) return new Response(null, { status: 204, headers: clear() });
+  const everywhere = new URL(req.url).searchParams.get('everywhere') === '1';
+  if (everywhere) {
+    await sessions.endAll(session.userId);
+  } else {
+    await sessions.end(session.id);
+  }
   return new Response(null, { status: 204, headers: clear() });
 }
`,
  },
  'src/server/auth/logout.test.ts': {
    path: 'src/server/auth/logout.test.ts',
    change: 'added',
    added: 9,
    removed: 0,
    patch: `diff --git a/src/server/auth/logout.test.ts b/src/server/auth/logout.test.ts
new file mode 100644
index 0000000..5e0b8a2
--- /dev/null
+++ b/src/server/auth/logout.test.ts
@@ -0,0 +1,9 @@
+import { logout } from './logout';
+
+describe('logout', () => {
+  it('ends every session of the account with ?everywhere=1', async () => {
+    const [a, b] = await twoDevices('a@b.c');
+    await logout(post('/api/logout?everywhere=1', a));
+    expect(await sessions.of(b)).toBeNull();
+  });
+});
`,
  },
};

type Body = Record<string, unknown>;

/** A template's version a save replaced. */
interface MockVersion {
  n: number;
  savedAt: number;
  replacedAt: number;
  template: TeamTemplate;
}

/** A running team's settings an edit replaced, and that edit. */
interface MockTeamVersion extends MockVersion {
  edit: string;
  role?: string;
  roleTitle?: string;
  words?: string;
  by: string;
  roles: number;
  accounts: Record<string, string>;
  chosen: Record<string, RoleChosen>;
}

/** What an edit says of its role in this team alone, by the role's id. */
interface MockOwn {
  accounts?: Record<string, string | null>;
  chosen?: Record<string, RoleChosen>;
}

/** What the teams mock needs from the fixture backend. */
export interface TeamsHost {
  readonly desktop: boolean;
  /** The person's model rules, as the Capacity page has them. */
  policy(): RoutingPolicy;
  broadcast(frame: TeamsFrame): void;
  projects(): ProjectInfo[];
  sessions(): SessionSummary[];
}

const role = (r: Partial<RoleDef> & { id: string; title: string }): RoleDef => ({
  permissionMode: 'default',
  ...r,
});

/** The built-in templates as the server lists them, written from its own
 * by a test (`UPDATE_BUILTINS=1 cargo test --lib orchestration::templates`). */
function builtins(): TemplateEntry[] {
  const ok = { errors: [], warnings: [] };
  return (BUILTIN_TEMPLATES as unknown as TeamTemplate[]).map((t) => ({
    ...structuredClone(t),
    builtin: true,
    report: ok,
  }));
}

/** One of the user's own templates, drawn in the visual editor: a flow with
 * notes, a role on another computer, and the places of its nodes. */
function newsletter(): TemplateEntry {
  return {
    id: 'weekly-newsletter',
    name: 'Weekly newsletter',
    description: 'Research, write, illustrate and fact-check one issue a week.',
    outsideTools: [
      {
        tool: 'mcp__tracker__find_issue',
        description: 'Finds what readers asked for in the issue tracker.',
        roles: ['researcher'],
      },
      {
        tool: 'mcp__studio__film_create',
        description: 'Orders the short film of an issue.',
        roles: ['illustrator'],
      },
      {
        tool: 'mcp__studio__film_status',
        description: 'Asks how far that film is.',
        roles: ['illustrator'],
      },
    ],
    roles: [
      role({
        id: 'editor',
        title: 'Editor',
        lead: true,
        model: 'opus',
        effort: 'high',
        autostart: true,
        paths: ['issues/**', '*.md'],
        charter: 'You plan each issue, write one task per role and merge what comes back.',
      }),
      role({
        id: 'researcher',
        title: 'Researcher',
        model: 'sonnet',
        effort: 'medium',
        permissionMode: 'acceptEdits',
        paths: ['research/**'],
        classes: ['search', 'summarize'],
      }),
      role({
        id: 'writer',
        title: 'Writer',
        model: 'sonnet',
        effort: 'high',
        permissionMode: 'acceptEdits',
        worktree: true,
        paths: ['drafts/**'],
      }),
      role({
        id: 'illustrator',
        title: 'Illustrator',
        model: 'sonnet',
        permissionMode: 'acceptEdits',
        paths: ['images/**'],
        machine: 'os:windows',
      }),
      role({
        id: 'checker',
        title: 'Fact-checker',
        model: 'haiku',
        effort: 'low',
        permissionMode: 'plan',
        readOnly: true,
        classes: ['review'],
      }),
    ],
    flow: [
      { from: 'researcher', to: 'writer', note: 'notes and sources' },
      { from: 'writer', to: 'checker', note: 'the draft' },
      { from: 'illustrator', to: 'checker', note: 'the images' },
      { from: 'checker', to: 'editor', note: 'what to fix' },
    ],
    integration: { branch: 'main', mergeBy: 'editor', gate: 'npm run lint:md', review: true },
    idleStopMinutes: 20,
    layout: {
      editor: { x: 32, y: 160 },
      researcher: { x: 320, y: 48 },
      illustrator: { x: 320, y: 288 },
      writer: { x: 608, y: 48 },
      checker: { x: 896, y: 160 },
      '@merge': { x: 1184, y: 160 },
    },
    builtin: false,
    report: { errors: [], warnings: [] },
  };
}

/** A template of yours with folders besides the project: the app here,
 * its API and, optionally, its documentation. */
function appAndApi(): TemplateEntry {
  return {
    id: 'app-and-api',
    name: 'App and API',
    description: 'The app in the project, its API in a folder of its own.',
    folders: [
      { id: 'api', title: 'The API', description: 'The service the app talks to' },
      { id: 'docs', title: 'Documentation', optional: true },
    ],
    roles: [
      role({
        id: 'lead',
        title: 'Lead',
        lead: true,
        model: 'opus',
        effort: 'high',
        autostart: true,
        addFolders: ['api', 'docs'],
      }),
      role({
        id: 'frontend',
        title: 'Frontend',
        model: 'sonnet',
        permissionMode: 'acceptEdits',
        worktree: true,
        paths: ['src/**'],
      }),
      role({
        id: 'backend',
        title: 'Backend',
        model: 'sonnet',
        permissionMode: 'acceptEdits',
        worktree: true,
        folder: 'api',
        paths: ['src/**'],
        addFolders: ['home'],
      }),
    ],
    integration: { branch: 'main', mergeBy: 'lead', review: true },
    idleStopMinutes: 30,
    builtin: false,
    report: { errors: [], warnings: [] },
  };
}

/** The server's checks a mock can make. */
export function validateTemplate(t: Partial<TeamTemplate>): TemplateIssue[] {
  const out: TemplateIssue[] = [];
  const id = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/;
  if (typeof t.id !== 'string' || !id.test(t.id)) {
    out.push({ path: 'id', message: 'Use lower case letters, digits and - (at most 64).' });
  }
  if (typeof t.name !== 'string' || !t.name.trim()) {
    out.push({ path: 'name', message: 'Give the template a name.' });
  }
  const roles = Array.isArray(t.roles) ? t.roles : [];
  if (!roles.length) out.push({ path: 'roles', message: 'A team needs at least one role.' });
  const leads = roles.filter((r) => r.lead).length;
  if (roles.length && leads !== 1) {
    out.push({
      path: 'roles',
      message: leads ? 'Only one role can be the lead.' : 'Make one role the lead ("lead": true).',
    });
  }
  roles.forEach((r, i) => {
    if (!r.id || !id.test(r.id)) out.push({ path: `roles[${i}].id`, message: 'Not a role id.' });
    if (!r.title?.trim())
      out.push({ path: `roles[${i}].title`, message: 'Give the role a title.' });
    // A kind (the server's words): an id, never the lead's, never a role's id.
    const kind = typeof r.kind === 'string' ? r.kind.trim() : '';
    if (kind && r.lead) {
      out.push({
        path: `roles[${i}].kind`,
        message: 'The lead is the only one of its kind: `kind` is for the other roles.',
      });
    } else if (kind && !id.test(kind)) {
      out.push({
        path: `roles[${i}].kind`,
        message: 'Use lower case letters, digits and - (at most 32).',
      });
    } else if (kind && roles.some((x) => x.id === kind)) {
      out.push({
        path: `roles[${i}].kind`,
        message: `"${kind}" is a role's id: give the kind another name.`,
      });
    }
    (r.paths ?? []).forEach((p, j) => {
      if (p.startsWith('/') || p.startsWith('~') || p.split(/[\\/]/).includes('..')) {
        out.push({
          path: `roles[${i}].paths[${j}]`,
          message: 'A path glob is relative to the project (no leading /, ~ or ..).',
        });
      }
    });
  });
  // The flow: each handoff from one role to another, once, with a short note.
  const ids = new Set(roles.map((r) => r.id));
  const pairs = new Set<string>();
  (Array.isArray(t.flow) ? t.flow : []).forEach((h, i) => {
    const from = typeof h?.from === 'string' ? h.from : '';
    const to = typeof h?.to === 'string' ? h.to : '';
    if (!ids.has(from))
      out.push({ path: `flow[${i}].from`, message: `No role is called "${from}".` });
    if (!ids.has(to)) out.push({ path: `flow[${i}].to`, message: `No role is called "${to}".` });
    // The server's words (orchestration/templates.rs `validate`).
    if (from && from === to) {
      out.push({ path: `flow[${i}]`, message: 'A role cannot hand its work to itself.' });
    } else if (pairs.has(`${from}>${to}`)) {
      out.push({ path: `flow[${i}]`, message: 'This handoff is there twice.' });
    }
    pairs.add(`${from}>${to}`);
    if (typeof h?.note === 'string' && [...h.note].length > 200) {
      out.push({ path: `flow[${i}].note`, message: 'At most 200 characters.' });
    }
  });
  const merger = t.integration?.mergeBy;
  if (merger !== undefined && !ids.has(merger)) {
    out.push({ path: 'integration.mergeBy', message: `No role is called "${merger}".` });
  }
  // Review stages (the server's words, `validate_stages`).
  const stages = Array.isArray(t.review?.stages) ? t.review.stages : [];
  if (stages.length > 4) out.push({ path: 'review.stages', message: 'At most 4 stages.' });
  const kinds = roles.map((r) => (typeof r.kind === 'string' ? r.kind.trim() : ''));
  const stageIds = new Set<string>();
  stages.forEach((s, i) => {
    const sid = typeof s?.id === 'string' ? s.id : '';
    if (!id.test(sid) || sid.length > 32) {
      out.push({
        path: `review.stages[${i}].id`,
        message: 'Use lower case letters, digits and - (at most 32).',
      });
    } else if (stageIds.has(sid)) {
      out.push({ path: `review.stages[${i}].id`, message: `Two stages are called "${sid}".` });
    }
    stageIds.add(sid);
    const by = typeof s?.by === 'string' ? s.by.trim() : '';
    if (!by) {
      out.push({
        path: `review.stages[${i}].by`,
        message: 'Say who reviews here: a role, a kind, "lead" or "user".',
      });
    } else if (by === 'lead' || by === 'user') {
      // (The word names one of the two: no other role or kind goes by it.)
      if (roles.some((r, n) => (r.id === by && !r.lead) || kinds[n] === by)) {
        out.push({
          path: `review.stages[${i}].by`,
          message: `A role or a kind is called "${by}", which here means ${by === 'lead' ? 'the lead' : 'you'}: rename it.`,
        });
      }
    } else if (!ids.has(by) && !kinds.includes(by)) {
      out.push({
        path: `review.stages[${i}].by`,
        message: `No role or kind is called "${by}" (or write "lead" or "user").`,
      });
    }
  });
  // The gate and a goal's finish step (`validate_gate`, `validate_finish`).
  const i = t.integration ?? {};
  if (i.gateMinutes !== undefined && !(i.gateMinutes >= 1 && i.gateMinutes <= 240)) {
    out.push({ path: 'integration.gateMinutes', message: 'From 1 to 240 minutes.' });
  }
  if (i.gateRunner === 'auto' && !checkCommands(i).length) {
    out.push({
      path: 'integration.gateRunner',
      message:
        'Mother Claude runs the gate only when there is one: write its command (gate), or a check (checks).',
    });
  }
  // The checks (`validate_checks`), what the screens can get wrong.
  const checks = checksOf(i);
  if (checks.length > MAX_CHECKS) {
    out.push({
      path: 'integration.checks',
      message: `At most ${MAX_CHECKS} checks besides the gate.`,
    });
  }
  const seen = new Set<string>();
  checks.forEach((c, n) => {
    const at = (f: string) => `integration.checks[${n}].${f}`;
    const id = typeof c.id === 'string' ? c.id : '';
    if (!/^[a-z0-9][a-z0-9-]*$/.test(id) || id.length > CHECK_ID_MAX || id === GATE_CHECK) {
      out.push({
        path: at('id'),
        message: `Use lower case letters, digits and - (at most ${CHECK_ID_MAX}).`,
      });
    } else if (seen.has(id)) {
      out.push({ path: at('id'), message: `Two checks are called "${id}".` });
    }
    seen.add(id);
    if (!(typeof c.cmd === 'string' && c.cmd.trim())) {
      out.push({ path: at('cmd'), message: 'Write the command it runs.' });
    }
    if (c.whole && c.folder && c.folder !== 'home') {
      out.push({
        path: at('folder'),
        message:
          'A check on a goal\'s whole change runs in the home folder: leave its folder out, or write "home".',
      });
    }
  });
  if (i.finish === 'merge' || i.finish === 'pr') {
    const branch = i.branch?.trim();
    const target = i.target?.trim();
    if (!branch) {
      out.push({
        path: 'integration.finish',
        message:
          "Name the branch the team integrates into (branch): it is what a goal's work is merged from, or pushed.",
      });
    }
    if (!target) {
      out.push({
        path: 'integration.target',
        message:
          i.finish === 'merge'
            ? "Say which branch a goal's work is merged into (target)."
            : "Say which branch a goal's pull request is opened against (target).",
      });
    } else if (target === branch) {
      out.push({
        path: 'integration.target',
        message: "The team's own branch cannot take its work: name another branch.",
      });
    }
  }
  return out;
}

/** What the server warns about (`validate`): a writer in a shared checkout
 * whose tasks are reviewed in stages, a gate Mother Claude runs where it
 * cannot, a target a kept goal never uses. */
export function templateWarnings(t: Partial<TeamTemplate>): TemplateIssue[] {
  const out: TemplateIssue[] = [];
  const roles = Array.isArray(t.roles) ? t.roles : [];
  if (Array.isArray(t.review?.stages) && t.review.stages.some((s) => s.finalOnly !== true)) {
    roles.forEach((r, i) => {
      if (!r.lead && !r.readOnly && !r.worktree && !r.machine?.trim()) {
        out.push({
          path: `roles[${i}].worktree`,
          message:
            "Its tasks are reviewed on their diff: in a checkout it shares, that diff may hold other roles' commits too. Give it a worktree of its own.",
        });
      }
    });
  }
  const i = t.integration ?? {};
  if (i.gateRunner === 'auto' && checkCommands(i).length) {
    // Once a check names a computer, what roles elsewhere bring back too.
    const everywhere = (i.checks ?? []).some((c) => !!c.machine?.trim());
    const gated = (r: RoleDef) => !!r.worktree || (everywhere && !!r.machine?.trim());
    const shared = roles.filter((r) => !r.lead && !r.readOnly && !gated(r)).map((r) => r.id);
    if (roles.every((r) => r.lead || !gated(r))) {
      out.push({
        path: 'integration.gateRunner',
        message:
          'No role works in a worktree of its own: Mother Claude runs the gate only there, so the lead runs it as before.',
      });
    } else if (shared.length) {
      out.push({
        path: 'integration.gateRunner',
        message: `Mother Claude runs the gate only in a role's own worktree: the lead runs it for the tasks of ${shared.join(', ')}.`,
      });
    }
  }
  if ((i.finish ?? 'keep') === 'keep' && i.target?.trim()) {
    out.push({
      path: 'integration.target',
      message: "It is used only when a goal's work is merged or goes to a pull request (finish).",
    });
  }
  return out;
}

/** What a demo task was in, made up from its number: only once it began. */
function spentOn(
  t: TeamTask,
): Partial<TimeParts> & Record<'workMs' | 'fixesMs' | 'reviewMs' | 'reviewWaitMs', number> {
  const min = (n: number) => (t.status === 'todo' ? 0 : n * 60_000);
  const back = (t.history ?? []).some((h) => h.action === 'sent back');
  return {
    workMs: min(20 + ((t.id * 17) % 31)),
    fixesMs: back ? min(14) : 0,
    reviewMs: t.status === 'done' ? min(6 + (t.id % 5)) : 0,
    reviewWaitMs: t.status === 'done' ? min(t.id % 4) : 0,
  };
}

export class MockTeams {
  private readonly user = new Map<string, TemplateEntry>();
  private readonly teams = new Map<string, TeamView>();
  private readonly tasks = new Map<string, TeamTask[]>();
  /** Each team's thread, oldest first. */
  private readonly threads = new Map<string, TeamMessage[]>();
  /** Each team's routines, whole, in the order they were made. */
  private readonly routines = new Map<string, Routine[]>();
  /** The templates sessions proposed, newest first (`proposals.rs`). */
  private proposals: TemplateProposal[] = [
    {
      id: 'tp_00a1b2c3d4e5',
      why: 'Release notes for each version, written from the merged pull requests and checked by an editor.',
      at: Date.now() - 50 * M,
      session: 'c3d4e5f6-0000-4000-8000-00000000b001',
      cwd: '/Users/me/dev/storefront',
      sessionName: 'Plan the release notes',
      projectName: 'storefront',
      leftOut: [{ role: 'writer', what: 'computer', value: 'DESKTOP-PC' }],
      template: {
        id: 'release-notes',
        name: 'Release notes',
        description: 'A writer drafts the notes of each release; an editor checks them.',
        roles: [
          {
            id: 'lead',
            title: 'Lead',
            lead: true,
            charter: 'You plan each release’s notes and hand the writing to the writer.',
          },
          {
            id: 'writer',
            title: 'Writer',
            charter: 'You write the notes from the merged pull requests, one line per change.',
            paths: ['docs/releases/**'],
          },
        ],
        routines: [
          {
            repeat: { kind: 'weekly', days: [5], time: '16:00' },
            task: { title: 'Draft this week’s notes', role: 'writer' },
          },
        ],
      },
    },
  ];
  /** Each routine's last runs, oldest first (`Routine.history`), by its id. */
  private readonly routineRuns = new Map<string, RoutineRun[]>();
  /** What was done to each team itself (the audit's `team.*` lines), oldest
   * first. */
  private readonly teamEvents = new Map<string, ActivityEvent[]>();
  /** Each team's goals, and the rulings on its board (oldest first). */
  private readonly goals = new Map<string, TeamGoal[]>();
  private readonly decisions = new Map<string, Decision[]>();
  private readonly events: ObservedEvent[] = [];
  private nextTask = new Map<string, number>();
  /** Project folders made here (`POST /teams/projects`). */
  private readonly made = new Set<string>();
  /** Each team's template as it runs (its start's changes in it). */
  private readonly running = new Map<string, TeamTemplate>();
  /** The versions the user's templates' saves replaced, oldest first. */
  private readonly versions = new Map<string, MockVersion[]>();
  /** The settings a running team's edits replaced, oldest first. */
  private readonly teamVersions = new Map<string, MockTeamVersion[]>();
  /** The roles each team's lead asked for, answered or not, oldest first. */
  private readonly requests = new Map<string, RoleRequest[]>();
  /** The gate command confirmed for each team (its SHA-256). */
  private readonly gateSha = new Map<string, string>();
  /** Since when a finished task's work waits to be merged. */
  private readonly mergesSince = Date.now();
  /** Teams whose board changed since their view last went out. */
  private readonly stale = new Set<string>();

  /** What is between the teams that work for one another. */
  private readonly links = new MockLinks({
    teams: this.teams,
    tasks: this.tasks,
    goals: this.goals,
    desktop: () => this.host.desktop,
    exists: (path) => this.exists(path),
    make: (path) => void this.made.add(path),
    update: (team, f) => this.update(team, f),
  });

  /** The teams of an application, at once. */
  private readonly application = new MockApplication({
    teams: this.teams,
    tasks: this.tasks,
    goals: this.goals,
    needs: (t) => (t.stopped ? [] : this.needsOf(t)),
    cost: (t) => this.costsOf(t),
    asksLeader: (t, g) => this.links.asksLeader(t, g),
    working: (t) => this.pauseAsks(t),
    pause: (t, now) => void this.pauseIt(t, now, true),
    goOn: (t) => void this.goOn(t),
    stop: (t) => void this.stopIt(t),
  });

  constructor(private readonly host: TeamsHost) {
    this.seed(Date.now());
    this.seedLinked(Date.now());
    for (const own of [newsletter(), appAndApi()]) this.user.set(own.id, own);
  }

  /** The answer to a request this mock takes, or null. */
  route(path: string, method: string, body: unknown, q?: URLSearchParams): Response | null {
    const b = (body && typeof body === 'object' ? body : {}) as Body;
    if (path === '/team-templates' && method === 'GET') {
      const own = [...this.user.values()].map((t) => {
        const kept = this.versions.get(t.id)?.length;
        return kept ? { ...t, revisions: kept } : t;
      });
      return json({ templates: [...builtins(), ...own] });
    }
    const rv = /^\/team-templates\/([^/]+)\/revisions(?:\/(\d+)(?:\/(restore))?)?$/.exec(path);
    if (rv) return this.templateVersion(decodeURIComponent(rv[1]), rv[2], !!rv[3], method);
    if (path === '/team-templates/validate' && method === 'POST') {
      const t = (b['template'] ?? b) as Partial<TeamTemplate>;
      const errors = validateTemplate(t);
      return json({ ok: !errors.length, errors, warnings: templateWarnings(t) });
    }
    if (path === '/team-templates' && method === 'POST') return this.saveTemplate(b, true);
    if (path === '/team-template-proposals' && method === 'GET') {
      return json({
        proposals: this.proposals.map((p) => {
          const errors = validateTemplate(p.template);
          return { ...p, report: { errors, warnings: templateWarnings(p.template) } };
        }),
      });
    }
    const pm = /^\/team-template-proposals\/(tp_[0-9a-f]{12})$/.exec(path);
    if (pm && method === 'DELETE') {
      if (!this.host.desktop && !this.mayManage()) {
        return fail(403, 'desktop_only', 'Only the desktop app or a paired device can do this.');
      }
      const before = this.proposals.length;
      this.proposals = this.proposals.filter((p) => p.id !== pm[1]);
      if (this.proposals.length === before) {
        return fail(404, 'proposal_not_found', 'No such proposed template.');
      }
      this.host.broadcast({ t: 'teams', proposals: true });
      return new Response(null, { status: 204 });
    }
    const tm = /^\/team-templates\/([^/]+)(?:\/(duplicate))?$/.exec(path);
    if (tm) {
      const id = decodeURIComponent(tm[1]);
      if (tm[2] === 'duplicate' && method === 'POST') return this.duplicate(id, b);
      if (method === 'PUT') {
        if (b['id'] !== id) {
          return fail(422, 'template_id_mismatch', "The template's id is the one in the address.");
        }
        return this.saveTemplate(b, false);
      }
      if (method === 'DELETE') {
        if (builtins().some((t) => t.id === id)) {
          return fail(409, 'builtin_template', 'A built-in template cannot be changed.');
        }
        if (!this.user.delete(id)) return fail(404, 'template_not_found', `No template "${id}".`);
        this.host.broadcast({ t: 'teams', templates: true });
        return new Response(null, { status: 204 });
      }
    }
    if (path === '/teams' && method === 'GET') {
      return json({ teams: [...this.teams.values()].sort((a, c) => c.createdAt - a.createdAt) });
    }
    if (path === '/teams' && method === 'POST') return this.start(b);
    if (path === '/media' && method === 'GET') {
      return new Response(Uint8Array.from(atob(RECORDING), (c) => c.charCodeAt(0)));
    }
    if (path === '/teams/models' && method === 'POST') {
      const template = this.startedFrom(b);
      if (!template) return fail(404, 'template_not_found', 'No such template.');
      const overrides = (b['overrides'] ?? {}) as Record<string, RoleOverride>;
      const roles = modelsOf(template, overrides, this.host.policy(), b['quick'] === true);
      return json({ roles });
    }
    if (path === '/teams/tools' && method === 'POST') {
      return json({ tools: this.toolsNamed(str(b['template'])) });
    }
    if (path === '/teams/projects' && method === 'POST') return this.newProject(b);
    if (path === '/teams/copies' && method === 'POST') return this.links.copy(b);
    if (path === '/teams/events' && method === 'GET')
      return json({ events: [...this.events].reverse() });
    if (path === '/teams/needs' && method === 'GET') {
      const all: TeamNeedOf[] = [...this.teams.values()].flatMap((t) => needsOfTeam(t));
      return json({ needs: needsInOrder(all) });
    }
    const m = /^\/teams\/([^/]+)(?:\/(.+))?$/.exec(path);
    if (!m) return null;
    const team = this.teams.get(decodeURIComponent(m[1]));
    if (!team) return fail(404, 'team_not_found', 'No such team.');
    const rest = m[2] ?? '';
    if (!rest && method === 'GET') return json(team);
    if (!rest && method === 'DELETE') {
      if (!team.stopped) return fail(409, 'team_running', 'Stop the team before removing it.');
      const linked = this.links.confirm(team, 'remove', q?.get('confirmLinks') === 'true');
      if (linked) return linked;
      this.teams.delete(team.id);
      this.unlink(team);
      this.threads.delete(team.id);
      this.teamEvents.delete(team.id);
      this.host.broadcast({ t: 'teams', removed: team.id });
      return new Response(null, { status: 204 });
    }
    const between =
      this.links.route(team, rest, method, b) ?? this.application.route(team, rest, method, b);
    if (between) return between;
    if (rest === 'stop' && method === 'POST') {
      const linked = this.links.confirm(team, 'stop', b['confirmLinks'] === true);
      if (linked) return linked;
      return json(this.stopIt(team));
    }
    if (rest === 'resume' && method === 'POST') {
      const unconfirmed = this.confirmGate(
        team,
        b,
        'Resuming a team whose gate Mother Claude runs',
      );
      if (unconfirmed) return unconfirmed;
      if (runsGateUnasked(team)) this.gateSha.set(team.id, commandsSha(team));
      if (team.stopped) this.noteTeam(team, 'resume');
      const view = this.update(team, (t) => (t.stopped = false));
      this.linkedChanged(view);
      return json(view);
    }
    if (rest === 'pause' && method === 'POST') return this.pauseTeam(team, b);
    if (rest === 'unpause' && method === 'POST') return this.unpauseTeam(team);
    if (rest === 'quick' && method === 'PUT') {
      const next = this.update(team, (t) => {
        if (b['quick'] === true) t.quick = true;
        else delete t.quick;
      });
      return json(next);
    }
    if (rest === 'unasked' && method === 'PUT') {
      if (b['unasked'] === true && !this.host.desktop) {
        return fail(403, 'dangerous_blocked', UNASKED_REFUSED);
      }
      const next = this.update(team, (t) => {
        if (b['unasked'] === true) t.unasked = true;
        else delete t.unasked;
      });
      return json(next);
    }
    const rm = /^roles\/([^/]+)\/(start|stop|take)$/.exec(rest);
    if (rm) return this.roleAction(team, decodeURIComponent(rm[1]), rm[2], method, b);
    if (rest === 'template' && method === 'GET') return json(this.templateOf(team));
    if (rest === 'revisions' && method === 'GET') {
      const list = this.teamVersions.get(team.id) ?? [];
      return json({
        revisions: [...list].reverse().map((v) => {
          const row: Partial<MockTeamVersion> = { ...v };
          delete row.template;
          delete row.accounts;
          delete row.chosen;
          return row;
        }),
      });
    }
    const tv = /^revisions\/(\d+)$/.exec(rest ?? '');
    if (tv && method === 'GET') {
      const v = this.teamVersions.get(team.id)?.find((x) => x.n === Number(tv[1]));
      return v
        ? json(v)
        : fail(
            404,
            'revision_not_found',
            `No earlier version ${tv[1]} of this team's settings is kept.`,
          );
    }
    if (rest === 'roles' && method === 'POST') return this.addRole(team, b);
    const em = /^roles\/([^/]+)$/.exec(rest);
    if (em && method === 'PATCH') return this.changeRole(team, decodeURIComponent(em[1]), b);
    if (em && method === 'DELETE') return this.removeRole(team, decodeURIComponent(em[1]));
    if (rest === 'settings' && method === 'PATCH') return this.changeSettings(team, b);
    if (rest === 'role-requests' && method === 'GET') {
      return json({ requests: [...(this.requests.get(team.id) ?? [])].reverse() });
    }
    const qm = /^role-requests\/([^/]+)$/.exec(rest);
    if (qm && method === 'POST') return this.answerRequest(team, qm[1], b);
    if (rest === 'tasks' && method === 'GET') {
      return json({ tasks: [...(this.tasks.get(team.id) ?? [])].sort((a, c) => c.id - a.id) });
    }
    if (rest === 'messages' && method === 'GET') {
      return json({ messages: this.threads.get(team.id) ?? [] });
    }
    if (rest === 'messages' && method === 'POST') return this.postMessage(team, b);
    if (rest === 'activity' && method === 'GET') return this.activity(team, q);
    if (rest === 'costs' && method === 'GET') return this.costs(team);
    if (rest === 'routines' || rest.startsWith('routines/')) {
      return this.routine(team, rest.slice('routines'.length + 1), method, b);
    }
    if (rest === 'tasks' && method === 'POST') return this.createTask(team, b);
    const dm = /^tasks\/(\d+)\/deliverables\/(\d+)(\/open)?$/.exec(rest);
    if (dm && method === 'GET') {
      const shown = this.deliverable(team, Number(dm[1]), Number(dm[2]));
      return dm[3] && shown.ok ? json({ url: MEDIA, mime: 'video/mp4', size: 2166 }) : shown;
    }
    if (rest === 'tools' && method === 'GET') {
      return json({ tools: this.toolsNamed(team.templateId, this.toolsAllowed.get(team.id)) });
    }
    if (rest === 'tools' && method === 'PUT') return this.allowTools(team, b);
    const wm = /^tasks\/(\d+)\/(diff|gate|gate\/skip|review)$/.exec(rest);
    if (wm) {
      const task = (this.tasks.get(team.id) ?? []).find((t) => t.id === Number(wm[1]));
      if (!task) return fail(404, 'task_not_found', `No task ${wm[1]} on this board.`);
      if (wm[2] === 'diff' && method === 'GET') return this.diff(task, q);
      if (wm[2] === 'gate' && method === 'GET') return this.gateView(task, q);
      if (wm[2] === 'gate/skip' && method === 'POST') return this.gateSkip(team, task, b);
      if (wm[2] === 'gate' && method === 'POST') return this.gateAgain(team, task);
      if (wm[2] === 'gate' && method === 'DELETE') return this.gateCancel(team, task);
      if (wm[2] === 'review' && method === 'POST') return this.review(team, task, b);
    }
    const km = /^tasks\/(\d+)$/.exec(rest);
    if (km) {
      const task = (this.tasks.get(team.id) ?? []).find((t) => t.id === Number(km[1]));
      if (!task) return fail(404, 'task_not_found', `No task ${km[1]} on this board.`);
      if (method === 'GET') return json(task);
      if (method === 'PATCH') {
        const linked =
          b['status'] === 'cancelled' &&
          this.links.confirm(team, { task: task.id }, b['confirmLinks'] === true);
        return linked || this.patchTask(team, task, b as TaskPatch);
      }
    }
    if (rest === 'goals' && method === 'GET') {
      return json({
        goals: goalsInOrder(this.goals.get(team.id) ?? []).map((g) => this.shownGoal(team, g)),
      });
    }
    if (rest === 'goals' && method === 'POST') return this.createGoal(team, b);
    const retro = /^goals\/(\d+)\/retrospective$/.exec(rest);
    if (retro && method === 'GET') {
      const goal = this.goal(team, Number(retro[1]));
      if (!goal) return fail(404, 'goal_not_found', `No goal ${retro[1]} on this board.`);
      return json(this.retrospective(team, goal));
    }
    const sm = /^goals\/(\d+)\/suggestions\/(\d+)\/(apply|dismiss)$/.exec(rest);
    if (sm && method === 'POST') {
      const goal = this.goal(team, Number(sm[1]));
      if (!goal) return fail(404, 'goal_not_found', `No goal ${sm[1]} on this board.`);
      return this.decideSuggestion(team, goal, Number(sm[2]), sm[3] === 'apply', b);
    }
    const am = /^goals\/(\d+)\/questions\/(\d+)$/.exec(rest);
    if (am && method === 'POST') {
      const goal = (this.goals.get(team.id) ?? []).find((g) => g.id === Number(am[1]));
      if (!goal) return fail(404, 'goal_not_found', `No goal ${am[1]} on this board.`);
      return this.answerQuestion(team, goal, Number(am[2]), b);
    }
    const pkg = /^goals\/(\d+)\/packages\/([^/]+)\/(\d+)(\/reveal)?$/.exec(rest);
    if (pkg) {
      const goal = this.goal(team, Number(pkg[1]));
      const files = goal?.packages?.find((x) => x.check === decodeURIComponent(pkg[2]))?.files;
      const file = files?.[Number(pkg[3]) - 1];
      if (!file) {
        return fail(
          404,
          'package_not_found',
          `Goal ${pkg[1]} has no such file, or it is no longer kept.`,
        );
      }
      if (pkg[4] && method === 'POST') return new Response(null, { status: 204 });
      // The demo keeps no installer: a line of text in its place.
      if (!pkg[4] && method === 'GET') return new Response(`Demo of ${file.path}\n`);
    }
    const gm = /^goals\/(\d+)(?:\/(send-back|diff|review|gate|gate\/skip))?$/.exec(rest);
    if (gm) {
      const goal = (this.goals.get(team.id) ?? []).find((g) => g.id === Number(gm[1]));
      if (!goal) return fail(404, 'goal_not_found', `No goal ${gm[1]} on this board.`);
      if (gm[2] === 'send-back' && method === 'POST') return this.sendBack(team, goal, b);
      if (gm[2] === 'diff' && method === 'GET') return this.goalDiff(team, goal, q);
      if (gm[2] === 'review' && method === 'POST') return this.reviewGoal(team, goal, b);
      if (gm[2] === 'gate' && method === 'GET') return this.goalGateView(goal, q);
      if (gm[2] === 'gate/skip' && method === 'POST') return this.goalGateSkip(team, goal, b);
      if (gm[2] === 'gate' && method === 'DELETE') return this.goalGateCancel(team, goal);
      if (!gm[2] && method === 'GET') return json(this.shownGoal(team, goal));
      if (!gm[2] && method === 'PATCH') {
        const linked =
          b['status'] === 'cancelled' &&
          this.links.confirm(team, { goal: goal.id }, b['confirmLinks'] === true);
        return linked || this.patchGoal(team, goal, b);
      }
    }
    if (rest === 'decisions' && method === 'GET') {
      const goal = Number(q?.get('goal') ?? NaN);
      const task = Number(q?.get('task') ?? NaN);
      const tasks = this.tasks.get(team.id) ?? [];
      const ofGoal = (d: Decision) =>
        d.goal === goal ||
        (d.task !== undefined && tasks.find((t) => t.id === d.task)?.goalId === goal);
      return json({
        decisions: (this.decisions.get(team.id) ?? []).filter(
          (d) => (Number.isNaN(goal) || ofGoal(d)) && (Number.isNaN(task) || d.task === task),
        ),
      });
    }
    return null;
  }

  // ───────────────────────────────────────────────────────────── templates

  private saveTemplate(b: Body, create: boolean): Response {
    if (!this.host.desktop && !this.mayManage()) {
      return fail(403, 'desktop_only', 'Only the desktop app or a paired device can do this.');
    }
    const t = (b['template'] ?? b) as TeamTemplate;
    if (builtins().some((x) => x.id === t.id)) {
      return fail(409, 'builtin_template', 'A built-in template cannot be changed; duplicate it.');
    }
    const errors = validateTemplate(t);
    if (errors.length) {
      return fail(422, 'invalid_template', `${errors[0].path}: ${errors[0].message}`);
    }
    if (create && this.user.has(t.id)) {
      return fail(409, 'template_exists', `A template called "${t.id}" exists already.`);
    }
    if (!create && !this.user.has(t.id)) {
      return fail(404, 'template_not_found', `No template "${t.id}".`);
    }
    const was = this.user.get(t.id);
    if (was) this.keepVersion(was, t);
    this.user.set(t.id, {
      ...t,
      builtin: false,
      report: { errors: [], warnings: templateWarnings(t) },
    });
    this.host.broadcast({ t: 'teams', templates: true });
    // Saved from a session's proposal: the proposal is gone.
    const from = create && typeof b['proposal'] === 'string' ? b['proposal'] : '';
    if (from && this.proposals.some((p) => p.id === from)) {
      this.proposals = this.proposals.filter((p) => p.id !== from);
      this.host.broadcast({ t: 'teams', proposals: true });
    }
    return json(t, create ? 201 : 200);
  }

  /** The version a save replaces, kept as the server keeps it: none when
   * nothing changed, the last 20. */
  private keepVersion(was: TemplateEntry, next: TeamTemplate): void {
    const before: Partial<TemplateEntry> = { ...was };
    delete before.builtin;
    delete before.report;
    delete before.revisions;
    if (templateJson(before as TeamTemplate) === templateJson(next)) return;
    const list = this.versions.get(was.id) ?? [];
    const now = Date.now();
    list.push({
      n: (list.at(-1)?.n ?? 0) + 1,
      savedAt: list.at(-1)?.replacedAt ?? 0,
      replacedAt: now,
      template: structuredClone(before as TeamTemplate),
    });
    this.versions.set(was.id, list.slice(-20));
  }

  /** `…/revisions`, `…/revisions/{n}` and `…/revisions/{n}/restore` of a
   * template. */
  private templateVersion(id: string, n: string | undefined, restore: boolean, method: string) {
    const list = this.versions.get(id) ?? [];
    if (!n && method === 'GET') {
      if (!this.user.has(id) && !builtins().some((t) => t.id === id)) {
        return fail(404, 'template_not_found', `No template "${id}".`);
      }
      return json({
        revisions: [...list].reverse().map((v) => ({
          n: v.n,
          savedAt: v.savedAt,
          replacedAt: v.replacedAt,
          name: v.template.name,
          roles: v.template.roles.length,
        })),
      });
    }
    const v = list.find((x) => x.n === Number(n));
    if (!v)
      return fail(404, 'revision_not_found', `No version ${n} of the template "${id}" is kept.`);
    if (!restore && method === 'GET') {
      const report = {
        errors: validateTemplate(v.template),
        warnings: templateWarnings(v.template),
      };
      return json({ ...v, report });
    }
    if (restore && method === 'POST')
      return this.saveTemplate(structuredClone(v.template) as Body, false);
    return null;
  }

  /** A running team's settings an edit replaces, with that edit in words. */
  private keepTeamVersion(team: TeamView, before: TeamTemplate, after: TeamTemplate): void {
    const was = new Map(before.roles.map((r) => [r.id, r]));
    const now = new Map(after.roles.map((r) => [r.id, r]));
    const added = after.roles.find((r) => !was.has(r.id));
    const removed = before.roles.find((r) => !now.has(r.id));
    const changed = after.roles.find(
      (r) => was.has(r.id) && JSON.stringify(was.get(r.id)) !== JSON.stringify(r),
    );
    const [edit, role] = added
      ? ['add', added]
      : removed
        ? ['remove', removed]
        : changed
          ? ['change', changed]
          : ['settings', undefined];
    const list = this.teamVersions.get(team.id) ?? [];
    const at = Date.now();
    list.push({
      n: (list.at(-1)?.n ?? 0) + 1,
      savedAt: list.at(-1)?.replacedAt ?? team.createdAt,
      replacedAt: at,
      edit,
      role: role?.id,
      roleTitle: role?.title,
      words: edit === 'change' || edit === 'settings' ? 'what the editor changed' : undefined,
      by: this.host.desktop ? 'desktop' : 'Phone',
      roles: before.roles.length,
      template: structuredClone(before),
      accounts: {},
      chosen: Object.fromEntries(
        team.roles.flatMap((r) => (r.chosen ? [[r.id, structuredClone(r.chosen)]] : [])),
      ),
    });
    this.teamVersions.set(team.id, list.slice(-20));
  }

  /** A paired phone may write templates (`ManageData`). */
  private mayManage(): boolean {
    return true;
  }

  private duplicate(id: string, b: Body): Response {
    const src = [...builtins(), ...this.user.values()].find((t) => t.id === id);
    if (!src) return fail(404, 'template_not_found', `No template "${id}".`);
    let copy = `${id}-copy`;
    for (let n = 2; this.user.has(copy) || builtins().some((t) => t.id === copy); n++) {
      copy = `${id}-copy-${n}`;
    }
    const name =
      typeof b['name'] === 'string' && b['name'].trim() ? b['name'].trim() : `${src.name} (copy)`;
    const t: TemplateEntry = { ...src, id: copy, name, builtin: false };
    this.user.set(copy, t);
    this.host.broadcast({ t: 'teams', templates: true });
    return json(t, 201);
  }

  // ───────────────────────────────────────────────────────────── teams

  /** A folder a team may start in: a known project, one made here, or —
   * from the desktop, which may start in any folder — one in the home
   * folder the known projects are in (the mock's stand-in for "it exists"). */
  private exists(path: string): boolean {
    const homes = new Set(
      this.host
        .projects()
        .map((p) => /^\/[^/]+\/[^/]+\//.exec(p.path)?.[0])
        .filter((h): h is string => !!h),
    );
    return (
      this.host.projects().some((p) => p.path === path) ||
      this.made.has(path) ||
      (this.host.desktop && [...homes].some((h) => path.startsWith(h)))
    );
  }

  private newProject(b: Body): Response {
    if (!this.host.desktop) {
      return fail(403, 'desktop_only', 'Only the desktop app can do this.');
    }
    const parent = (typeof b['parent'] === 'string' ? b['parent'] : '').trim().replace(/\/+$/, '');
    const name = (typeof b['name'] === 'string' ? b['name'] : '').trim();
    if (!name || name === '.' || name === '..' || /[/\\<>:"|?*]/.test(name)) {
      return fail(
        422,
        'invalid_name',
        'A folder\'s name is one name, without / \\ < > : " | ? * (it is not a path).',
      );
    }
    if (!parent.startsWith('/')) {
      return fail(422, 'invalid_cwd', `${parent || 'That'} is not a full path on this computer.`);
    }
    const path = `${parent}/${name}`;
    if (this.made.has(path) || this.host.projects().some((p) => p.path === path)) {
      return fail(
        409,
        'folder_exists',
        `${path} exists already: choose another name, or start the team on that folder.`,
      );
    }
    this.made.add(path);
    return json({ path, name, commit: '4b825dc642cb6eb9a060e54bf8d69288fbee4904' }, 201);
  }

  /** The template a start names, or what its starter made of it for this team
   * alone (`adapted`). */
  private startedFrom(b: Body): TemplateEntry | undefined {
    const saved = [...builtins(), ...this.user.values()].find((t) => t.id === b['template']);
    const own = b['adapted'];
    if (!saved || !own || typeof own !== 'object') return saved;
    const { id, builtin, report } = saved;
    return { ...(structuredClone(own) as TeamTemplate), id, builtin, report };
  }

  private start(b: Body): Response {
    const project = typeof b['project'] === 'string' ? b['project'].trim() : '';
    if (!this.exists(project)) {
      return fail(422, 'invalid_cwd', `${project || 'That'} is not a directory.`);
    }
    if ([...this.teams.values()].some((t) => t.project === project)) {
      return fail(
        409,
        'team_exists',
        'This project has a team already: resume it, or remove it first.',
      );
    }
    const template = this.startedFrom(b);
    if (!template) return fail(404, 'template_not_found', 'No such template.');
    const wrong = b['adapted'] ? validateTemplate(template)[0] : undefined;
    if (wrong) return fail(422, 'invalid_template', `${wrong.path}: ${wrong.message}`);
    const link = this.links.check(b['ledBy'], project);
    if (link instanceof Response) return link;
    const overrides = (b['overrides'] ?? {}) as Record<string, RoleOverride>;
    const roles: RoleDef[] = template.roles.map((r) => ({ ...r, ...(overrides[r.id] ?? {}) }));
    const bound = (b['folders'] ?? {}) as Record<string, { path?: string; machine?: string }>;
    const slots = template.folders ?? [];
    for (const id of Object.keys(bound)) {
      if (!slots.some((s) => s.id === id)) {
        return fail(422, 'folder_unknown', `The template names no folder "${id}".`);
      }
    }
    const left = slots.find((s) => !s.optional && !bound[s.id]?.path?.trim());
    if (left) {
      return fail(
        422,
        'folder_missing',
        `Say where the ${left.title} folder is: the template needs it.`,
      );
    }
    // The template's routines its starter picked, by their places in it.
    const offered = Array.isArray(template.routines) ? template.routines : [];
    const picks: number[] = [];
    for (const n of Array.isArray(b['routines']) ? (b['routines'] as unknown[]) : []) {
      if (typeof n !== 'number' || !Number.isInteger(n) || n < 0 || n >= offered.length) {
        return fail(
          422,
          'invalid_routine',
          `The template has ${offered.length} routines: there is no routine ${String(n)} (they count from 0).`,
        );
      }
      if (!picks.includes(n)) picks.push(n);
    }
    if (
      roles.some((r) => ['bypassPermissions', 'dontAsk'].includes(r.permissionMode ?? '')) &&
      !this.host.desktop
    ) {
      return fail(
        403,
        'dangerous_blocked',
        'Starting a team with a role that runs without permission prompts is restricted to the Mother Claude desktop app.',
      );
    }
    if (b['unasked'] === true && !this.host.desktop) {
      return fail(403, 'dangerous_blocked', UNASKED_REFUSED);
    }
    const unconfirmed = this.confirmGate(
      template,
      b,
      'Starting a team whose gate Mother Claude runs',
    );
    if (unconfirmed) return unconfirmed;
    const label = project.split('/').filter(Boolean).pop() ?? 'project';
    const now = Date.now();
    const team: TeamView = {
      id: `tm_${Math.random().toString(16).slice(2, 14).padEnd(12, '0')}`,
      project,
      label,
      templateId: template.id,
      templateName: template.name,
      account: typeof b['account'] === 'string' ? b['account'] : 'default',
      stopped: false,
      createdAt: now,
      integration: template.integration ?? {},
      idleStopMinutes: template.idleStopMinutes ?? 30,
      reviews: template.integration?.review ?? true,
      approvals: (b['approvals'] as TeamView['approvals']) ?? template.approvals ?? {},
      roles: roles.map((r) => {
        const view = this.roleView(label, r, r.autostart ? 'starting' : 'notStarted');
        const own = overrides[r.id]?.account;
        if (own && own !== (typeof b['account'] === 'string' ? b['account'] : 'default')) {
          view.account = own;
        }
        const chosen = chosenIn(overrides[r.id]);
        if (chosen.model || chosen.effort) view.chosen = chosen;
        // It never ran: only what is chosen for it, no default of Claude's.
        if (!byChatGpt(r)) [view.model, view.effort] = [chosen.model, chosen.effort];
        if (r.folder) {
          view.folder = r.folder;
          if (!bound[r.folder]?.path?.trim()) {
            view.noFolder = `Its folder (${slots.find((s) => s.id === r.folder)?.title ?? r.folder}) was not set when the team started.`;
            view.state = 'notStarted';
          }
        }
        return view;
      }),
      ...(slots.length
        ? {
            folders: slots.map((s) => ({
              id: s.id,
              title: s.title,
              description: s.description,
              optional: !!s.optional,
              ...(bound[s.id]?.path?.trim() ? { path: bound[s.id]?.path?.trim() } : {}),
              ...(bound[s.id]?.machine
                ? { machine: bound[s.id]?.machine, machineName: bound[s.id]?.machine }
                : {}),
            })),
          }
        : {}),
      counts: {},
      ...(typeof b['brief'] === 'string' && b['brief'] ? { brief: b['brief'] } : {}),
      ...(b['quick'] === true ? { quick: true } : {}),
      ...(b['unasked'] === true ? { unasked: true } : {}),
      ...(link ? { ledBy: link } : {}),
      ...(this.links.copyOf(project) ? { copyOf: this.links.copyOf(project) } : {}),
    };
    this.teams.set(team.id, team);
    this.tasks.set(team.id, []);
    const named = this.toolsNamed(template.id);
    if (named.length) {
      const allow = Array.isArray(b['allowTools']) ? (b['allowTools'] as string[]) : [];
      this.toolsAllowed.set(team.id, allow);
      team.outsideTools = { named: named.length, allowed: allow.length };
    }
    if (runsGateUnasked(template)) this.gateSha.set(team.id, commandsSha(template));
    const own: TeamTemplate = {
      ...structuredClone(template),
      roles: roles.map((r) => {
        const def: RoleDef = { ...r };
        delete def['account'];
        return def;
      }),
      approvals: team.approvals,
    };
    // Its copy of the template keeps none of the routines it offered: the
    // picked ones are the team's own.
    delete own.routines;
    this.running.set(team.id, own);
    if (picks.length) {
      this.setRoutines(
        team,
        picks.map((n, i) => {
          const r = offered[n];
          return {
            id: `rt_${(Date.now() + i).toString(16).padStart(12, '0').slice(-12)}`,
            repeat: r.repeat,
            task: structuredClone(r.task),
            skipIfOpen: r.skipIfOpen === true,
            enabled: true,
            nextAt: nextTimes(r.repeat, now, 1)[0],
            runs: 0,
            createdAt: now,
            createdBy: this.host.desktop ? 'Desktop' : 'Phone',
          };
        }),
      );
    }
    // The brief is the board's first goal: the lead plans it.
    const brief = typeof b['brief'] === 'string' ? b['brief'].trim() : '';
    this.goals.set(
      team.id,
      brief ? [this.newGoal(1, brief.split('\n')[0].slice(0, 120), brief, 'planning', now)] : [],
    );
    if (brief) team.briefGoal = 1;
    this.links.joined(team, b['ledBy'] as StartLink | undefined, template.teams);
    this.links.view(team);
    this.host.broadcast({ t: 'teams', team });
    // The lead comes up a moment later.
    setTimeout(() => {
      this.update(team, (t) => {
        for (const r of t.roles) {
          if (r.state === 'starting') {
            r.state = 'idle';
            r.sessionId = crypto.randomUUID();
            r.startedAt = Date.now();
          }
        }
      });
    }, 700);
    return json(team, 201);
  }

  private roleView(label: string, r: RoleDef, state: RoleView['state']): RoleView {
    return {
      id: r.id,
      title: r.title,
      lead: !!r.lead,
      description: r.description,
      state,
      ...(USED_UP && r.id === 'scout' ? { standIn: { since: Date.now(), until: USED_UP } } : {}),
      sessionName: `${label}/${r.id}`,
      foreign: false,
      model: r.model,
      effort: r.effort,
      permissionMode: r.permissionMode ?? 'default',
      worktree: !!r.worktree,
      worktreePath: r.worktree ? `.claude/worktrees/${r.id}` : undefined,
      paths: r.paths ?? [],
      readOnly: !!r.readOnly,
      budgetUsd: r.budgetUsd,
      budgetApplied: false,
      autostart: !!r.autostart,
      classes: r.classes ?? [],
      queuedTasks: 0,
      guardDenials: 0,
    };
  }

  // ──────────────────────────────────────── changing a running team

  /** `GET /teams/{id}/template`: the team's template as it runs. */
  private templateOf(team: TeamView): TeamTemplate {
    const kept = this.running.get(team.id);
    if (kept) return structuredClone(kept);
    const src = [...builtins(), ...this.user.values()].find((t) => t.id === team.templateId);
    const t: TeamTemplate = src
      ? (JSON.parse(templateJson(src)) as TeamTemplate)
      : { id: team.templateId, name: team.templateName, roles: [] };
    return { ...t, integration: team.integration, approvals: team.approvals };
  }

  /** Why role `id` may not go, or not move, now (`409 role_busy`), as the
   * server says it; `removal`: it goes. */
  private roleBusy(
    team: TeamView,
    after: TeamTemplate,
    id: string,
    removal: boolean,
  ): Response | null {
    const r = team.roles.find((x) => x.id === id);
    if (!r) return null;
    const busy = (m: string) => failWith(409, 'role_busy', m, { role: id });
    if (removal && r.lead) return busy(`A team needs its lead: the ${r.title} role stays.`);
    if (['running', 'idle', 'starting'].includes(r.state)) {
      return busy(
        removal
          ? `The ${r.title} role's session runs: stop the role first.`
          : `The ${r.title} role's session runs where it works now: stop the role first, then change where it works.`,
      );
    }
    const tasks = (this.tasks.get(team.id) ?? []).filter((t) => t.role === id);
    if (!removal) {
      const underWay = tasks.filter((t) => ['claimed', 'in_progress', 'review'].includes(t.status));
      return underWay.length
        ? busy(
            `The ${r.title} role has work under way where it works now (${underWay.map((t) => `task ${t.id}`).join(', ')}): change where it works once that work is done, or back on the board.`,
          )
        : null;
    }
    // What still names it, in the server's order.
    const named: string[] = [];
    for (const s of after.review?.stages ?? []) {
      if (s.by === id) named.push(`review stage ${s.id} names it`);
    }
    if ((after.flow ?? []).some((h) => h.from === id || h.to === id)) {
      named.push('the flow hands work to it or on from it');
    }
    if (after.integration?.mergeBy === id) named.push("it merges the team's work");
    const open = tasks.filter((t) => !taskEnded(t));
    if (open.length) {
      const list = open.map((t) => `task ${t.id}`).join(', ');
      named.push(`${list} ${open.length === 1 ? 'is' : 'are'} not over`);
    }
    return named.length
      ? busy(
          `The ${r.title} role is still part of how the team works: ${named.join('; ')}. Change that first.`,
        )
      : null;
  }

  /** Make `next` the team's template, as the server checks it: valid, the
   * dangerous right when `dangerous` says why, then each role's view. */
  private edited(
    team: TeamView,
    next: TeamTemplate,
    dangerous: string | null,
    { accounts = {}, chosen = {} }: MockOwn = {},
    status = 200,
  ): Response {
    const errors = validateTemplate(next);
    if (errors.length) {
      return fail(422, 'invalid_template', `${errors[0].path}: ${errors[0].message}`);
    }
    if (dangerous && !this.host.desktop) {
      return fail(
        403,
        'dangerous_blocked',
        `${dangerous} is restricted to the Mother Claude desktop app.`,
      );
    }
    this.keepTeamVersion(team, this.templateOf(team), next);
    this.running.set(team.id, structuredClone(next));
    const view = this.update(team, (t) => {
      t.roles = next.roles.map((r) => {
        const was = t.roles.find((x) => x.id === r.id);
        const fresh = this.roleView(t.label, r, was?.state ?? 'notStarted');
        const view: RoleView = was
          ? {
              ...was,
              title: fresh.title,
              description: fresh.description,
              kind: r.kind,
              permissionMode: fresh.permissionMode,
              worktree: fresh.worktree,
              paths: fresh.paths,
              readOnly: fresh.readOnly,
              budgetUsd: fresh.budgetUsd,
              autostart: fresh.autostart,
              classes: fresh.classes,
              folder: r.folder,
            }
          : { ...fresh, kind: r.kind, folder: r.folder };
        if (!was?.sessionId || !['running', 'idle'].includes(view.state)) {
          view.model = r.model;
          view.effort = r.effort;
        }
        if (r.id in accounts) {
          const own = accounts[r.id];
          if (own && own !== t.account) view.account = own;
          else delete view.account;
        }
        // What is chosen for it now is for the work at hand too.
        const theirs = chosen[r.id];
        if (theirs) {
          view.model = theirs.model ?? view.model;
          view.effort = theirs.effort ?? view.effort;
          if (theirs.model || theirs.effort) view.chosen = theirs;
          else delete view.chosen;
        }
        return view;
      });
      t.integration = next.integration ?? {};
      t.idleStopMinutes = next.idleStopMinutes ?? 30;
      t.reviews = next.integration?.review ?? true;
      t.approvals = next.approvals ?? {};
    });
    return json(view, status);
  }

  /** `POST /teams/{id}/roles {role, account?, chosen?}`. */
  private addRole(team: TeamView, b: Body): Response {
    const role = b['role'] as RoleDef | undefined;
    if (!role || typeof role !== 'object' || typeof role.id !== 'string') {
      return fail(422, 'invalid_role', 'Give the role to add (role).');
    }
    const t = this.templateOf(team);
    if (t.roles.some((r) => r.id === role.id)) {
      return fail(409, 'role_exists', `The team has a role called "${role.id}" already.`);
    }
    const account = typeof b['account'] === 'string' ? b['account'] : null;
    const dangerous = DANGEROUS_MODES.includes(role.permissionMode ?? '')
      ? 'A team role that runs without permission prompts'
      : role.machine
        ? "Running a team's role on another computer"
        : null;
    const chosen = chosenNow(marksIn(b), undefined, role, ['model', 'effort']);
    const own = { accounts: { [role.id]: account }, chosen: { [role.id]: chosen } };
    return this.edited(team, { ...t, roles: [...t.roles, role] }, dangerous, own, 201);
  }

  /** `PATCH /teams/{id}/roles/{role} {role?, account?, chosen?}`: a merge
   * patch on the role. */
  private changeRole(team: TeamView, id: string, b: Body): Response {
    const t = this.templateOf(team);
    const current = t.roles.find((r) => r.id === id);
    if (!current) return fail(404, 'role_not_found', `No role "${id}" in this team.`);
    const patch = b['role'] ?? {};
    if (!patch || typeof patch !== 'object' || Array.isArray(patch)) {
      return fail(422, 'invalid_role', 'Give the fields to change as a JSON object (role).');
    }
    const changed = applyMergePatch(current, patch) as RoleDef;
    if (changed.id !== id) {
      return fail(
        422,
        'role_id_fixed',
        'A role keeps its id: add a role with the other one, and remove this one.',
      );
    }
    if (!!changed.lead !== !!current.lead) {
      return fail(422, 'lead_fixed', 'The lead stays the lead: a team has one, from its start.');
    }
    const accounts: Record<string, string | null> = {};
    if ('account' in b) accounts[id] = typeof b['account'] === 'string' ? b['account'] : null;
    const was = team.roles.find((r) => r.id === id);
    const moved =
      changed.folder !== current.folder ||
      !!changed.worktree !== !!current.worktree ||
      (changed.machine ?? '') !== (current.machine ?? '') ||
      (id in accounts && (accounts[id] || '') !== (was?.account ?? ''));
    const next = { ...t, roles: t.roles.map((r) => (r.id === id ? changed : r)) };
    if (moved) {
      const busy = this.roleBusy(team, next, id, false);
      if (busy) return busy;
    }
    const dangerous = DANGEROUS_MODES.includes(changed.permissionMode ?? '')
      ? 'A team role that runs without permission prompts'
      : changed.machine && changed.machine !== current.machine
        ? "Running a team's role on another computer"
        : null;
    const chosen = { [id]: chosenNow(marksIn(b), was?.chosen, changed, Object.keys(patch)) };
    return this.edited(team, next, dangerous, { accounts, chosen });
  }

  /** `DELETE /teams/{id}/roles/{role}`. */
  private removeRole(team: TeamView, id: string): Response {
    const t = this.templateOf(team);
    if (!t.roles.some((r) => r.id === id)) {
      return fail(404, 'role_not_found', `No role "${id}" in this team.`);
    }
    const next = { ...t, roles: t.roles.filter((r) => r.id !== id) };
    const busy = this.roleBusy(team, next, id, true);
    if (busy) return busy;
    return this.edited(team, next, null);
  }

  /** `PATCH /teams/{id}/settings`: a merge patch on the settings a running
   * team changes; a gate Mother Claude is to run anew is confirmed. */
  private changeSettings(team: TeamView, b: Body): Response {
    const patch: Body = {};
    for (const [k, v] of Object.entries(b)) {
      if (k === 'acceptCommand') continue;
      if (k === 'integration') {
        if (!v || typeof v !== 'object' || Array.isArray(v)) {
          return fail(
            422,
            'invalid_settings',
            'integration is a JSON object of the settings it changes.',
          );
        }
        const other = Object.keys(v).find(
          (x) => !(TEAM_INTEGRATION as readonly string[]).includes(x),
        );
        if (other) {
          return fail(
            422,
            'invalid_settings',
            `integration.${other} is not a setting a running team changes.`,
          );
        }
      } else if (!(TEAM_SETTINGS as readonly string[]).includes(k)) {
        return fail(422, 'invalid_settings', `${k} is not a setting a running team changes.`);
      }
      patch[k] = v;
    }
    const t = this.templateOf(team);
    const next = applyMergePatch(t, patch) as TeamTemplate;
    const before = runsGateUnasked(t) ? commandsSha(t) : null;
    const after = runsGateUnasked(next) ? commandsSha(next) : null;
    // Commands Mother Claude is to run anew, or ones whose confirmation is
    // gone (settings that change nothing else confirm them as they are).
    const confirmed = after !== null && this.gateSha.get(team.id) === after;
    if (after !== null && (after !== before || !confirmed)) {
      const unconfirmed = this.confirmGate(next, b, "Having Mother Claude run a team's gate");
      if (unconfirmed) return unconfirmed;
    }
    const was = this.gateSha.get(team.id);
    if (after !== null) this.gateSha.set(team.id, after);
    const res = this.edited(team, next, null);
    if (!res.ok) {
      if (was === undefined) this.gateSha.delete(team.id);
      else this.gateSha.set(team.id, was);
    }
    return res;
  }

  private stopIt(team: TeamView): TeamView {
    if (!team.stopped) this.noteTeam(team, 'stop');
    const view = this.update(team, (t) => {
      t.stopped = true;
      delete t.paused;
      for (const r of t.roles) {
        if (r.state !== 'notStarted') r.state = r.sessionId ? 'stopped' : 'notStarted';
        r.waitReasons = undefined;
        delete r.paused;
      }
    });
    this.linkedChanged(view);
    return view;
  }

  /** The roles of ours a pause would interrupt. */
  private working(team: TeamView): RoleView[] {
    return team.roles.filter((r) => r.state === 'running' && pausesHere(r));
  }

  /** What a pause shows of them first. */
  private pauseAsks(team: TeamView): object[] {
    return this.working(team).map((r, i) => ({
      role: r.id,
      title: r.title,
      preview: demoPreview(r, i),
    }));
  }

  /** `POST /teams/{id}/pause` (`pause::pause`): what works is shown first
   * (`409 confirm_pause`); confirmed, the roles that work finish their step
   * a few seconds later (at once with `now`), the others pause at once, a
   * session started elsewhere is told to stop. */
  private pauseTeam(team: TeamView, b: Body): Response {
    if (team.stopped) {
      return fail(409, 'team_stopped', 'The team is stopped: nothing of it runs to pause.');
    }
    const now = b['now'] === true;
    if (team.paused) {
      return json(now && team.paused.pausing?.length ? this.settlePause(team.id, true) : team);
    }
    const roles = this.pauseAsks(team);
    if (roles.length && b['confirmed'] !== true) {
      return failWith(
        409,
        'confirm_pause',
        "Work runs in the team's sessions: confirm to pause it.",
        { roles },
      );
    }
    return json(this.pauseIt(team, now, false));
  }

  private pauseIt(team: TeamView, now: boolean, whole: boolean): TeamView {
    const at = Date.now();
    // A role in a step finishes it; one that waits for an answer stops now.
    const steps = new Set(
      this.working(team)
        .filter((_, i) => i % 2 === 0)
        .map((r) => r.id),
    );
    const paused = this.update(team, (t) => {
      const pausing: string[] = [];
      for (const r of t.roles) {
        if (r.state === 'waiting') {
          // Nothing starts: nothing waits for room either.
          Object.assign(r, {
            state: r.sessionId ? 'stopped' : 'notStarted',
            waitReasons: undefined,
            waitingSince: undefined,
          });
        } else if (r.state === 'running' && steps.has(r.id) && !now) {
          r.paused = 'pausing';
          pausing.push(r.id);
        } else if (r.state === 'running' || r.state === 'idle') {
          r.paused = pausesHere(r) ? 'paused' : r.state === 'running' ? 'told' : undefined;
          if (pausesHere(r)) r.state = 'idle';
        }
      }
      t.paused = {
        since: at,
        by: this.host.desktop ? 'Desktop' : 'Phone',
        ...(now ? { now } : {}),
        ...(whole ? { whole } : {}),
        ...(pausing.length ? { pausing } : {}),
      };
    });
    if (paused.paused?.pausing?.length) {
      setTimeout(() => this.settlePause(team.id, false), 4000);
    }
    this.noteTeam(team, 'pause', now ? { now } : {});
    return paused;
  }

  /** The roles that finished their step are paused (`now`: cut off). */
  private settlePause(id: string, now: boolean): TeamView {
    const team = this.teams.get(id);
    if (!team?.paused?.pausing?.length) return team as TeamView;
    return this.update(team, (t) => {
      for (const r of t.roles) {
        if (r.paused === 'pausing') Object.assign(r, { paused: 'paused', state: 'idle' });
      }
      if (t.paused) {
        delete t.paused.pausing;
        if (now) t.paused.now = true;
      }
    });
  }

  /** `POST /teams/{id}/unpause` (`pause::go_on`). */
  private unpauseTeam(team: TeamView): Response {
    if (!team.paused) return fail(409, 'not_paused', "The team isn't paused.");
    return json(this.goOn(team));
  }

  private goOn(team: TeamView): TeamView {
    this.noteTeam(team, 'unpause');
    return this.update(team, (t) => {
      delete t.paused;
      for (const r of t.roles) {
        if (r.paused) {
          if (r.paused === 'pausing') r.state = 'running';
          delete r.paused;
        }
      }
    });
  }

  private roleAction(
    team: TeamView,
    id: string,
    action: string,
    method: string,
    b: Body,
  ): Response {
    const r = team.roles.find((x) => x.id === id);
    if (!r) return fail(404, 'role_not_found', `No role "${id}" in this team.`);
    if (team.stopped && action !== 'stop') {
      return fail(409, 'team_stopped', 'Resume the team first.');
    }
    if (team.paused && action !== 'stop') {
      return fail(409, 'team_paused', 'The team is paused: continue it first.');
    }
    if (action === 'start' && method === 'POST') {
      if (r.state === 'running' || r.state === 'idle') {
        return fail(409, 'role_not_started', `The ${r.title} role's session runs already.`);
      }
      const running = team.roles.filter(
        (x) => !x.lead && ['running', 'idle', 'starting'].includes(x.state),
      ).length;
      if (!r.lead && running >= 3) {
        const reasons = [`${running} role sessions run already (the limit is 3)`];
        this.update(team, (t) => {
          const v = t.roles.find((x) => x.id === id);
          if (v)
            Object.assign(v, { state: 'waiting', waitReasons: reasons, waitingSince: Date.now() });
        });
        return json({ state: 'waiting', reasons });
      }
      const sessionId = r.sessionId ?? crypto.randomUUID();
      const chosen = { [id]: r.chosen ?? {} };
      const quick = team.quick === true;
      const [runs] = modelsOf(this.templateOf(team), chosen, this.host.policy(), quick)[id].runs;
      this.noteTeam(team, 'role.start', {}, id);
      this.update(team, (t) => {
        const v = t.roles.find((x) => x.id === id);
        if (v)
          Object.assign(v, {
            state: 'idle',
            sessionId,
            waitReasons: undefined,
            startedAt: Date.now(),
            model: runs.model,
            effort: runs.effort,
          });
      });
      return json({ state: 'started', sessionId });
    }
    if (action === 'stop' && method === 'POST') {
      this.noteTeam(team, 'role.stop', {}, id);
      return json(
        this.update(team, (t) => {
          const v = t.roles.find((x) => x.id === id);
          if (v)
            Object.assign(v, {
              state: v.sessionId ? 'stopped' : 'notStarted',
              stoppedAt: Date.now(),
              waitReasons: undefined,
            });
        }),
      );
    }
    if (action === 'take' && method === 'POST') {
      const sid = typeof b['sessionId'] === 'string' ? b['sessionId'] : '';
      const s = this.host.sessions().find((x) => x.id === sid);
      if (!s || !s.live)
        return fail(409, 'session_not_live', 'Only a running session can take a role.');
      // One Mother Claude runs is restarted between turns as the role's
      // session; one started elsewhere goes on as it runs.
      if (s.owned && r.worktree) {
        return fail(
          409,
          'role_has_worktree',
          `The ${r.title} role works in a worktree of its own, which Claude Code makes when the role's session starts: a session that runs already cannot take it. Start the role instead.`,
        );
      }
      if (s.owned && s.status === 'working') {
        return fail(
          409,
          'turn_running',
          'Claude is working. Taking a role needs this session restarted, which would stop its turn: give it the role when the turn ends, or interrupt it first.',
        );
      }
      return json(
        this.update(team, (t) => {
          const v = t.roles.find((x) => x.id === id);
          if (v)
            Object.assign(v, {
              state: s.status === 'working' ? 'running' : 'idle',
              sessionId: sid,
              foreign: !s.owned,
              ...(s.owned ? { startedAt: Date.now() } : {}),
            });
        }),
      );
    }
    if (action === 'take' && method === 'DELETE') {
      if (!r.foreign)
        return fail(
          409,
          'not_foreign',
          "The role's session is one Mother Claude runs: stop it instead.",
        );
      return json(
        this.update(team, (t) => {
          const v = t.roles.find((x) => x.id === id);
          if (v) Object.assign(v, { state: 'stopped', foreign: false, sessionId: undefined });
        }),
      );
    }
    return fail(405, 'method_not_allowed', 'Not here.');
  }

  /** Change a team, recount its board, publish it. */
  private update(team: TeamView, f: (t: TeamView) => void): TeamView {
    const t: TeamView = structuredClone(team);
    f(t);
    this.recount(t);
    this.teams.set(t.id, t);
    this.stale.delete(t.id);
    this.host.broadcast({ t: 'teams', team: t });
    return t;
  }

  /** A frame of a team's board or thread: a change to its board sends the
   * team's view again too, once for the changes made meanwhile (the
   * server's `Teams::view_changed`). */
  private publish(frame: TeamsFrame): void {
    this.host.broadcast(frame);
    const id = frame.teamId;
    if (!id || !(frame.task || frame.goal) || this.stale.has(id)) return;
    this.stale.add(id);
    queueMicrotask(() => {
      if (!this.stale.delete(id)) return;
      const team = this.teams.get(id);
      if (team) this.update(team, () => undefined);
    });
  }

  private recount(t: TeamView): void {
    const tasks = this.tasks.get(t.id) ?? [];
    // A review is part of its task's review: out of the counts.
    const work = tasks.filter((x) => !isReview(x));
    t.counts = Object.fromEntries(
      TASK_STATUSES.map((s) => [s, work.filter((x) => x.status === s).length]),
    ) as Record<TaskStatus, number>;
    for (const r of t.roles) {
      r.queuedTasks = tasks.filter((x) => x.status === 'todo' && x.role === r.id).length;
      r.currentTask = tasks.find(
        (x) =>
          (x.status === 'claimed' || x.status === 'in_progress') &&
          x.claimedBy &&
          x.claimedBy === r.sessionId,
      )?.id;
    }
    const open = (this.requests.get(t.id) ?? []).filter((q) => !q.decided);
    t.roleRequests = open.length ? structuredClone(open) : undefined;
    this.links.view(t);
    const needs = this.needsOf(t);
    t.needs = needs.length ? needs : undefined;
    t.checkMachines = placesOf(t);
  }

  /** What a team waits for from the user, as the server's `needs::of` says
   * it (the budgets left out: the mock spends nothing). */
  private needsOf(t: TeamView): TeamNeed[] {
    if (t.stopped) return [];
    const now = Date.now();
    const out: TeamNeed[] = [];
    for (const g of this.goals.get(t.id) ?? []) {
      if (goalEnded(g)) continue;
      // What the leading lead answers is no need of yours.
      const theirs = this.links.asksLeader(t, g);
      if (g.status === 'planning' && g.askedAt && !theirs) {
        out.push({
          kind: 'plan',
          since: g.askedAt,
          title: g.title,
          detail: `The lead asks you to approve the plan of goal ${g.id}.`,
          goal: g.id,
        });
      }
      const asks = theirs ? [] : openQuestions(g);
      if (asks.length) {
        const more = asks.length > 1 ? ` (and ${asks.length - 1} more)` : '';
        out.push({
          kind: 'question',
          since: Math.min(...asks.map((q) => q.askedAt)),
          title: g.title,
          detail: `The lead asks you about goal ${g.id}: «${asks[0].text.split(/\s+/).join(' ')}»${more}.`,
          goal: g.id,
        });
      }
      if (g.review?.state === 'open' && g.review.at.reviewer === 'user') {
        out.push({
          kind: 'finalReview',
          since: g.review.openedAt,
          title: g.title,
          detail: `Goal ${g.id}'s whole change waits for your final verdict.`,
          goal: g.id,
        });
      }
    }
    out.push(...this.links.needs(t));
    const tasks = (this.tasks.get(t.id) ?? []).filter((k) => !taskEnded(k));
    for (const k of tasks) {
      const at = k.status === 'review' ? k.review : undefined;
      if (at?.reviewer === 'user' && !gatePending(k.gate)) {
        out.push({
          kind: 'review',
          since: k.updatedAt,
          title: k.title,
          detail: `Task ${k.id}'s work waits for your verdict at the ${at.stage} stage (round ${at.round}).`,
          task: k.id,
          role: k.role,
        });
      }
      if (setAside(k) && k.wait?.forUser) {
        out.push({
          kind: 'outside',
          since: k.updatedAt,
          title: k.title,
          detail: `The ${t.roles.find((r) => r.id === k.role)?.title ?? 'lead'} role asks you: «${k.wait.forUser}»`,
          task: k.id,
          role: k.role,
        });
      }
      if (k.wait?.kind === 'need' && k.wait.askUser) {
        const what =
          k.wait.need === 'access'
            ? 'access'
            : k.wait.need === 'context'
              ? 'context'
              : 'a decision';
        const q = k.blocked ? `: «${k.blocked}»` : '';
        out.push({
          kind: 'question',
          since: k.updatedAt,
          title: k.title,
          detail: `Task ${k.id} needs ${what} from you${q}.`,
          task: k.id,
          role: k.role,
        });
      }
    }
    for (const q of this.requests.get(t.id) ?? []) {
      if (q.decided) continue;
      out.push({
        kind: 'roleRequest',
        since: q.createdAt,
        title: q.role.title,
        detail: `The lead asks for a ${q.role.title} role (${q.role.id}): grant or decline it.`,
        role: q.role.id,
        request: q.id,
      });
    }
    for (const r of t.roles) {
      if (r.state === 'waiting' && r.waitingSince && now - r.waitingSince >= 10 * M) {
        const minutes = Math.floor((now - r.waitingSince) / M);
        out.push({
          kind: 'roleWaits',
          since: r.waitingSince,
          title: r.title,
          detail: `The ${r.title} role has waited to start for ${minutes} min: ${(r.waitReasons ?? []).join('; ')}.`,
          role: r.id,
        });
      } else if ((r.state === 'stopped' || r.state === 'notStarted') && r.lastError) {
        out.push({
          kind: 'roleFailed',
          title: r.title,
          detail: `The ${r.title} role could not start: ${r.lastError}`,
          role: r.id,
        });
      }
      const stall = this.stallOf(t, r, tasks, now);
      if (stall) out.push(stall);
    }
    const template = this.templateOf(t);
    const cmds = checkCommands(template.integration).map((c) => c.cmd);
    if (runsGateUnasked(template) && this.gateSha.get(t.id) !== commandsSha(template)) {
      out.push({
        kind: 'gate',
        title: cmds.join('\n'),
        detail:
          cmds.length === 1
            ? 'Mother Claude runs this command on each finished task, and it is not the one confirmed for the team: confirm it, or give the gate back to the lead.'
            : 'Mother Claude runs these commands on each finished task, and they are not the ones confirmed for the team: confirm them, or give the gate back to the lead.',
      });
    }
    // Checks that have waited ten minutes for their computer.
    const waiting = (g: GateRun | undefined, what: string, over: Partial<TeamNeed>) => {
      const s = gatePending(g) ? g?.steps?.find((x) => x.state === 'queued' && !!x.waits) : null;
      if (!s?.waits || now - s.waits.since < 10 * M) return;
      const min = Math.round((now - s.waits.since) / M);
      const why = s.waits.why.replace(/\.$/, '');
      out.push({
        kind: 'checkWaits',
        since: s.waits.since,
        title: '',
        detail: `${what} has waited ${min} min to be checked on ${s.machineName}: ${why}. It runs by itself once ${s.machineName} can; or go on without it.`,
        machine: s.machine,
        machineName: s.machineName,
        ...over,
      });
    };
    for (const k of tasks.filter((x) => !taskEnded(x))) {
      waiting(k.gate, `Task ${k.id}'s work`, { title: k.title, task: k.id, role: k.role });
    }
    for (const g of (this.goals.get(t.id) ?? []).filter((x) => x.status === 'active')) {
      waiting(g.review?.gate, `Goal ${g.id}'s whole change`, { title: g.title, goal: g.id });
    }
    const notRun = tasks
      .filter((k) => k.gate?.state === 'error')
      .sort((a, b) => (b.gate?.endedAt ?? 0) - (a.gate?.endedAt ?? 0))[0];
    if (notRun) {
      const why = notRun.gate?.note ? `: ${notRun.gate.note}` : '';
      out.push({
        kind: 'gate',
        since: notRun.gate?.endedAt,
        title: notRun.title,
        detail: `The gate could not run on task ${notRun.id}${why}.`,
        task: notRun.id,
        role: notRun.role,
      });
    }
    return needsInOrder(out);
  }

  /** Whether a role stalls its team, as the server's `needs::stall` says
   * it: silent 30 minutes in its turn, or quiet 20 with moves of its own
   * still waiting after their reminder (the mock knows the lead's: the
   * proposals it is to accept). */
  private stallOf(t: TeamView, r: RoleView, tasks: TeamTask[], now: number): TeamNeed | null {
    const span = (ms: number) => `${Math.round(ms / M)} min`;
    if (r.silentSince !== undefined && now - r.silentSince >= 30 * M) {
      return {
        kind: 'stalled',
        since: r.silentSince,
        title: r.title,
        detail: `The ${r.title} role's session has given no sign of life in its turn for ${span(now - r.silentSince)}: look at it, then interrupt or stop it if it is stuck.`,
        role: r.id,
        ...(r.currentTask !== undefined ? { task: r.currentTask } : {}),
      };
    }
    if (!r.lead || r.quietSince === undefined || now - r.quietSince < 20 * M) return null;
    const moves = tasks.filter((k) => k.wait?.kind === 'proposal');
    const first = moves[0];
    if (!first) return null;
    const more = moves.length > 1 ? ` (and ${moves.length - 1} more)` : '';
    const by = first.proposedBy ? `the ${first.proposedBy} role` : 'a role';
    return {
      kind: 'stalled',
      since: r.quietSince,
      title: r.title,
      detail: `The ${r.title} role has sat idle for ${span(now - r.quietSince)}, though Mother Claude reminded it of what waits for it: Accept task ${first.id} «${first.title}», which ${by} proposes, or decline it (task_update).${more}`,
      role: r.id,
      ...(first.goalId !== undefined ? { goal: first.goalId } : {}),
      task: first.id,
    };
  }

  /** `POST /teams/{id}/role-requests/{request} {allow, reason?}`: granted,
   * the role joins the team as any role added to it would. */
  private answerRequest(team: TeamView, rid: string, b: Body): Response {
    const list = this.requests.get(team.id) ?? [];
    const q = list.find((x) => String(x.id) === rid);
    if (!q) return fail(404, 'request_not_found', 'No such role request.');
    if (typeof b['allow'] !== 'boolean') {
      return fail(
        422,
        'invalid_decision',
        'Say whether the role joins the team (allow: true or false).',
      );
    }
    const reason = typeof b['reason'] === 'string' ? b['reason'].trim() : '';
    if (reason.length > 2000) {
      return fail(422, 'invalid_decision', 'A reason is at most 2000 characters.');
    }
    if (q.decided) {
      return fail(
        409,
        'request_decided',
        `The ${q.role.title} role was ${q.decided.allow ? 'granted' : 'declined'} already.`,
      );
    }
    const decided = {
      allow: b['allow'],
      by: this.host.desktop ? 'desktop' : 'Phone',
      at: Date.now(),
      ...(reason ? { reason } : {}),
    };
    const settle = () =>
      this.requests.set(
        team.id,
        list.map((x) => (x.id === q.id ? { ...x, decided } : x)),
      );
    if (!b['allow']) {
      settle();
      return json(this.update(team, () => undefined));
    }
    const t = this.templateOf(team);
    if (t.roles.some((r) => r.id === q.role.id)) {
      return fail(409, 'role_exists', `The team has a role called "${q.role.id}" already.`);
    }
    settle();
    const res = this.edited(team, { ...t, roles: [...t.roles, structuredClone(q.role)] }, null);
    // Refused: the request stays open.
    if (!res.ok) this.requests.set(team.id, list);
    return res;
  }

  // ───────────────────────────────────────────────────────────── the board

  /** `/teams/{id}/routines*` (`routines.rs`): the list, a new one, when it
   * would file next, a change, a removal, *File now*; a team with a role
   * without permission prompts keeps them to the desktop here. */
  private routine(team: TeamView, sub: string, method: string, b: Body): Response {
    const list = this.routines.get(team.id) ?? [];
    const zone = { offsetMinutes: -new Date().getTimezoneOffset() };
    const now = Date.now();
    const refused =
      method !== 'GET' &&
      sub !== 'preview' &&
      method !== 'DELETE' &&
      !this.host.desktop &&
      team.roles.some((r) => DANGEROUS_MODES.includes(r.permissionMode));
    if (refused) {
      return fail(
        403,
        'dangerous_blocked',
        'A routine for a team with a role that runs without permission prompts needs the desktop app or a device granted dangerous actions.',
      );
    }
    if (!sub && method === 'GET') return json({ routines: list, zone });
    if (sub === 'preview' && method === 'POST') {
      const repeat = normalizeRepeat(b['repeat']);
      const bad = repeatProblem(repeat, now);
      if (bad || !repeat) return fail(422, 'invalid_routine', bad ?? 'No such repeat.');
      return json({ next: nextTimes(repeat, now, 3), zone });
    }
    if (!sub && method === 'POST') {
      const repeat = normalizeRepeat(b['repeat']);
      const bad = repeatProblem(repeat, now);
      if (bad || !repeat) return fail(422, 'invalid_routine', bad ?? 'No such repeat.');
      const task = b['task'] as RoutineTask | undefined;
      const extra = notInRoutine(task);
      if (extra) return fail(422, 'invalid_routine', extra);
      const wrong = this.routineTaskProblem(team, task);
      if (wrong || !task) return fail(422, 'invalid_task', wrong ?? 'A task needs a title.');
      if (list.length >= ROUTINES_MAX) {
        return fail(
          422,
          'invalid_routine',
          `A team keeps ${ROUTINES_MAX} routines at most: remove one first.`,
        );
      }
      const r: Routine = {
        id: `rt_${fakeSha256(`${team.id}${now}${list.length}`).slice(0, 12)}`,
        repeat,
        task,
        skipIfOpen: b['skipIfOpen'] === true,
        enabled: b['enabled'] !== false,
        nextAt: nextTimes(repeat, now, 1)[0],
        runs: 0,
        createdAt: now,
        createdBy: this.host.desktop ? 'Desktop' : 'Phone',
      };
      this.setRoutines(team, [...list, r]);
      return json(r, 201);
    }
    const m = /^(rt_[0-9a-f]{12})(\/run|\/history)?$/.exec(sub);
    const found = m ? list.find((x) => x.id === m[1]) : undefined;
    if (!m || !found) return fail(404, 'routine_not_found', 'No such routine.');
    if (m[2] === '/history' && method === 'GET') return json(this.routineHistory(team, found));
    if (m[2] === '/run' && method === 'POST') {
      const task = this.fileRoutine(team, found, now);
      const runs = this.routineRuns.get(found.id) ?? (found.last ? [found.last] : []);
      this.routineRuns.set(found.id, [
        ...runs.slice(-19),
        { at: now, due: now, outcome: 'filed', task },
      ]);
      const r: Routine = {
        ...found,
        runs: found.runs + 1,
        lastTask: task,
        last: { at: now, due: now, outcome: 'filed', task },
        ...(found.repeat.kind === 'once' ? { nextAt: undefined } : {}),
      };
      this.setRoutines(
        team,
        list.map((x) => (x.id === r.id ? r : x)),
      );
      return json({ routine: r, task });
    }
    if (method === 'PATCH') {
      const r: Routine = structuredClone(found);
      let recount = false;
      if (b['repeat'] !== undefined) {
        const repeat = normalizeRepeat(b['repeat']);
        const bad = repeatProblem(repeat, now);
        if (bad || !repeat) return fail(422, 'invalid_routine', bad ?? 'No such repeat.');
        r.repeat = repeat;
        recount = true;
      }
      if (b['task'] !== undefined) {
        const task = b['task'] as RoutineTask;
        const extra = notInRoutine(task);
        if (extra) return fail(422, 'invalid_routine', extra);
        const wrong = this.routineTaskProblem(team, task);
        if (wrong) return fail(422, 'invalid_task', wrong);
        r.task = task;
      }
      if (typeof b['skipIfOpen'] === 'boolean') r.skipIfOpen = b['skipIfOpen'];
      if (typeof b['enabled'] === 'boolean') {
        recount ||= b['enabled'] && !r.enabled;
        r.enabled = b['enabled'];
      }
      if (recount) {
        r.nextAt =
          r.repeat.kind === 'once'
            ? r.repeat.at >= now - M
              ? r.repeat.at
              : undefined
            : nextTimes(r.repeat, now, 1)[0];
      }
      this.setRoutines(
        team,
        list.map((x) => (x.id === r.id ? r : x)),
      );
      return json(r);
    }
    if (method === 'DELETE') {
      const left = list.filter((x) => x.id !== found.id);
      this.setRoutines(team, left);
      return json({ routines: left });
    }
    return fail(405, 'method_not_allowed', 'Not here.');
  }

  /** What is wrong with a routine's task, as the board would say. */
  private routineTaskProblem(team: TeamView, t: RoutineTask | undefined): string | null {
    if (!t || typeof t.title !== 'string' || !t.title.trim()) return 'A task needs a title.';
    if (t.role && t.kind) return 'A task is for a role or for a kind, not both.';
    if (t.role && !team.roles.some((r) => r.id === t.role)) {
      return `No role "${t.role}" in this team.`;
    }
    if (t.kind && !team.roles.some((r) => r.kind === t.kind)) {
      return `No role of the kind "${t.kind}" in this team.`;
    }
    return null;
  }

  /** `GET …/routines/{rid}/history`: its last runs, newest first, each
   * filed one with its task as the board has it and what it cost. */
  private routineHistory(team: TeamView, r: Routine): unknown {
    const runs = this.routineRuns.get(r.id) ?? (r.last ? [r.last] : []);
    const tasks = this.tasks.get(team.id) ?? [];
    let total = 0;
    let filed = 0;
    const shown = [...runs].reverse().map((run) => {
      const t = run.outcome === 'filed' ? tasks.find((x) => x.id === run.task) : undefined;
      if (!t) return run;
      const ended = ['done', 'failed', 'cancelled'].includes(t.status);
      const cost = 0.4 + ((t.id * 37) % 23) / 10;
      if (ended) {
        total += cost;
        filed += 1;
      }
      return {
        ...run,
        title: t.title,
        status: t.status,
        ...(ended
          ? { cost: { tasks: 1, completed: t.status === 'done' ? 1 : 0, costUsd: cost } }
          : {}),
      };
    });
    return {
      runs: shown,
      total: { tasks: filed, costUsd: Math.round(total * 1e6) / 1e6 },
      pending: 0,
    };
  }

  /** A team's routines, kept and carried by its view. */
  private setRoutines(team: TeamView, list: Routine[]): void {
    this.routines.set(team.id, list);
    this.update(team, (t) => (t.routines = this.routineViewsOf(t.id)));
  }

  /** What a team's view carries of its routines. */
  private routineViewsOf(id: string): RoutineView[] | undefined {
    const list = this.routines.get(id) ?? [];
    if (!list.length) return undefined;
    return list.map((r) => ({
      id: r.id,
      title: r.task.title,
      ...(r.task.role ? { role: r.task.role } : {}),
      ...(r.task.kind ? { kind: r.task.kind } : {}),
      repeat: r.repeat,
      ...(r.skipIfOpen ? { skipIfOpen: true } : {}),
      enabled: r.enabled,
      ...(r.nextAt !== undefined ? { nextAt: r.nextAt } : {}),
      ...(r.last ? { last: r.last } : {}),
      runs: r.runs,
    }));
  }

  /** A routine's task on the board, Mother Claude's: its id. */
  private fileRoutine(team: TeamView, r: Routine, now: number): number {
    const id = this.nextTask.get(team.id) ?? 1;
    this.nextTask.set(team.id, id + 1);
    const t = r.task;
    const task: TeamTask = {
      id,
      title: t.title,
      goal: t.goal ?? '',
      acceptance: t.acceptance ?? [],
      role: t.role,
      ...(t.kind ? { kind: t.kind } : {}),
      class: t.class,
      priority: t.priority ?? 2,
      status: 'todo',
      files: t.files ?? [],
      constraints: t.constraints ?? [],
      escalations: 0,
      createdAt: now,
      updatedAt: now,
      createdBy: 'Mother Claude',
      history: [{ at: now, by: 'Mother Claude', action: 'created', detail: 'by a routine' }],
    };
    this.setWait(team, task, now);
    this.tasks.set(team.id, [task, ...(this.tasks.get(team.id) ?? [])]);
    this.publish({ t: 'teams', teamId: team.id, task });
    return id;
  }

  private createTask(team: TeamView, b: Body): Response {
    const title = typeof b['title'] === 'string' ? b['title'].trim() : '';
    if (!title) return fail(422, 'invalid_task', 'A task needs a title.');
    const role = typeof b['role'] === 'string' && b['role'] ? b['role'] : undefined;
    const kind = typeof b['kind'] === 'string' && b['kind'] ? b['kind'] : undefined;
    if (role && !team.roles.some((r) => r.id === role)) {
      return fail(422, 'invalid_task', `No role "${role}" in this team.`);
    }
    if (role && kind) {
      return fail(422, 'invalid_task', 'A task is for a role or for a kind, not both.');
    }
    if (kind && !team.roles.some((r) => r.kind === kind)) {
      return fail(422, 'invalid_task', `No role of the kind "${kind}" in this team.`);
    }
    const named = typeof b['team'] === 'string' ? b['team'] : '';
    const led = (team.leads ?? []).find((l) => l.label === named || l.team === named);
    if (named && !led) {
      return fail(422, 'invalid_task', `No team "${named}" works for this one.`);
    }
    const goalId = typeof b['goalId'] === 'number' && b['goalId'] > 0 ? b['goalId'] : undefined;
    const deps = Array.isArray(b['dependsOn']) ? (b['dependsOn'] as number[]) : [];
    const problem = this.goalProblem(team, goalId) ?? this.depsProblem(team, deps);
    if (problem) return fail(422, 'invalid_task', problem);
    const deliverables = deliverablesProblem(
      Array.isArray(b['deliverables']) ? (b['deliverables'] as string[]) : [],
    );
    if (typeof deliverables === 'string') return fail(422, 'invalid_task', deliverables);
    const now = Date.now();
    const id = this.nextTask.get(team.id) ?? 1;
    this.nextTask.set(team.id, id + 1);
    const task: TeamTask = {
      id,
      title,
      goal: typeof b['goal'] === 'string' ? b['goal'] : '',
      acceptance: (b['acceptance'] as string[] | undefined) ?? [],
      role,
      ...(kind ? { kind } : {}),
      ...(led ? { team: { id: led.team, label: led.label } } : {}),
      ...(goalId !== undefined ? { goalId } : {}),
      ...(deps.length ? { dependsOn: [...deps] } : {}),
      class: typeof b['class'] === 'string' ? b['class'] : undefined,
      priority: typeof b['priority'] === 'number' ? b['priority'] : 2,
      status: 'todo',
      files: (b['files'] as string[] | undefined) ?? [],
      ...(deliverables.length ? { deliverables } : {}),
      constraints: (b['constraints'] as string[] | undefined) ?? [],
      escalations: 0,
      createdAt: now,
      updatedAt: now,
      createdBy: this.host.desktop ? 'user (desktop)' : 'user (phone)',
      history: [
        {
          at: now,
          by: 'user',
          action: 'created',
          detail: role ? `for ${role}` : kind ? `for any ${kind}` : undefined,
        },
      ],
    };
    this.setWait(team, task, now);
    this.tasks.set(team.id, [task, ...(this.tasks.get(team.id) ?? [])]);
    this.publish({ t: 'teams', teamId: team.id, task });
    this.update(team, () => undefined);
    return json(task, 201);
  }

  private patchTask(team: TeamView, task: TeamTask, p: TaskPatch): Response {
    const now = Date.now();
    const next: TeamTask = structuredClone(task);
    const by = this.by();
    const log = (action: string, detail?: string) =>
      (next.history = [...(next.history ?? []), { at: now, by, action, detail }]);
    const held = () => next.status === 'claimed' || next.status === 'in_progress';
    // Everything that may refuse the change is asked before anything changes.
    if (p.status && !(TASK_STATUSES as readonly string[]).includes(p.status)) {
      return fail(422, 'invalid_task', `"${p.status}" is not a status.`);
    }
    if (p.priority !== undefined && (p.priority < 0 || p.priority > 3)) {
      return fail(422, 'invalid_task', 'Priority is 0 to 3.');
    }
    if (p.kind && !team.roles.some((r) => r.kind === p.kind)) {
      return fail(422, 'invalid_task', `No role of the kind "${p.kind}" in this team.`);
    }
    const goalId = p.goalId === 0 ? undefined : p.goalId;
    const problem =
      (p.goalId !== undefined ? this.goalProblem(team, goalId) : undefined) ??
      (p.dependsOn ? this.depsProblem(team, p.dependsOn, next.id) : undefined) ??
      (p.ruling && !fullRuling(p.ruling)
        ? 'A ruling says what was decided (decided), why (why) and what it costs if it is wrong (costIfWrong).'
        : undefined);
    if (problem) return fail(422, 'invalid_task', problem);
    if (p.blocked === '' && waitsForBoard(next)) {
      return fail(409, 'task_conflict', stillWaits(next.id, next.wait as TaskWait));
    }
    const deliverables = p.deliverables ? deliverablesProblem(p.deliverables) : undefined;
    if (typeof deliverables === 'string') return fail(422, 'invalid_task', deliverables);
    // The status it has already is no change (the server's `filter`).
    if (
      p.status === 'cancelled' &&
      p.status !== next.status &&
      ['done', 'failed'].includes(next.status)
    ) {
      return fail(
        409,
        'task_conflict',
        `Task ${next.id} cannot go from ${next.status} to cancelled.`,
      );
    }
    if (p.priority !== undefined) {
      log('priority', `P${next.priority} → P${p.priority}`);
      next.priority = p.priority;
    }
    if (p.role && p.role !== next.role) {
      next.role = p.role;
      // A role of another kind takes the kind's task for itself alone.
      if (next.kind && team.roles.find((r) => r.id === p.role)?.kind !== next.kind) {
        next.kind = undefined;
      }
      if (held()) {
        next.status = 'todo';
        next.claimedBy = undefined;
      }
      log('role', p.role);
    }
    if (p.kind) {
      // Back to the kind: whoever held it lets go.
      next.kind = p.kind;
      next.role = undefined;
      if (held()) {
        next.status = 'todo';
        next.claimedBy = undefined;
      }
      log('kind', p.kind);
    }
    if (p.goalId !== undefined && goalId !== next.goalId) {
      next.goalId = goalId;
      log('goal', goalId === undefined ? 'none' : `goal ${goalId}`);
    }
    if (Array.isArray(deliverables)) {
      next.deliverables = deliverables.length ? deliverables : undefined;
      log('edited', 'deliverables');
    }
    if (p.dependsOn) {
      next.dependsOn = p.dependsOn.length ? [...p.dependsOn] : undefined;
      log('depends on', p.dependsOn.length ? p.dependsOn.join(', ') : 'nothing');
    }
    if (p.later !== undefined) {
      if (next.wait?.kind !== 'later') {
        return fail(409, 'task_conflict', `Task ${next.id} is not set aside.`);
      }
      const { until, note, forUser } = next.wait;
      next.look = { until: until ?? 0, note: note ?? '', by, userDid: forUser };
      next.wait = undefined;
      next.blocked = undefined;
      log('looks again');
    }
    if (p.blocked !== undefined) {
      const was = next.wait?.kind;
      if (p.blocked) {
        next.blocked = p.blocked;
        log('blocked', p.blocked);
      } else if (was === 'proposal') {
        next.wait = undefined;
        next.blocked = undefined;
        log('accepted');
      } else {
        if (was === 'need') next.wait = undefined;
        next.blocked = undefined;
        log('unblocked');
      }
    }
    if (p.note) next.progress = [...(next.progress ?? []), { at: now, by, text: p.note }];
    if (p.status && p.status !== next.status) {
      if (next.wait?.kind === 'proposal' && ['failed', 'cancelled'].includes(p.status)) {
        next.wait = undefined;
        next.blocked = undefined;
        log('declined');
      }
      log('status', `${next.status} → ${p.status}`);
      next.status = p.status;
      if (p.status === 'todo') {
        next.claimedBy = undefined;
        next.endedAt = undefined;
        if (p.escalate) next.escalations += 1;
      } else if (['done', 'failed', 'cancelled'].includes(p.status)) {
        next.endedAt = now;
        next.claimedBy = undefined;
      }
    }
    if (p.merged && next.merge?.state === 'waiting') {
      next.merge = { state: 'said', commit: next.merge.commit, at: now };
      log('merged', 'said so');
    }
    if (p.ruling)
      this.rule(team, p.ruling, now, (line) => log('ruling', line), next.id, next.goalId);
    next.updatedAt = now;
    this.keepMerge(next, now);
    this.setWait(team, next, now);
    this.tasks.set(
      team.id,
      (this.tasks.get(team.id) ?? []).map((t) => (t.id === next.id ? next : t)),
    );
    this.publish({ t: 'teams', teamId: team.id, task: next });
    // A task done, ended or opened again may let others start, or stop them.
    this.settle(team, now);
    this.update(team, () => undefined);
    return json(next);
  }

  // ───────────────────────────────────────────────────────────── goals

  /** Who a change of the dashboard's is by, as the board writes it. */
  // ─────────────────────────────────────────── reviews, diffs, the gate

  /** `GET /teams/{id}/tasks/{task}/diff?file=&from=&max=`, as the server
   * reads it: the demo's work for a task with recorded work, the files its
   * role named otherwise. */
  private diff(task: TeamTask, q?: URLSearchParams): Response {
    const w = task.work;
    if (!w?.base) {
      if (task.result) {
        return json({
          task: task.id,
          title: task.title,
          status: task.status,
          git: false,
          changedFiles: task.result.changedFiles ?? [],
          notes: [
            'Its folder is not a git repository: these are the files its role said it changed.',
          ],
        });
      }
      return fail(
        409,
        'diff_not_recorded',
        `Task ${task.id} has not been handed out yet: it has no work to read.`,
      );
    }
    const since = q?.get('from') === 'lastReview';
    const last = task.verdicts?.[task.verdicts.length - 1];
    if (since && !last?.head) {
      return fail(
        409,
        'diff_not_recorded',
        `Task ${task.id} has no verdict yet: its diff starts where its work started (from: base).`,
      );
    }
    const file = q?.get('file') ?? undefined;
    const max = Number(q?.get('max') ?? NaN);
    // Its own work changed these; since the last verdict, only the first.
    const all = w.head === w.base ? [] : Object.values(PATCHES);
    const files = since ? all.slice(0, 1) : all;
    const out: WorkDiff = {
      task: task.id,
      title: task.title,
      status: task.status,
      git: true,
      base: since ? last?.head : w.base,
      head: w.head ?? HEAD,
      commits: since ? 1 : files.length ? 3 : 0,
      linear: true,
      files: files.map((f) => ({
        ...f,
        patch: max === 0 || (file !== undefined && f.path !== file) ? undefined : f.patch,
      })),
      filesTotal: files.length,
      added: files.reduce((n, f) => n + (f.added ?? 0), 0),
      removed: files.reduce((n, f) => n + (f.removed ?? 0), 0),
      budget: max === 0 ? 0 : 60_000,
    };
    if (since) {
      out.from = 'lastReview';
      out.notes = [
        `This runs from where task ${task.id}'s work was at its last verdict (stage ${last?.stage}, round ${last?.round}): what changed since.`,
      ];
    }
    if (file !== undefined && !files.some((f) => f.path === file)) out.notChanged = [file];
    return json(out);
  }

  /** `GET /teams/{id}/tasks/{task}/gate?check=`: its last run and its whole
   * log, or a check's on another computer. */
  private gateView(task: TeamTask, q?: URLSearchParams | null): Response {
    const g = task.gate;
    if (!g) return fail(404, 'gate_not_run', `Task ${task.id}'s gate never ran.`);
    const there = logThere(g, q);
    if (there) return json({ gate: g, log: there });
    const text = `> storefront@1.4.0 test\n> vitest run\n\n RUN  v3.2.4 /Users/marcus/dev/storefront\n\n${g.tail ?? ''}\n`;
    return json({
      gate: g,
      log: { from: 0, to: text.length, size: text.length, text, more: false },
    });
  }

  /** `GET /teams/{id}/goals/{goal}/gate?check=`: the last run of the checks
   * on its whole change, and its log. */
  private goalGateView(goal: TeamGoal, q?: URLSearchParams | null): Response {
    const g = goal.review?.gate;
    if (!g) return fail(404, 'gate_not_run', `No checks ran on goal ${goal.id}'s whole change.`);
    const there = logThere(g, q);
    if (there) return json({ gate: g, log: there });
    const text = `── whole: ${g.cmd} ──\n> storefront@1.4.0 build\n> vite build\n\n${g.tail ?? ''}\n`;
    return json({
      gate: g,
      log: { from: 0, to: text.length, size: text.length, text, more: false },
    });
  }

  /** `POST /teams/{id}/tasks/{task}/gate/skip {machine}`: its checks go on
   * without a computer that keeps them waiting. */
  private gateSkip(team: TeamView, task: TeamTask, b: Body): Response {
    const next = withoutComputer(task.gate, str(b['machine']), this.by());
    if (typeof next === 'string') return fail(409, 'gate_not_waiting', next);
    return json(this.withTask(team, task.id, (t) => (t.gate = next)));
  }

  /** `POST /teams/{id}/goals/{goal}/gate/skip {machine}`: the same for the
   * checks on its whole change; the goal says so for good. */
  private goalGateSkip(team: TeamView, goal: TeamGoal, b: Body): Response {
    const gate = withoutComputer(goal.review?.gate, str(b['machine']), this.by());
    if (typeof gate === 'string') return fail(409, 'gate_not_waiting', gate);
    const now = Date.now();
    const next: TeamGoal = {
      ...goal,
      updatedAt: now,
      review: { ...goal.review!, gate },
    };
    this.goals.set(
      team.id,
      (this.goals.get(team.id) ?? []).map((x) => (x.id === goal.id ? next : x)),
    );
    this.publish({ t: 'teams', teamId: team.id, goal: next });
    return json(this.shownGoal(team, next));
  }

  /** `DELETE /teams/{id}/goals/{goal}/gate`: its run stops, and its final
   * review goes on without it. */
  private goalGateCancel(team: TeamView, goal: TeamGoal): Response {
    const g = goal.review?.gate;
    if (!g || !gatePending(g)) {
      return fail(409, 'gate_not_running', `No checks run on goal ${goal.id}'s whole change.`);
    }
    const now = Date.now();
    const next: TeamGoal = {
      ...goal,
      updatedAt: now,
      review: {
        ...goal.review!,
        gate: { ...g, state: 'cancelled', endedAt: now, note: `cancelled by ${this.by()}` },
      },
    };
    this.goals.set(
      team.id,
      (this.goals.get(team.id) ?? []).map((x) => (x.id === goal.id ? next : x)),
    );
    return json(this.shownGoal(team, next));
  }

  /** `POST /teams/{id}/tasks/{task}/gate`: it runs again, and passes a
   * moment later. */
  private gateAgain(team: TeamView, task: TeamTask): Response {
    if (team.integration.gateRunner !== 'auto') {
      return fail(
        409,
        'gate_not_ours',
        "Mother Claude does not run this team's gate: the lead runs it.",
      );
    }
    if (task.status !== 'review' || gatePending(task.gate)) {
      return fail(
        409,
        'gate_not_now',
        `Task ${task.id}'s gate runs again only while it waits in review, and not while it runs.`,
      );
    }
    if (!this.host.desktop) {
      return fail(
        403,
        'dangerous_blocked',
        "Running a team's gate needs the dangerous right: this device has not been given it.",
      );
    }
    const now = Date.now();
    const run = (task.gate?.run ?? 0) + 1;
    const next = this.withTask(team, task.id, (t) => {
      t.gate = {
        run,
        state: 'running',
        cmd: team.integration.gate ?? 'npm test',
        queuedAt: now,
        startedAt: now,
        commit: t.work?.head,
      };
      t.history = [
        ...(t.history ?? []),
        { at: now, by: this.by(), action: 'gate', detail: `run ${run} queued` },
      ];
    });
    setTimeout(() => {
      this.withTask(team, task.id, (t) => {
        if (t.gate?.run !== run || t.gate.state !== 'running') return;
        t.gate = { ...t.gate, state: 'passed', endedAt: Date.now(), exit: 0, tail: GATE_TAIL };
        if (t.status !== 'review') return;
        // As the server: the pass is verified evidence (five kept).
        const pass = { cmd: t.gate.cmd, exit: 0, tail: GATE_TAIL, verified: true };
        t.result = {
          ...(t.result ?? { summary: '' }),
          gatePassed: true,
          evidence: [...(t.result?.evidence ?? []), pass].slice(-5),
        };
      });
    }, 2500);
    return json(next, 202);
  }

  /** `DELETE /teams/{id}/tasks/{task}/gate`: it stops; its review goes on. */
  private gateCancel(team: TeamView, task: TeamTask): Response {
    if (!gatePending(task.gate)) {
      return fail(409, 'gate_not_running', `Task ${task.id}'s gate does not run, nor wait to.`);
    }
    const by = this.by();
    return json(
      this.withTask(team, task.id, (t) => {
        if (t.gate)
          t.gate = {
            ...t.gate,
            state: 'cancelled',
            endedAt: Date.now(),
            note: `cancelled by ${by}`,
          };
      }),
    );
  }

  /** `POST /teams/{id}/tasks/{task}/review`: your verdict at a stage that
   * is yours or the lead's (or without stages), as `Board::review` takes it. */
  private review(team: TeamView, task: TeamTask, b: Body): Response {
    if (task.reviewOfGoal !== undefined) {
      return fail(
        409,
        'task_conflict',
        `Task ${task.id} is goal ${task.reviewOfGoal}'s final review: give the verdict on the goal.`,
      );
    }
    const wid = task.reviewOf ?? task.id;
    const work = (this.tasks.get(team.id) ?? []).find((t) => t.id === wid);
    if (!work) return fail(404, 'task_not_found', `No task ${wid} on this board.`);
    if (work.status !== 'review') {
      return fail(
        409,
        'task_conflict',
        `Task ${wid} is ${work.status}: it does not wait for a review.`,
      );
    }
    if (gatePending(work.gate)) {
      return fail(409, 'task_conflict', `Task ${wid}'s gate runs: its verdict waits for it.`);
    }
    const s = work.review;
    if (s && (s.reviewer === 'role' || s.reviewer === 'kind')) {
      return fail(
        403,
        'task_denied',
        `Task ${wid} is at review stage ${s.stage} with the ${s.by} role (review task ${s.child}): its verdict decides. You can send the task back (status todo), accept it outright (status done) or cancel it.`,
      );
    }
    const draft = b as unknown as VerdictDraft;
    const named = typeof draft.head === 'string' ? draft.head.trim().toLowerCase() : '';
    const workHead = work.work?.head;
    if (named && workHead && !workHead.startsWith(named)) {
      return fail(
        409,
        'work_moved',
        `Task ${wid}'s work moved on since it was read: the verdict names ${named.slice(0, 12)}, and its work is at ${workHead.slice(0, 12)} now. Look at it again, then give your verdict.`,
      );
    }
    if (draft.verdict !== 'approve' && draft.verdict !== 'changes') {
      return fail(
        422,
        'invalid_task',
        `"${String(draft.verdict)}" is not a verdict: approve or changes.`,
      );
    }
    const problem = verdictProblem(draft);
    if (problem) return fail(422, 'invalid_task', problem);
    const now = Date.now();
    const by = this.by();
    const stages = this.stagesFor(team, work);
    const at = s ? stages.findIndex((x) => x.id === s.stage) : -1;
    const next = s && at >= 0 ? stages[at + 1] : undefined;
    let opened: TeamTask | undefined;
    const out = this.withTask(team, wid, (t) => {
      t.verdicts = [
        ...(t.verdicts ?? []),
        {
          at: now,
          by,
          ...(s ? { stage: s.stage, round: s.round } : {}),
          verdict: draft.verdict,
          spec: draft.spec ?? 'ok',
          ...(draft.summary ? { summary: draft.summary } : {}),
          ...(draft.findings?.length ? { findings: draft.findings } : {}),
          ...(draft.cannotVerify?.length ? { cannotVerify: draft.cannotVerify } : {}),
          ...(t.work?.head ? { head: t.work.head } : {}),
        },
      ].slice(-8);
      t.history = [...(t.history ?? []), { at: now, by, action: 'verdict', detail: draft.verdict }];
      if (draft.verdict === 'approve' && next && s) {
        const reviewer: ReviewState['reviewer'] =
          next.by === 'lead'
            ? 'lead'
            : next.by === 'user'
              ? 'user'
              : team.roles.some((r) => r.id === next.by)
                ? 'role'
                : 'kind';
        t.review = {
          stage: next.id,
          reviewer,
          ...(reviewer === 'role' || reviewer === 'kind' ? { by: next.by } : {}),
          round: s.round,
        };
        if (reviewer === 'role' || reviewer === 'kind') {
          opened = this.openReview(team, t, now);
          t.review.child = opened.id;
        }
      } else if (draft.verdict === 'approve') {
        t.status = 'done';
        t.endedAt = now;
        if (t.review) t.review = { ...t.review, child: undefined };
      } else {
        t.status = 'todo';
        t.claimedBy = undefined;
        t.endedAt = undefined;
        if (t.review) t.review = { ...t.review, child: undefined };
      }
    });
    if (opened) this.publish({ t: 'teams', teamId: team.id, task: opened });
    if (draft.ruling) this.rule(team, draft.ruling, now, () => undefined, wid, work.goalId);
    this.settle(team, now);
    this.update(team, () => undefined);
    return json((this.tasks.get(team.id) ?? []).find((t) => t.id === out.id) ?? out);
  }

  /** The stages of its template that review `task` (its class's). */
  private stagesFor(team: TeamView, task: TeamTask) {
    const template = [...builtins(), ...this.user.values()].find((t) => t.id === team.templateId);
    const cls = task.class || 'other';
    return (template?.review?.stages ?? []).filter(
      (s) => !s.finalOnly && (!s.classes?.length || s.classes.includes(cls)),
    );
  }

  /** The stages of goal `goal`'s final review, in order
   * (`Board::final_stages`): its template's, each on the whole change, one
   * for it alone that names classes only for a goal with such work done —
   * else the lead's, when the team reviews — then yours last, when the team
   * asks you (`approvals.finish`). */
  private finalStages(team: TeamView, goal: number): { id: string; by: string }[] {
    const template = [...builtins(), ...this.user.values()].find((t) => t.id === team.templateId);
    const yours = team.approvals?.finish === 'user';
    const work = (this.tasks.get(team.id) ?? []).filter(
      (t) => t.goalId === goal && t.status === 'done' && !t.reviewOf && !t.reviewOfGoal,
    );
    const takes = (s: ReviewStage) =>
      !s.finalOnly ||
      !s.classes?.length ||
      work.some((t) => !t.class || (s.classes ?? []).includes(t.class));
    const out = (template?.review?.stages ?? [])
      .filter((s) => !(yours && s.by.trim() === 'user') && takes(s))
      .map((s) => ({ id: s.id, by: s.by }));
    if (!out.length && team.reviews) out.push({ id: 'lead', by: 'lead' });
    if (yours) {
      let id = 'user';
      for (let n = 2; out.some((s) => s.id === id); n++) id = `user-${n}`;
      out.push({ id, by: 'user' });
    }
    return out;
  }

  /** `GET /teams/{id}/goals/{goal}/diff`: its whole change, from where its
   * plan was approved to the tip of the team's branch — once it is done, to
   * where its work ended when it closed (`work::goal_diff`). */
  private goalDiff(team: TeamView, goal: TeamGoal, q?: URLSearchParams): Response {
    if (q?.get('from') === 'lastReview') {
      return fail(
        422,
        'invalid_diff',
        "from=lastReview is a task's: a goal's diff starts where its plan was approved.",
      );
    }
    if (!goal.base) {
      return fail(
        409,
        'diff_not_recorded',
        `Mother Claude has no record of where goal ${goal.id}'s work started: it records where the team's branch is when a goal's plan is approved, and this one's ${goal.status === 'planning' ? 'is not approved yet' : 'was approved before it kept one'}.`,
      );
    }
    const file = q?.get('file') ?? undefined;
    const max = Number(q?.get('max') ?? NaN);
    // Goal 1's change is its login work, goal 3's and 4's their own; a goal
    // approved here has changed nothing yet.
    const files = Object.values(
      goal.id === 1 ? PATCHES : goal.id === 3 || goal.id === 4 ? SIGN_OUT : {},
    );
    const closed = goal.status === 'done' ? goal.finish?.commit : undefined;
    const head = this.goalTip(goal);
    const branch = team.integration.branch?.trim();
    const out: WorkDiff = {
      goal: goal.id,
      title: goal.title,
      status: goal.status,
      git: true,
      base: goal.base,
      head,
      commits: files.length ? files.length + 2 : 0,
      linear: true,
      files: files.map((f) => ({
        ...f,
        patch: max === 0 || (file !== undefined && f.path !== file) ? undefined : f.patch,
      })),
      filesTotal: files.length,
      added: files.reduce((n, f) => n + (f.added ?? 0), 0),
      removed: files.reduce((n, f) => n + (f.removed ?? 0), 0),
      budget: max === 0 ? 0 : 60_000,
      ...(branch ? { branch } : {}),
      ...(closed
        ? {
            notes: [
              `Goal ${goal.id} is done: its change ends where its work ended when it closed (${closed.slice(0, 12)}), whatever the team's branch holds since.`,
            ],
          }
        : {}),
    };
    if (file !== undefined && !files.some((f) => f.path === file)) out.notChanged = [file];
    return json(out);
  }

  /** Where the team's branch is for a goal's change, as the demo has it:
   * goal 1's login work, goal 3's and 4's their own, else where it began. */
  private goalTip(goal: TeamGoal): string | undefined {
    const closed = goal.status === 'done' ? goal.finish?.commit : undefined;
    return (
      closed ??
      (goal.id === 1 ? HEAD : goal.id === 3 ? GOAL3_HEAD : goal.id === 4 ? GOAL4_HEAD : goal.base)
    );
  }

  /** A planning goal's plan revision, as `Board::plan_rev` makes it from
   * its brief, its plan file and its tasks' packets. */
  private planRevOf(team: TeamView, g: TeamGoal): string {
    const packets = (this.tasks.get(team.id) ?? [])
      .filter((t) => t.goalId === g.id && !isReview(t) && t.status !== 'cancelled')
      .map((t) => [
        t.id,
        t.title,
        t.goal,
        t.role,
        t.kind,
        t.class,
        t.priority,
        t.acceptance,
        t.files,
        t.constraints,
        t.dependsOn,
      ]);
    return fakeSha256(JSON.stringify([g.brief ?? '', g.planRef ?? '', packets])).slice(0, 16);
  }

  /** A goal as the screens are given it (`Board::shown_goal`): with its
   * plan's revision while it plans. */
  private shownGoal(team: TeamView, g: TeamGoal): TeamGoal {
    return g.status === 'planning' ? { ...g, planRev: this.planRevOf(team, g) } : g;
  }

  /** `POST /teams/{id}/goals/{goal}/review`: your verdict on a goal's whole
   * change, as `Board::review_goal` takes the user's — at whichever stage
   * it waits, in place of who gives it there, and once it asked for
   * changes only an approval of the change as it is. */
  private reviewGoal(team: TeamView, goal: TeamGoal, b: Body): Response {
    const g = goal.id;
    if (goal.status !== 'active') {
      return fail(
        409,
        'goal_conflict',
        `Goal ${g} is ${goal.status}: it has no final review to give a verdict in.`,
      );
    }
    const review = goal.review;
    if (!review) {
      return fail(
        409,
        'goal_conflict',
        `Goal ${g}'s final review has not opened: Mother Claude opens it once the goal's tasks have ended, one of them done.`,
      );
    }
    const busy = goalWorkUnderWay(g, this.tasks.get(team.id) ?? []).map((t) => t.id);
    if (busy.length) {
      return fail(
        409,
        'goal_conflict',
        `Goal ${g} has work under way (task ${busy.join(', ')}): its final review goes on once it has ended.`,
      );
    }
    if (review.state === 'approved') {
      return fail(
        409,
        'goal_conflict',
        `Goal ${g}'s final review approved it already: its finish step is the lead's.`,
      );
    }
    const draft = b as unknown as VerdictDraft;
    const named = typeof draft.head === 'string' ? draft.head.trim().toLowerCase() : '';
    const tip = this.goalTip(goal) ?? review.head;
    if (named && tip && !tip.startsWith(named)) {
      return fail(
        409,
        'work_moved',
        `Goal ${g}'s change moved on since it was read: the verdict names ${named.slice(0, 12)}, and the team's branch is at ${tip.slice(0, 12)} now. Look at it again, then give your verdict.`,
      );
    }
    if (review.state === 'changes' && draft.verdict !== 'approve') {
      return fail(
        422,
        'invalid_goal',
        `Goal ${g}'s final review asked for changes: the lead writes the fix tasks, and the review reads the change again at stage ${review.at.stage} once they have ended. To accept the change as it is, approve it.`,
      );
    }
    if (draft.verdict !== 'approve' && draft.verdict !== 'changes') {
      return fail(
        422,
        'invalid_goal',
        `"${String(draft.verdict)}" is not a verdict: approve or changes.`,
      );
    }
    const problem = verdictProblem(draft);
    if (problem) return fail(422, 'invalid_goal', problem);
    const now = Date.now();
    const by = this.by();
    const at = review.at;
    const stages = this.finalStages(team, g);
    const i = stages.findIndex((s) => s.id === at.stage);
    const after = i >= 0 ? stages[i + 1] : undefined;
    const next: TeamGoal = structuredClone(goal);
    const r = next.review as GoalReview;
    const log = (who: string, action: string, detail: string) => {
      next.history = [...(next.history ?? []), { at: now, by: who, action, detail }];
    };
    r.verdicts = [
      ...(r.verdicts ?? []),
      {
        at: now,
        by,
        stage: at.stage,
        round: at.round,
        verdict: draft.verdict,
        spec: draft.spec ?? 'ok',
        ...(draft.summary ? { summary: draft.summary } : {}),
        ...(draft.findings?.length ? { findings: draft.findings } : {}),
        ...(draft.cannotVerify?.length ? { cannotVerify: draft.cannotVerify } : {}),
        ...(r.head ? { head: r.head } : {}),
      },
    ].slice(-8);
    log(by, 'verdict', `${draft.verdict} at stage ${at.stage}`);
    if (draft.verdict === 'approve' && after) {
      // The next stage; Mother Claude opens a role's review task there.
      const reviewer: ReviewState['reviewer'] =
        after.by === 'lead'
          ? 'lead'
          : after.by === 'user'
            ? 'user'
            : team.roles.some((x) => x.id === after.by)
              ? 'role'
              : 'kind';
      r.at = {
        stage: after.id,
        reviewer,
        ...(reviewer === 'role' || reviewer === 'kind' ? { by: after.by } : {}),
        round: at.round,
      };
      r.state = 'open';
      const who =
        reviewer === 'role'
          ? `the ${after.by} role`
          : reviewer === 'kind'
            ? `any ${after.by}`
            : `the ${reviewer}`;
      log('Mother Claude', 'final review', `${after.id}, by ${who}`);
    } else if (draft.verdict === 'approve') {
      r.state = 'approved';
      r.approvedAt = now;
      r.at = { ...r.at, child: undefined, needsRuling: undefined };
      log('Mother Claude', 'final review', "approved: the finish step is the lead's");
    } else {
      r.state = 'changes';
      r.at = { ...r.at, child: undefined, needsRuling: undefined };
      log(
        'Mother Claude',
        'final review',
        `changes asked for at stage ${at.stage}: the lead writes the fix tasks`,
      );
    }
    next.updatedAt = now;
    this.saveGoal(team, next);
    // The review task of the stage it left, open still, is cancelled.
    const child = at.child;
    const open = (this.tasks.get(team.id) ?? []).find((t) => t.id === child);
    if (open && !['done', 'failed', 'cancelled'].includes(open.status)) {
      this.withTask(team, open.id, (t) => {
        t.status = 'cancelled';
        t.claimedBy = undefined;
        t.endedAt = now;
      });
    }
    if (draft.ruling) this.rule(team, draft.ruling, now, () => undefined, undefined, g);
    this.update(team, () => undefined);
    return json(next);
  }

  /** A team whose gate Mother Claude runs starts and resumes only for the
   * dangerous right, once that very command was confirmed (`confirm_gate`:
   * `409 confirm_command` with the command and its SHA-256). */
  private confirmGate(
    t: Pick<TeamTemplate, 'integration'>,
    b: Body,
    what: string,
  ): Response | null {
    if (!runsGateUnasked(t)) return null;
    if (!this.host.desktop) {
      return fail(
        403,
        'dangerous_blocked',
        `${what} is restricted to the Mother Claude desktop app.`,
      );
    }
    const checks = checkCommands(t.integration);
    const command = checks.map((c) => c.cmd).join('\n');
    const sha256 = commandsSha(t);
    const accept = typeof b['acceptCommand'] === 'string' ? b['acceptCommand'].trim() : '';
    if (accept.toLowerCase() !== sha256) {
      const alone = checks.length === 1 && checks[0].id === GATE_CHECK;
      return alone
        ? failWith(
            409,
            'confirm_command',
            "Mother Claude runs this team's gate itself, in each worker's worktree after every task it finishes: code nobody approves at each run. Read the command, and confirm it only if you trust it.",
            { command, sha256 },
          )
        : failWith(
            409,
            'confirm_command',
            `Mother Claude runs this team's checks itself, ${whereChecksRun(t.integration)}: code nobody approves at each run. Read every command, and confirm them only if you trust them all.`,
            {
              command,
              sha256,
              commands: checks.map((c) => {
                const def = checksOf(t.integration).find((x) => x.id === c.id);
                const at = def?.machine ? placeOf(def) : null;
                return {
                  id: c.id,
                  title: c.title ?? '',
                  cmd: c.cmd,
                  ...(at ? { computer: at.name } : {}),
                  ...(at?.machine ? { machine: at.machine } : {}),
                  ...(def?.artifacts?.length ? { files: def.artifacts } : {}),
                };
              }),
            },
          );
    }
    return null;
  }

  /** A review task of `work` at its stage, on the board. */
  private openReview(team: TeamView, work: TeamTask, now: number): TeamTask {
    const id = this.nextTask.get(team.id) ?? 1;
    this.nextTask.set(team.id, id + 1);
    const s = work.review as ReviewState;
    const r: TeamTask = {
      id,
      title: `Review task ${work.id}: ${work.title}`,
      goal: `Review the work of task ${work.id} at stage ${s.stage}, round ${s.round}.`,
      ...(s.reviewer === 'kind' ? { kind: s.by } : { role: s.by }),
      class: 'review',
      reviewOf: work.id,
      ...(work.goalId !== undefined ? { goalId: work.goalId } : {}),
      priority: work.priority,
      status: 'todo',
      escalations: 0,
      createdAt: now,
      updatedAt: now,
      createdBy: 'Mother Claude',
      history: [
        { at: now, by: 'Mother Claude', action: 'created', detail: `review of task ${work.id}` },
      ],
    };
    this.tasks.set(team.id, [...(this.tasks.get(team.id) ?? []), r]);
    return r;
  }

  /** Change task `id` on the board and publish it. */
  private withTask(team: TeamView, id: number, f: (t: TeamTask) => void): TeamTask {
    const tasks = this.tasks.get(team.id) ?? [];
    const i = tasks.findIndex((t) => t.id === id);
    const next = structuredClone(tasks[i]);
    f(next);
    next.updatedAt = Date.now();
    this.tasks.set(
      team.id,
      tasks.map((t, j) => (j === i ? next : t)),
    );
    this.publish({ t: 'teams', teamId: team.id, task: next });
    return next;
  }

  private by(): string {
    return this.host.desktop ? 'user (desktop)' : 'user (phone)';
  }

  /** Something done to the team itself, as its audit line would say. */
  private noteTeam(
    team: TeamView,
    action: string,
    facts: Record<string, unknown> = {},
    role?: string,
  ): void {
    const list = this.teamEvents.get(team.id) ?? [];
    list.push({
      at: Date.now(),
      kind: 'team',
      by: this.by(),
      action,
      facts,
      ...(role ? { role } : {}),
    });
    this.teamEvents.set(team.id, list);
  }

  /** `GET /teams/{id}/activity` (`activity.rs`): the board's history and
   * notes, the thread and the team's own events, newest first, a page at a
   * time (the rest of its last millisecond kept whole). */
  private activity(team: TeamView, q?: URLSearchParams): Response {
    const kinds = (q?.get('kind') ?? '')
      .split(',')
      .map((k) => k.trim())
      .filter(Boolean);
    if (kinds.some((k) => !ACTIVITY_KINDS.includes(k as ActivityKind))) {
      return fail(422, 'invalid_kind', 'The kinds are task, goal, message and team.');
    }
    const wants = (k: ActivityKind) => !kinds.length || kinds.includes(k);
    const before = Number(q?.get('before') ?? NaN);
    const limit = Math.min(200, Math.max(1, Number(q?.get('limit')) || 50));
    const lead = team.roles.find((r) => r.lead)?.id;
    const as = (role: string) => (role === lead ? `${role} (lead)` : role);
    const all: ActivityEvent[] = [];
    if (wants('task')) {
      for (const t of this.tasks.get(team.id) ?? []) {
        const of = { task: t.id, goal: t.goalId, title: t.title, facts: {} };
        for (const h of t.history ?? []) {
          all.push({ at: h.at, kind: 'task', by: h.by, action: h.action, detail: h.detail, ...of });
        }
        for (const n of t.progress ?? []) {
          all.push({ at: n.at, kind: 'task', by: n.by, action: 'note', detail: n.text, ...of });
        }
      }
    }
    if (wants('goal')) {
      for (const g of this.goals.get(team.id) ?? []) {
        for (const h of g.history ?? []) {
          all.push({
            at: h.at,
            kind: 'goal',
            by: h.by,
            action: h.action,
            detail: h.detail,
            goal: g.id,
            title: g.title,
            facts: {},
          });
        }
      }
    }
    if (wants('message')) {
      for (const m of this.threads.get(team.id) ?? []) {
        all.push({
          at: m.at,
          kind: 'message',
          by: m.from === THREAD_USER ? `user (${m.by ?? 'desktop'})` : as(m.from),
          action: 'message',
          detail: m.text.length > 280 ? `${m.text.slice(0, 280)}…` : m.text,
          task: m.task,
          to: m.to,
          facts: {},
        });
      }
    }
    if (wants('team')) all.push(...(this.teamEvents.get(team.id) ?? []));
    const left = all
      .filter((e) => !Number.isFinite(before) || e.at < before)
      .sort((a, c) => c.at - a.at);
    let end = Math.min(limit, left.length);
    while (end > 0 && end < left.length && left[end].at === left[end - 1].at) end++;
    return json({ events: left.slice(0, end), more: end < left.length });
  }

  /** `GET /teams/{id}/costs`: what each goal's ended tasks cost, made up
   * from the task's number (every round one end). */
  private costs(team: TeamView): Response {
    const goals = this.goals.get(team.id) ?? [];
    const { byGoal, total } = this.costsOf(team);
    const order = [...byGoal.keys()].sort((a, c) =>
      a === undefined ? 1 : c === undefined ? -1 : a - c,
    );
    return json({
      goals: order.map((id) => {
        const g = goals.find((x) => x.id === id);
        return {
          ...byGoal.get(id),
          ...(id !== undefined ? { goal: id } : {}),
          ...(g
            ? { title: g.title, status: g.status, neededYou: this.neededYou(team, g).total }
            : {}),
        };
      }),
      total,
      pending: 0,
      estimateNote:
        'Estimates: token usage from the sessions’ transcripts priced at first-party API rates. On plan accounts (Pro, Max, Team) the work is paid in usage windows, so dollars are what it would have cost through the API.',
    });
  }

  /** What the work of `team` cost, by goal and in all. */
  private costsOf(team: TeamView): {
    byGoal: Map<number | undefined, ReportRow>;
    total: ReportRow;
  } {
    const row = (): ReportRow => ({
      class: 'all',
      model: 'all',
      effort: 'all',
      tasks: 0,
      completed: 0,
      failed: 0,
      escalated: 0,
      cancelled: 0,
      withUsage: 0,
      costUsd: 0,
      tokens: 0,
      input: 0,
      output: 0,
      cacheRead: 0,
      cacheWrite: 0,
      gates: 0,
      gatesPassed: 0,
      perToken: 0,
    });
    const add = (r: ReportRow, t: TeamTask) => {
      const cost = 0.4 + ((t.id * 37) % 23) / 10;
      r.tasks += 1;
      r.withUsage += 1;
      r.completed += t.status === 'done' ? 1 : 0;
      r.failed += t.status === 'failed' ? 1 : 0;
      r.cancelled += t.status === 'cancelled' ? 1 : 0;
      r.costUsd = Math.round((r.costUsd + cost) * 1e6) / 1e6;
      r.tokens += Math.round(cost * 310_000);
    };
    const finish = (r: ReportRow): ReportRow =>
      r.completed
        ? { ...r, costPerCompletedUsd: Math.round((r.costUsd / r.completed) * 1e6) / 1e6 }
        : r;
    const byGoal = new Map<number | undefined, ReportRow>();
    const total = row();
    for (const t of this.tasks.get(team.id) ?? []) {
      // A task that ended, or one whose round ended in review.
      if (!['done', 'failed', 'cancelled', 'review'].includes(t.status)) continue;
      const r = byGoal.get(t.goalId) ?? row();
      add(r, t);
      add(total, t);
      byGoal.set(t.goalId, r);
    }
    for (const [id, r] of byGoal) byGoal.set(id, finish(r));
    return { byGoal, total: finish(total) };
  }

  /** What a goal asked of you (`retro::needed_you`), as far as the mock's
   * histories tell. */
  private neededYou(team: TeamView, g: TeamGoal): GoalRetrospective['neededYou'] {
    const byUser = (by: string) => by.startsWith('user');
    const tasks = (this.tasks.get(team.id) ?? []).filter(
      (t) => t.goalId === g.id || t.reviewOfGoal === g.id,
    );
    const plans = (g.history ?? []).filter(
      (h) => h.action === 'asked' && !(h.detail ?? '').startsWith('question'),
    ).length;
    const questions = (g.questions ?? []).length;
    const verdicts =
      (g.review?.verdicts ?? []).filter((v) => byUser(v.by)).length +
      tasks.reduce(
        (n, t) =>
          n + (t.history ?? []).filter((h) => h.action === 'verdict' && byUser(h.by)).length,
        0,
      );
    return {
      plans,
      questions,
      taskQuestions: 0,
      verdicts,
      rulings: 0,
      total: plans + questions + verdicts,
    };
  }

  /** The longest row of a goal's tasks that build on one another. */
  private longestRow(tasks: TeamTask[]): GoalTime['row'] {
    const by = new Map(tasks.map((t) => [t.id, t]));
    const path = (t: TeamTask): TeamTask[] => {
      const before = (t.dependsOn ?? []).flatMap((d) => by.get(d) ?? []).map(path);
      return [...(before.sort((a, b) => b.length - a.length)[0] ?? []), t];
    };
    const row = tasks.map(path).sort((a, b) => b.length - a.length)[0];
    if (!row) return undefined;
    const left = row.filter((t) => !['done', 'failed', 'cancelled'].includes(t.status)).length;
    const role = row[0].role;
    return {
      tasks: row.map((t) => t.id),
      left,
      ...(role && row.every((t) => t.role === role) ? { role } : {}),
      ...(left ? { leftMs: left * 48 * 60_000 } : {}),
    };
  }

  /** `GET /teams/{id}/goals/{goal}/retrospective`: how a goal went,
   * computed from the mock's board at each read. */
  private retrospective(team: TeamView, g: TeamGoal): GoalRetrospective {
    const now = Date.now();
    const all = this.tasks.get(team.id) ?? [];
    const tasks = all.filter((t) => t.goalId === g.id && t.reviewOf === undefined);
    const count = (st: string) => tasks.filter((t) => t.status === st).length;
    const sentBacks = (t: TeamTask) =>
      (t.history ?? []).filter((h) => h.action === 'sent back').length;
    const reviewedTask = (t: TeamTask) =>
      all.some((r) => r.reviewOf === t.id) || (t.history ?? []).some((h) => h.action === 'verdict');
    const reviewed = tasks.filter(reviewedTask);
    const roles = new Map<string, RoleRetro>();
    for (const t of tasks) {
      const id = t.role ?? '';
      if (!id) continue;
      const r = roles.get(id) ?? {
        role: id,
        title: team.roles.find((x) => x.id === id)?.title ?? id,
        tasks: 0,
        sentBack: 0,
        reviewed: all.filter((x) => x.role === id && x.reviewOf === undefined && reviewedTask(x))
          .length,
        reviewedSentBack: all.filter(
          (x) => x.role === id && x.reviewOf === undefined && sentBacks(x) > 0,
        ).length,
      };
      r.tasks += 1;
      r.sentBack += sentBacks(t) > 0 ? 1 : 0;
      r.workedMs = (r.workedMs ?? 0) + spentOn(t).workMs + spentOn(t).fixesMs;
      r.waitedMs = (r.waitedMs ?? 0) + spentOn(t).reviewMs + spentOn(t).reviewWaitMs;
      roles.set(id, r);
    }
    const back = tasks.reduce((n, t) => n + sentBacks(t), 0);
    const parts: TimeParts = {
      workMs: 0,
      fixesMs: 0,
      checksMs: 0,
      reviewWaitMs: 0,
      reviewMs: 0,
      leadMs: 0,
      youMs: 0,
      queueMs: 0,
    };
    for (const t of tasks) {
      for (const [k, ms] of Object.entries(spentOn(t))) parts[k as keyof TimeParts] += ms;
    }
    const end = g.endedAt ?? now;
    const costUsd = tasks
      .filter((t) => ['done', 'failed', 'cancelled'].includes(t.status))
      .reduce((n, t) => n + 0.4 + ((t.id * 37) % 23) / 10, 0);
    return {
      goal: g.id,
      title: g.title,
      status: g.status,
      createdAt: g.createdAt,
      ...(g.endedAt !== undefined ? { endedAt: g.endedAt } : {}),
      minutes: Math.round(((end - g.createdAt) / 60_000) * 10) / 10,
      tasks: {
        total: tasks.length,
        done: count('done'),
        failed: count('failed'),
        cancelled: count('cancelled'),
        open: tasks.length - count('done') - count('failed') - count('cancelled'),
      },
      reviewed: reviewed.length,
      firstPass: reviewed.filter((t) => !sentBacks(t)).length,
      sentBack: back ? [{ stage: 'reviewer', count: back }] : [],
      checksFailed: tasks.filter((t) => t.gate?.state === 'failed').length,
      wholeFailed: g.review?.gate?.state === 'failed' ? 1 : 0,
      freshSessions: 0,
      rulings: 0,
      neededYou: this.neededYou(team, g),
      time: { parts, row: this.longestRow(tasks) },
      ...(costUsd
        ? {
            cost: {
              class: 'all',
              model: 'all',
              effort: 'all',
              tasks: tasks.length,
              completed: count('done'),
              failed: count('failed'),
              escalated: 0,
              cancelled: count('cancelled'),
              withUsage: tasks.length,
              costUsd: Math.round(costUsd * 1e6) / 1e6,
              tokens: Math.round(costUsd * 310_000),
              input: 0,
              output: 0,
              cacheRead: 0,
              cacheWrite: 0,
              gates: 0,
              gatesPassed: 0,
              perToken: 0,
            },
          }
        : {}),
      roles: [...roles.values()],
      estimateNote:
        'Estimates: token usage from the sessions’ transcripts priced at first-party API rates. On plan accounts (Pro, Max, Team) the work is paid in usage windows, so dollars are what it would have cost through the API.',
    };
  }

  /** `POST …/goals/{goal}/suggestions/{s}/apply|dismiss`: a suggestion of
   * the lead's applied as your edit of the team (with its checks: a check's
   * command confirmed first; `alsoTemplate` changes your template too), or
   * left as it is. */
  private decideSuggestion(
    team: TeamView,
    goal: TeamGoal,
    id: number,
    apply: boolean,
    b: Body,
  ): Response {
    const sugg = (goal.suggestions ?? []).find((x) => x.id === id);
    if (!sugg) return fail(404, 'suggestion_not_found', `Goal ${goal.id} has no suggestion ${id}.`);
    if (sugg.state !== 'open') {
      return fail(
        409,
        'suggestion_decided',
        `Suggestion ${id} of goal ${goal.id} is ${sugg.state} already.`,
      );
    }
    const decided = (state: 'applied' | 'dismissed') => {
      const now = Date.now();
      const next: TeamGoal = structuredClone(goal);
      next.suggestions = (next.suggestions ?? []).map((x) =>
        x.id === id ? { ...x, state, decided: { at: now, by: this.by() } } : x,
      );
      next.updatedAt = now;
      this.saveGoal(team, next);
      return this.shownGoal(team, next);
    };
    if (!apply) {
      const g = decided('dismissed');
      this.update(team, () => undefined);
      return json(g);
    }
    const t = this.templateOf(team);
    const next: TeamTemplate = structuredClone(t);
    const notApplicable = (m: string) => fail(422, 'suggestion_not_applicable', m);
    if (sugg.kind === 'charterAppend') {
      const role = next.roles.find((r) => r.id === sugg.role);
      if (!role) return notApplicable(`Your team has no role "${sugg.role ?? ''}".`);
      const line = (sugg.text ?? '').trim();
      if ((role.charter ?? '').includes(line)) {
        return notApplicable(`${role.id}'s charter says this already.`);
      }
      const charter = (role.charter ?? '').trimEnd();
      role.charter = charter ? `${charter}\n\n${line}` : line;
    } else if (sugg.kind === 'reviewRounds' && typeof sugg.value === 'number') {
      next.review = { stages: [], ...next.review, maxRounds: sugg.value };
    } else if (sugg.kind === 'stage' && sugg.value && typeof sugg.value === 'object') {
      next.review = {
        ...(next.review ?? {}),
        stages: [...(next.review?.stages ?? []), sugg.value as ReviewStage],
      };
    } else if (sugg.kind === 'check' && sugg.value && typeof sugg.value === 'object') {
      next.integration = {
        ...(next.integration ?? {}),
        checks: [...(next.integration?.checks ?? []), sugg.value as Check],
      };
    } else {
      return notApplicable(
        'Mother Claude does not know this kind of suggestion: it cannot be applied.',
      );
    }
    let template: TeamTemplate | null | undefined;
    if (b['alsoTemplate'] === true) {
      const own = this.user.get(team.templateId);
      if (!own) {
        return fail(
          409,
          'builtin_template',
          'This team was made from a built-in template, which never changes: apply it to the team alone, or save the team’s template as your own first.',
        );
      }
      template = own;
    }
    const before = runsGateUnasked(t) ? commandsSha(t) : null;
    const after = runsGateUnasked(next) ? commandsSha(next) : null;
    if (after !== null && after !== before) {
      const unconfirmed = this.confirmGate(next, b, "Having Mother Claude run a team's checks");
      if (unconfirmed) return unconfirmed;
      this.gateSha.set(team.id, after);
    }
    const res = this.edited(team, next, null);
    if (!res.ok) return res;
    if (template) {
      const copy: Partial<TemplateEntry> = structuredClone(template);
      delete copy.builtin;
      delete copy.report;
      delete copy.revisions;
      const saved = copy as TeamTemplate;
      if (sugg.kind === 'charterAppend') {
        const role = saved.roles.find((r) => r.id === sugg.role);
        if (role) role.charter = next.roles.find((r) => r.id === sugg.role)?.charter;
      } else if (sugg.kind === 'check') {
        saved.integration = { ...(saved.integration ?? {}), checks: next.integration?.checks };
      } else {
        saved.review = next.review;
      }
      const was = this.user.get(saved.id);
      if (was) this.keepVersion(was, saved);
      this.user.set(saved.id, {
        ...saved,
        builtin: false,
        report: { errors: [], warnings: templateWarnings(saved) },
      });
      this.host.broadcast({ t: 'teams', templates: true });
      template = saved;
    }
    const g = decided('applied');
    return json({
      team: this.update(team, () => undefined),
      goal: g,
      ...(template !== undefined ? { template } : {}),
    });
  }

  private goal(team: TeamView, id: number): TeamGoal | undefined {
    return (this.goals.get(team.id) ?? []).find((g) => g.id === id);
  }

  /** Why a task may not be for goal `id` (none: no goal), else undefined. */
  private goalProblem(team: TeamView, id: number | undefined): string | undefined {
    if (id === undefined) return undefined;
    const g = this.goal(team, id);
    if (!g) return `No goal ${id} on this board.`;
    if (goalEnded(g)) return `Goal ${id} is ${g.status}: a task is for an open goal.`;
    return undefined;
  }

  /** Why task `self` may not build on `deps`, else undefined. */
  private depsProblem(team: TeamView, deps: number[], self?: number): string | undefined {
    const tasks = this.tasks.get(team.id) ?? [];
    if (deps.length > MAX_DEPENDS) return `A task builds on at most ${MAX_DEPENDS} others.`;
    for (const d of deps) {
      if (d === self) return 'A task cannot build on itself.';
      if (!tasks.some((t) => t.id === d)) return `No task ${d} on this board.`;
    }
    if (self === undefined) return undefined;
    // Nothing it builds on may build on it, however far down.
    const seen = new Set<number>();
    const reaches = (id: number): boolean => {
      if (id === self) return true;
      if (seen.has(id)) return false;
      seen.add(id);
      return (tasks.find((t) => t.id === id)?.dependsOn ?? []).some(reaches);
    };
    return deps.some(reaches) ? `Task ${self} would end up waiting for itself.` : undefined;
  }

  /** The wait task `t` should have, as the server settles it. */
  private wantedWait(team: TeamView, t: TeamTask): TaskWait | undefined {
    const ended = (s: TaskStatus) => ['done', 'failed', 'cancelled'].includes(s);
    if (t.wait?.kind === 'need' || t.wait?.kind === 'later') {
      return t.blocked && !ended(t.status) ? t.wait : undefined;
    }
    if (t.status !== 'todo') return undefined;
    if (t.wait?.kind === 'proposal') return t.wait;
    const g = t.goalId !== undefined ? this.goal(team, t.goalId) : undefined;
    if (g?.status === 'planning') return { kind: 'goal', on: [g.id] };
    if (g && !goalEnded(g)) {
      const { on, cancelled } = goalWaits(g, this.goals.get(team.id) ?? []);
      if (on.length)
        return { kind: 'after', on, ...(cancelled.length ? { ended: cancelled } : {}) };
    }
    const tasks = this.tasks.get(team.id) ?? [];
    const on: number[] = [];
    const over: number[] = [];
    const merges: number[] = [];
    for (const d of t.dependsOn ?? []) {
      const x = tasks.find((y) => y.id === d);
      if (x && unmerged(x)) merges.push(d);
      if (!x || x.status === 'done') continue;
      on.push(d);
      if (ended(x.status)) over.push(d);
    }
    if (on.length) return { kind: 'deps', on, ...(over.length ? { ended: over } : {}) };
    if (merges.length) return { kind: 'merge', on: merges };
    if (!t.team) return undefined;
    const goal = t.team.goal;
    return { kind: 'team', team: t.team.label, ...(goal === undefined ? {} : { on: [goal] }) };
  }

  /** Whether `t`'s finished work waits to be merged, as the server settles
   * it (`Board::settle_merges`). Whether anything changed. */
  private keepMerge(t: TeamTask, now: number): boolean {
    if (t.status !== 'done') {
      if (!t.merge) return false;
      t.merge = undefined;
      return true;
    }
    const w = t.work;
    if (t.merge || !w?.head || w.base === w.head || w.shared || isReview(t)) return false;
    if (t.remote?.inPlace || (t.endedAt ?? 0) < this.mergesSince) return false;
    t.merge = { state: 'waiting', commit: w.head, at: now };
    return true;
  }

  /** Give `t` the wait it should have, its blocked text with it (a text
   * somebody wrote stays). Whether anything changed. */
  private setWait(team: TeamView, t: TeamTask, now: number): boolean {
    const want = this.wantedWait(team, t);
    if (JSON.stringify(t.wait ?? null) === JSON.stringify(want ?? null)) return false;
    if (t.wait && t.wait.kind !== 'need' && t.blocked === waitText(t.wait)) t.blocked = undefined;
    t.wait = want;
    if (want && want.kind !== 'need' && !t.blocked) t.blocked = waitText(want);
    t.history = [
      ...(t.history ?? []),
      { at: now, by: 'Mother Claude', action: want ? 'waits' : 'may start', detail: t.blocked },
    ];
    t.updatedAt = now;
    return true;
  }

  /** Settle what finished work waits to be merged, then every task's wait,
   * publishing the ones that changed. */
  private settle(team: TeamView, now: number): void {
    const before = this.tasks.get(team.id) ?? [];
    const tasks = before.map((t) => structuredClone(t));
    const merges = new Set(tasks.filter((t) => this.keepMerge(t, now)));
    // What builds on them reads them there.
    this.tasks.set(team.id, tasks);
    const changed = tasks.filter((t) => this.setWait(team, t, now) || merges.has(t));
    if (!changed.length) this.tasks.set(team.id, before);
    for (const task of changed) this.publish({ t: 'teams', teamId: team.id, task });
  }

  /** Record a ruling on the board; `log` writes it into the history. */
  private rule(
    team: TeamView,
    r: Ruling,
    now: number,
    log: (line: string) => void,
    task?: number,
    goal?: number,
  ): void {
    const d: Decision = {
      at: now,
      by: this.by(),
      ...(task !== undefined ? { task } : {}),
      ...(goal !== undefined ? { goal } : {}),
      decided: r.decided.trim(),
      why: r.why.trim(),
      costIfWrong: r.costIfWrong.trim(),
    };
    this.decisions.set(team.id, [...(this.decisions.get(team.id) ?? []), d].slice(-200));
    log(`${d.decided} (why: ${d.why}; if it is wrong: ${d.costIfWrong})`);
  }

  private newGoal(
    id: number,
    title: string,
    brief: string,
    status: GoalStatus,
    now: number,
  ): TeamGoal {
    return {
      id,
      title,
      ...(brief ? { brief } : {}),
      status,
      ...(status === 'active' ? { base: '9fceb02d0ae598e95dc970b74767f19372d61af8' } : {}),
      createdBy: this.by(),
      createdAt: now,
      updatedAt: now,
      history: [{ at: now, by: this.by(), action: 'created' }],
    };
  }

  private createGoal(team: TeamView, b: Body): Response {
    const title = typeof b['title'] === 'string' ? b['title'].trim() : '';
    if (!title) return fail(422, 'invalid_goal', 'A goal needs a title.');
    if (b['status'] !== undefined && !['planning', 'active'].includes(b['status'] as string)) {
      return fail(422, 'invalid_goal', 'A new goal is planning or active.');
    }
    const goals = this.goals.get(team.id) ?? [];
    const after = this.checkAfter(team, undefined, b['after']);
    if (!Array.isArray(after)) return afterRefused(after);
    const brief = typeof b['brief'] === 'string' ? b['brief'].trim() : '';
    const now = Date.now();
    const id = Math.max(0, ...goals.map((g) => g.id)) + 1;
    const goal = this.newGoal(
      id,
      title,
      brief,
      b['status'] === 'active' ? 'active' : 'planning',
      now,
    );
    if (after.length) {
      goal.after = after;
      // Its work starts once they are done: its base is read then.
      if (goalWaits(goal, goals).on.length) goal.base = undefined;
    }
    if (typeof b['planRef'] === 'string' && b['planRef'].trim()) goal.planRef = b['planRef'].trim();
    this.goals.set(team.id, [...goals, goal]);
    this.publish({ t: 'teams', teamId: team.id, goal: this.shownGoal(team, goal) });
    return json(this.shownGoal(team, goal), 201);
  }

  private saveGoal(team: TeamView, goal: TeamGoal): void {
    this.goals.set(
      team.id,
      (this.goals.get(team.id) ?? []).map((g) => (g.id === goal.id ? goal : g)),
    );
    this.publish({ t: 'teams', teamId: team.id, goal: this.shownGoal(team, goal) });
  }

  private patchGoal(team: TeamView, goal: TeamGoal, b: Body): Response {
    const now = Date.now();
    const by = this.by();
    const next: TeamGoal = structuredClone(goal);
    const log = (action: string, detail?: string) => {
      next.history = [...(next.history ?? []), { at: now, by, action, detail }];
      next.updatedAt = now;
    };
    const to = b['status'] as GoalStatus | undefined;
    if (to !== undefined && !['planning', 'active', 'done', 'cancelled'].includes(to)) {
      return fail(422, 'invalid_goal', `"${String(to)}" is not a goal's status.`);
    }
    const title = typeof b['title'] === 'string' ? b['title'].trim() : undefined;
    if (title === '') return fail(422, 'invalid_goal', 'A goal needs a title.');
    const ruling = b['ruling'] as Ruling | undefined;
    if (ruling && !fullRuling(ruling)) {
      return fail(
        422,
        'invalid_goal',
        'A ruling says what was decided (decided), why (why) and what it costs if it is wrong (costIfWrong).',
      );
    }
    const report = typeof b['report'] === 'string' ? b['report'].trim() : undefined;
    const after = b['after'] !== undefined ? this.checkAfter(team, goal.id, b['after']) : undefined;
    if (after && !Array.isArray(after)) return afterRefused(after);
    const seen = typeof b['planRev'] === 'string' ? b['planRev'].trim() : '';
    if (
      seen &&
      to === 'active' &&
      goal.status === 'planning' &&
      seen !== this.planRevOf(team, goal)
    ) {
      return fail(
        409,
        'plan_changed',
        `Goal ${goal.id}'s plan changed since it was read: its brief, its plan or its tasks are not what they were. Read it again, then approve it as it is.`,
      );
    }
    const tasks = this.tasks.get(team.id) ?? [];
    const open = tasks.filter(
      (t) => t.goalId === goal.id && !['done', 'failed', 'cancelled'].includes(t.status),
    );
    if (to && to !== goal.status) {
      if (goalEnded(goal) && (to === 'done' || to === 'cancelled')) {
        return fail(
          409,
          'goal_conflict',
          `Goal ${goal.id} is ${goal.status}: open it again first (status planning or active).`,
        );
      }
      if (to === 'done' && open.length) {
        return fail(
          409,
          'goal_conflict',
          `Goal ${goal.id} has tasks that have not ended (${open.map((t) => t.id).join(', ')}): finish or cancel them first.`,
        );
      }
      if (to === 'done' && !(report ?? next.report)) {
        return fail(
          422,
          'invalid_goal',
          'A goal is done with its report: say what came of it (report).',
        );
      }
    }
    if (title && title !== next.title) {
      next.title = title;
      log('edited');
    }
    if (typeof b['brief'] === 'string' && b['brief'].trim() !== (next.brief ?? '')) {
      next.brief = b['brief'].trim() || undefined;
      log('edited');
    }
    if (typeof b['planRef'] === 'string' && b['planRef'].trim() !== (next.planRef ?? '')) {
      next.planRef = b['planRef'].trim() || undefined;
      log('edited');
    }
    if (report !== undefined && report !== (next.report ?? '')) {
      next.report = report || undefined;
      log('report');
    }
    if (after && after.join(',') !== (next.after ?? []).join(',')) {
      next.after = after.length ? after : undefined;
      log('comes after', after.length ? goalsCalled(after) : 'no other goal');
    }
    // Its own work may start: what it comes after is done.
    const free = !goalWaits(next, this.goals.get(team.id) ?? []).on.length;
    if (to && to !== goal.status) {
      log('status', `${goal.status} → ${to}`);
      next.status = to;
      next.endedAt = to === 'done' || to === 'cancelled' ? now : undefined;
      if (to !== 'planning') next.askedAt = undefined;
      if (to === 'active' && !next.base && free) next.base = BASE;
      if (to === 'cancelled') {
        const cancelled = tasks.map((t) => {
          if (!open.includes(t)) return t;
          const c: TeamTask = structuredClone(t);
          c.history = [
            ...(c.history ?? []),
            {
              at: now,
              by,
              action: 'status',
              detail: `${c.status} → cancelled (goal ${goal.id} was cancelled)`,
            },
          ];
          Object.assign(c, { status: 'cancelled', endedAt: now, claimedBy: undefined });
          this.publish({ t: 'teams', teamId: team.id, task: c });
          return c;
        });
        this.tasks.set(team.id, cancelled);
      }
    }
    if (ruling) this.rule(team, ruling, now, (line) => log('ruling', line), undefined, goal.id);
    this.saveGoal(team, next);
    if (to === 'done' && goal.status !== 'done') this.startAfter(team, next.id, now);
    // Its plan approved (or the goals it comes after done): the tasks that
    // waited for it may start.
    this.settle(team, now);
    this.update(team, () => undefined);
    return json(this.shownGoal(team, next));
  }

  /** What goal `id` (none: a new one) may come after, from what was asked,
   * or why not (`Board::check_after`). */
  private checkAfter(
    team: TeamView,
    id: number | undefined,
    asked: unknown,
  ): number[] | AfterRefusal {
    const invalid = (message: string): AfterRefusal => ({ message, conflict: false });
    if (asked === undefined || asked === null) return [];
    if (!Array.isArray(asked) || asked.some((a) => typeof a !== 'number')) {
      return invalid('after: the numbers of the goals it comes after.');
    }
    const after = [...new Set(asked as number[])];
    if (after.length > 8) return invalid('A goal comes after at most 8 others.');
    const goals = this.goals.get(team.id) ?? [];
    for (const a of after) {
      if (a === id) return invalid(`Goal ${a} cannot come after itself.`);
      const g = goals.find((x) => x.id === a);
      if (!g) return invalid(`No goal ${a} on this board: a goal comes after goals already set.`);
      if (g.status === 'cancelled') {
        return {
          message: `Goal ${a} was cancelled: a goal does not come after a cancelled one. Open it again first, or leave it out.`,
          conflict: true,
        };
      }
    }
    if (id !== undefined) {
      // None of them may come after it, however far down.
      const seen = new Set<number>();
      const reaches = (g: number): boolean => {
        if (g === id) return true;
        if (seen.has(g)) return false;
        seen.add(g);
        return (goals.find((x) => x.id === g)?.after ?? []).some(reaches);
      };
      if (after.some(reaches)) {
        return invalid(
          `That would be a cycle, which never starts: goal ${id} would end up coming after itself.`,
        );
      }
    }
    return after;
  }

  /** Goal `id` is done: the active goals that came after it alone get the
   * base their work starts from. */
  private startAfter(team: TeamView, id: number, now: number): void {
    const goals = this.goals.get(team.id) ?? [];
    for (const g of goals) {
      if (g.status !== 'active' || g.base || !(g.after ?? []).includes(id)) continue;
      if (goalWaits(g, goals).on.length) continue;
      const next: TeamGoal = structuredClone(g);
      next.base = HEAD;
      next.updatedAt = now;
      this.saveGoal(team, next);
    }
  }

  /** `POST /teams/{id}/goals/{goal}/questions/{q}`: your answer to a
   * question the lead asked on a goal; the lead hears it. */
  private answerQuestion(team: TeamView, goal: TeamGoal, id: number, b: Body): Response {
    if (goalEnded(goal)) {
      return fail(
        409,
        'goal_conflict',
        `Goal ${goal.id} is ${goal.status}: its questions need no answer now.`,
      );
    }
    const q = (goal.questions ?? []).find((x) => x.id === id);
    if (!q) return fail(404, 'question_not_found', `Goal ${goal.id} has no question ${id}.`);
    if (q.answer) {
      return fail(409, 'goal_conflict', `Question ${id} on goal ${goal.id} is answered already.`);
    }
    if (q.withdrawnAt !== undefined) {
      return fail(
        409,
        'goal_conflict',
        `The lead withdrew question ${id} on goal ${goal.id}: it needs no answer now.`,
      );
    }
    const options = q.options ?? [];
    const picked: number[] = [];
    for (const n of Array.isArray(b['picked']) ? (b['picked'] as unknown[]) : []) {
      if (!options.length) {
        return fail(
          422,
          'invalid_goal',
          `Question ${id} offers no options: answer it in words (text).`,
        );
      }
      if (typeof n !== 'number' || n < 1 || n > options.length) {
        return fail(
          422,
          'invalid_goal',
          `Question ${id}'s options are 1 to ${options.length}: there is no option ${String(n)}.`,
        );
      }
      if (!picked.includes(n)) picked.push(n);
    }
    if (picked.length > 1 && !q.multi) {
      return fail(422, 'invalid_goal', `Question ${id} takes one option.`);
    }
    const text = typeof b['text'] === 'string' ? b['text'].trim().slice(0, 4000) : '';
    if (!picked.length && !text) {
      return fail(
        422,
        'invalid_goal',
        options.length
          ? 'Pick an option (picked: its number), or answer in words (text).'
          : 'Answer it in words (text).',
      );
    }
    const now = Date.now();
    const by = this.host.desktop ? 'desktop' : 'phone';
    const next: TeamGoal = structuredClone(goal);
    next.questions = (next.questions ?? []).map((x) =>
      x.id === id
        ? {
            ...x,
            answer: {
              at: now,
              by,
              ...(picked.length ? { picked } : {}),
              ...(text ? { text } : {}),
            },
          }
        : x,
    );
    next.history = [
      ...(next.history ?? []),
      { at: now, by: this.by(), action: 'answered', detail: `question ${id}` },
    ];
    next.updatedAt = now;
    this.saveGoal(team, next);
    this.update(team, () => undefined);
    return json(this.shownGoal(team, next));
  }

  /** The tools of other apps that run without a card, by team. */
  private readonly toolsAllowed = new Map<string, readonly string[]>();

  /** The tools of other apps template `id` names, as the server shows them:
   * the demo's account has the server `tracker`, and no other. */
  private toolsNamed(id: string, allowed: readonly string[] = []): TeamTool[] {
    const t = this.user.get(id);
    return (t?.outsideTools ?? []).map((o) => {
      const server = toolParts(o.tool)?.server ?? '';
      return {
        tool: o.tool,
        description: o.description,
        server,
        allowed: allowed.includes(o.tool),
        roles: (t?.roles ?? [])
          .filter((r) => !byChatGpt(r) && (!o.roles?.length || o.roles.includes(r.id)))
          .map((r) => ({
            role: r.id,
            account: 'default',
            standing: server === 'tracker' ? ('there' as const) : ('missing' as const),
          })),
      };
    });
  }

  private allowTools(team: TeamView, b: Body): Response {
    const named = this.toolsNamed(team.templateId).map((t) => t.tool);
    const allow = Array.isArray(b['allow']) ? (b['allow'] as string[]) : [];
    const other = allow.find((t) => !named.includes(t));
    if (other) return fail(422, 'tool_not_named', `The template names no tool ${other}.`);
    this.toolsAllowed.set(team.id, allow);
    team.outsideTools = { named: named.length, allowed: allow.length };
    return json(team);
  }

  /** `GET /teams/{id}/tasks/{task}/deliverables/{n}`: a file a finished
   * task delivered, as the server shows it — only one its check found. */
  private deliverable(team: TeamView, id: number, n: number): Response {
    const task = (this.tasks.get(team.id) ?? []).find((t) => t.id === id);
    if (!task) return fail(404, 'task_not_found', `No task ${id} on this board.`);
    const path = (task.deliverables ?? [])[n - 1];
    if (!path) {
      return fail(404, 'deliverable_not_found', `Task ${id} names no file ${n} to deliver.`);
    }
    if (!task.result) {
      return fail(
        409,
        'not_delivered',
        `Task ${id} is not finished: Mother Claude reads what it delivered once it is.`,
      );
    }
    const found = (task.result.delivered ?? []).find((d) => d.path === path);
    if (found?.state !== 'ok') {
      return fail(
        409,
        'not_delivered',
        `${path} was not delivered: Mother Claude found it ${found?.state ?? 'unchecked'} when the task finished.`,
      );
    }
    const file = DELIVERED_FILES[path];
    if (!file) {
      return fail(409, 'not_delivered', `${path} is no longer in its folder.`);
    }
    const from = found.blob ? 'commit' : 'folder';
    return json({
      task: id,
      n,
      path,
      size: found.bytes ?? 0,
      from,
      ...file,
      ...(from === 'commit' ? { blob: found.blob } : { sha256: found.sha256, changedSince: false }),
    });
  }

  /** The plan the lead asked you to approve goes back to it with a note. */
  private sendBack(team: TeamView, goal: TeamGoal, b: Body): Response {
    const note = typeof b['note'] === 'string' ? b['note'].trim() : '';
    if (goal.status !== 'planning' || !goal.askedAt) {
      return fail(409, 'goal_conflict', `No plan of goal ${goal.id} waits for your approval.`);
    }
    if (!note) return fail(422, 'invalid_goal', 'Say what to change in the plan (note).');
    const now = Date.now();
    const next: TeamGoal = structuredClone(goal);
    next.askedAt = undefined;
    next.history = [
      ...(next.history ?? []),
      { at: now, by: this.by(), action: 'sent back', detail: note },
    ];
    next.updatedAt = now;
    this.saveGoal(team, next);
    return json(this.shownGoal(team, next));
  }

  // ───────────────────────────────────────────────────────────── the thread

  /** `POST /teams/{id}/messages {to, text, task?}`, as the server answers
   * it: a running role's session takes it at once; the others wait, the
   * reason said as the server says it; to every role, a role without
   * permission prompts is left out for a caller without the dangerous right
   * (the dev mock: a phone). */
  private postMessage(team: TeamView, b: Body): Response {
    if (team.stopped) {
      return fail(409, 'team_stopped', 'The team is stopped: resume it first.');
    }
    const text = typeof b['text'] === 'string' ? b['text'].trim() : '';
    if (!text) return fail(422, 'invalid_message', 'Write the message.');
    const chars = [...text].length;
    if (chars > TEAM_MESSAGE_MAX) {
      return fail(
        422,
        'invalid_message',
        `A team message takes at most ${TEAM_MESSAGE_MAX} characters and this one has ${chars}: shorten it, or put the detail in a file or on the task and point to it.`,
      );
    }
    const task = typeof b['task'] === 'number' ? b['task'] : undefined;
    if (task !== undefined && !(this.tasks.get(team.id) ?? []).some((t) => t.id === task)) {
      return fail(
        422,
        'invalid_message',
        `No task ${task} on this team's board (task_list shows them).`,
      );
    }
    const to = typeof b['to'] === 'string' ? b['to'].trim() : '';
    const all = to.toLowerCase() === THREAD_ALL;
    const lead = team.roles.find((r) => r.lead);
    const one =
      team.roles.find((r) => r.id === to) ?? (to.toLowerCase() === 'lead' ? lead : undefined);
    if (!all && !one) {
      return fail(
        422,
        'invalid_message',
        `No role "${to}" in this team (roles: ${team.roles.map((r) => r.id).join(', ')}; "lead" is the lead).`,
      );
    }
    if (one?.noFolder) return fail(422, 'invalid_message', one.noFolder);
    const targets = all ? team.roles.filter((r) => !r.noFolder) : one ? [one] : [];
    const unprompted = (r: RoleView) => DANGEROUS_MODES.includes(r.permissionMode);
    const skipped: MessageLater[] = [];
    const kept: RoleView[] = [];
    for (const r of targets) {
      if (unprompted(r) && !this.host.desktop) {
        const why = `The ${r.title} role's session runs without permission prompts: writing to it is restricted to the Mother Claude desktop app, or to a device you granted dangerous actions in Phone & devices.`;
        if (!all) return fail(403, 'dangerous_blocked', why);
        skipped.push({ role: r.id, why });
      } else {
        kept.push(r);
      }
    }
    if (!kept.length) return fail(403, 'denied', skipped.map((x) => x.why).join(' '));
    const delivered: string[] = [];
    const waiting: MessageLater[] = [];
    for (const r of kept) {
      if (r.state === 'running' || r.state === 'idle') {
        delivered.push(r.id);
      } else if (r.state === 'starting') {
        waiting.push({
          role: r.id,
          why: 'its session is starting: it reads this as soon as it runs',
        });
      } else {
        waiting.push({
          role: r.id,
          why: 'its session is not running: Mother Claude starts it as capacity allows, and it reads this first',
        });
      }
    }
    const thread = this.threads.get(team.id) ?? [];
    const message: TeamMessage = {
      id: (thread.at(-1)?.id ?? 0) + 1,
      at: Date.now(),
      from: THREAD_USER,
      to: all ? THREAD_ALL : (one?.id ?? to),
      ...(task !== undefined ? { task } : {}),
      text,
      ...(waiting.length ? { waiting: waiting.map((w) => w.role) } : {}),
      by: this.host.desktop ? 'desktop' : 'Phone',
      ...(this.host.desktop ? {} : { restricted: true }),
    };
    this.threads.set(team.id, [...thread, message].slice(-THREAD_KEPT));
    this.publish({ t: 'teams', teamId: team.id, message });
    const sent: MessageSent = {
      message,
      delivered,
      ...(waiting.length ? { waiting } : {}),
      ...(skipped.length ? { skipped } : {}),
    };
    return json(sent, 201);
  }

  // ───────────────────────────────────────────────────────────── the demo

  /** The demo's application of several teams (`MockLinks.seed`). */
  private seedLinked(now: number): void {
    const view = (label: string, id: string, title: string) =>
      this.roleView(label, { id, title }, 'notStarted');
    for (const s of this.links.seed(now, view)) {
      this.teams.set(s.team.id, s.team);
      this.goals.set(s.team.id, s.goals);
      this.tasks.set(s.team.id, s.tasks);
      this.nextTask.set(s.team.id, Math.max(...s.tasks.map((t) => t.id)) + 1);
      this.threads.set(s.team.id, s.messages);
      this.made.add(s.team.project);
    }
    for (const t of [...this.teams.values()]) this.recount(t);
  }

  /** `team` was stopped, or runs again: what the teams linked to it wait
   * for is another's now (`links::views_changed`). */
  private linkedChanged(team: TeamView): void {
    for (const t of [...this.teams.values()]) {
      if (t.id === team.ledBy?.team || t.ledBy?.team === team.id) this.update(t, () => undefined);
    }
  }

  /** A team is gone: the ones it led are teams of their own, and the tasks
   * that waited for it fail (`links::settle_gone`). */
  private unlink(gone: TeamView): void {
    const now = Date.now();
    for (const t of [...this.teams.values()]) {
      const tasks = this.tasks.get(t.id) ?? [];
      const waits = tasks.filter((k) => k.team?.id === gone.id && k.status === 'todo');
      for (const k of waits) {
        this.withTask(t, k.id, (x) => {
          x.status = 'failed';
          x.endedAt = now;
          x.wait = undefined;
          x.blocked = undefined;
          x.result = {
            summary: `The ${gone.label} team is gone: it works for this one no more.`,
          };
        });
      }
      const led = t.ledBy?.team === gone.id;
      if (led || waits.length || t.leads?.some((l) => l.team === gone.id)) {
        this.update(this.teams.get(t.id) ?? t, (x) => {
          if (led) x.ledBy = undefined;
        });
      }
    }
  }

  private seed(now: number): void {
    const project = '/Users/marcus/dev/storefront';
    const label = 'storefront';
    const sd = builtins()[0];
    const ids = {
      lead: 'b2c3d4e5-0000-4000-8000-00000000a001',
      frontend: 'b2c3d4e5-0000-4000-8000-00000000a002',
      scout: 'b2c3d4e5-0000-4000-8000-00000000a004',
      reviewer: 'b2c3d4e5-0000-4000-8000-00000000a005',
    };
    const roles = sd.roles.map((r) => this.roleView(label, r, 'notStarted'));
    const set = (id: string, v: Partial<RoleView>) =>
      Object.assign(roles.find((r) => r.id === id) ?? {}, v);
    // Reminded of the proposal it is to answer, and quiet since: it
    // stalls the team.
    set('lead', {
      state: 'idle',
      sessionId: ids.lead,
      startedAt: now - 42 * M,
      model: 'opus',
      quietSince: now - 24 * M,
    });
    set('frontend', {
      state: 'running',
      sessionId: ids.frontend,
      startedAt: now - 30 * M,
      guardDenials: 1,
      awaits: [
        {
          session: ids.reviewer,
          name: 'Payments API',
          question: 'Which error does the API answer when a card is declined twice?',
          since: now - 4 * M,
        },
      ],
    });
    set('backend', {
      state: 'waiting',
      waitReasons: ['3 role sessions run already (the limit is 3)', 'Opus weekly usage at 91%'],
      waitingSince: now - 12 * M,
    });
    // Its search is with the lead: stopped after its idle minutes, its
    // conversation kept for the next task.
    set('scout', {
      state: 'stopped',
      sessionId: ids.scout,
      startedAt: now - 75 * M,
      model: 'haiku',
    });
    set('reviewer', {
      state: 'running',
      sessionId: ids.reviewer,
      startedAt: now - 9 * M,
      model: 'opus',
    });
    const team: TeamView = {
      id: 'tm_demo00000001',
      project,
      label,
      templateId: sd.id,
      templateName: sd.name,
      account: 'default',
      stopped: false,
      createdAt: now - 45 * M,
      // Started with Mother Claude running the gate; the build and the
      // Windows installer on a goal's whole change, the installer on the
      // Windows computer.
      integration: {
        ...(sd.integration ?? {}),
        gateRunner: 'auto',
        checks: [
          { id: 'build', title: 'The build', cmd: 'npm run build', whole: true },
          {
            id: 'installer',
            title: 'The Windows installer',
            cmd: 'npm run package',
            whole: true,
            machine: 'os:windows',
            artifacts: ['out/*.msi'],
          },
        ],
      },
      idleStopMinutes: 30,
      reviews: true,
      approvals: { plan: 'user', finish: 'user' },
      roles,
      counts: {},
      brief: 'Add sign-in with a password and a remember-me option.',
      briefGoal: 1,
    };
    const lead = 'lead (lead)';
    this.goals.set(team.id, [
      {
        id: 1,
        title: 'Sign-in with a password',
        brief: 'Add sign-in with a password and a remember-me option.',
        status: 'active',
        planRef: 'docs/plans/sign-in.md',
        base: '9fceb02d0ae598e95dc970b74767f19372d61af8',
        createdBy: 'user (desktop)',
        createdAt: now - 45 * M,
        updatedAt: now - 38 * M,
        history: [
          { at: now - 45 * M, by: 'user (desktop)', action: 'created' },
          { at: now - 40 * M, by: lead, action: 'asked' },
          { at: now - 38 * M, by: 'user (desktop)', action: 'status', detail: 'planning → active' },
        ],
      },
      {
        id: 2,
        title: 'Password reset by email',
        brief:
          'Someone who forgot their password gets a link by email (Postmark) that lets them set a new one within an hour.',
        status: 'planning',
        planRef: 'docs/plans/password-reset.md',
        askedAt: now - 5 * M,
        questions: [
          {
            id: 1,
            text: 'Which service sends the reset email?',
            options: ['Postmark, as the newsletter does', 'Amazon SES', "The host's SMTP server"],
            recommended: 1,
            why: 'Postmark is set up already; another service needs its own keys and a sender check first.',
            askedAt: now - 13 * M,
            askedBy: lead,
            answer: { at: now - 11 * M, by: 'desktop', picked: [1] },
          },
        ],
        createdBy: lead,
        createdAt: now - 14 * M,
        updatedAt: now - 5 * M,
        history: [
          { at: now - 14 * M, by: lead, action: 'created' },
          { at: now - 13 * M, by: lead, action: 'asked', detail: 'question 1' },
          { at: now - 11 * M, by: 'user (desktop)', action: 'answered', detail: 'question 1' },
          { at: now - 5 * M, by: lead, action: 'asked' },
        ],
      },
      // Its work done, its final review waits at your stage, the last.
      {
        id: 3,
        title: 'Sign out everywhere',
        brief: 'A button on the account page that signs the account out on every device.',
        status: 'active',
        base: GOAL3_BASE,
        review: {
          at: { stage: 'user', reviewer: 'user', round: 1 },
          state: 'open',
          base: GOAL3_BASE,
          head: GOAL3_HEAD,
          openedAt: now - 16 * M,
          // The build passed on its whole change before its review opened,
          // and the installer was made on DESKTOP-PC.
          gate: {
            run: 1,
            state: 'passed',
            cmd: 'npm run build',
            queuedAt: now - 16 * M,
            startedAt: now - 16 * M,
            endedAt: now - 15 * M,
            commit: GOAL3_HEAD,
            exit: 0,
            tail: '✓ 214 modules transformed.\n✓ built in 41.20s',
            steps: [
              {
                check: 'build',
                cmd: 'npm run build',
                state: 'passed',
                exit: 0,
                tail: '✓ 214 modules transformed.\n✓ built in 41.20s',
              },
              {
                check: 'installer',
                cmd: 'npm run package',
                state: 'passed',
                exit: 0,
                tail: 'Building installer…\nout\\storefront-1.5.0-x64.msi',
                machine: DESKTOP_PC.machine,
                machineName: DESKTOP_PC.name,
                there: 'run_00000000000000a6',
              },
            ],
          },
          verdicts: [
            {
              at: now - 7 * M,
              by: 'reviewer',
              stage: 'reviewer',
              round: 1,
              verdict: 'approve',
              spec: 'ok',
              summary:
                'Every session of the account ends; its test covers two devices. The button asks before it signs you out.',
              findings: [
                {
                  severity: 'minor',
                  file: 'src/server/auth/logout.ts',
                  line: 8,
                  text: 'The query parameter could be a body field: POST bodies are not logged.',
                },
              ],
              head: GOAL3_HEAD,
            },
            {
              at: now - 4 * M,
              by: 'lead',
              stage: 'lead',
              round: 1,
              verdict: 'approve',
              spec: 'ok',
              summary: 'It fits the plan; the query parameter stays, as the other routes do.',
              head: GOAL3_HEAD,
            },
          ],
        },
        packages: [
          {
            check: 'installer',
            title: 'The Windows installer',
            machine: DESKTOP_PC.machine,
            machineName: DESKTOP_PC.name,
            run: 1,
            commit: GOAL3_HEAD,
            at: now - 15 * M,
            files: [
              {
                path: 'out/storefront-1.5.0-x64.msi',
                size: 48_234_496,
                sha256: fakeSha256('storefront-1.5.0-x64.msi'),
              },
            ],
          },
        ],
        createdBy: lead,
        createdAt: now - 34 * M,
        updatedAt: now - 4 * M,
        history: [
          { at: now - 34 * M, by: lead, action: 'created' },
          { at: now - 33 * M, by: lead, action: 'asked' },
          { at: now - 31 * M, by: 'user (desktop)', action: 'status', detail: 'planning → active' },
          {
            at: now - 16 * M,
            by: 'Mother Claude',
            action: 'final review',
            detail: 'reviewer, by the reviewer role',
          },
          {
            at: now - 7 * M,
            by: 'reviewer',
            action: 'verdict',
            detail: 'approve at stage reviewer',
          },
          {
            at: now - 7 * M,
            by: 'Mother Claude',
            action: 'final review',
            detail: 'lead, by the lead',
          },
          { at: now - 4 * M, by: 'lead', action: 'verdict', detail: 'approve at stage lead' },
          {
            at: now - 4 * M,
            by: 'Mother Claude',
            action: 'final review',
            detail: 'user, by the user',
          },
        ],
      },
      // Approved, kept on the team's branch, closed with its report.
      {
        id: 4,
        title: 'Show the last sign-in',
        brief: 'The account page says when and from where the account last signed in.',
        status: 'done',
        base: GOAL4_BASE,
        report:
          'The account page shows the last sign-in (time, browser, city). Task 12 did it; its final review approved it at every stage. Rulings: none.',
        // What the lead would change in the team, from this goal.
        suggestions: [
          {
            id: 1,
            kind: 'charterAppend',
            role: 'frontend',
            text: 'Before task_done, open each page you changed at a phone’s width and say what you saw.',
            why: 'The account page was sent back once for a layout that broke on a phone.',
            state: 'open',
            suggestedAt: now - 19 * M,
            suggestedBy: lead,
          },
          {
            id: 2,
            kind: 'check',
            value: {
              id: 'unit',
              title: 'The unit tests',
              cmd: 'npm test -- --watch=false',
              paths: ['src/**'],
            },
            text: 'Run the unit tests on each task that changes the app.',
            why: 'Task 12’s tests ran only in the reviewer’s checkout.',
            state: 'open',
            suggestedAt: now - 19 * M,
            suggestedBy: lead,
          },
          {
            id: 3,
            kind: 'reviewRounds',
            value: 2,
            text: 'Two rounds with a role’s conversation, then a new session.',
            why: 'No task needed a third round.',
            state: 'dismissed',
            suggestedAt: now - 19 * M,
            suggestedBy: lead,
            decided: { at: now - 18 * M, by: 'user (desktop)' },
          },
        ],
        review: {
          at: { stage: 'user', reviewer: 'user', round: 1 },
          state: 'approved',
          base: GOAL4_BASE,
          head: GOAL4_HEAD,
          openedAt: now - 27 * M,
          approvedAt: now - 21 * M,
          verdicts: [
            {
              at: now - 21 * M,
              by: 'user (desktop)',
              stage: 'user',
              round: 1,
              verdict: 'approve',
              spec: 'ok',
              head: GOAL4_HEAD,
            },
          ],
        },
        finish: { step: 'keep', commit: GOAL4_HEAD, at: now - 19 * M, by: 'lead' },
        createdBy: lead,
        createdAt: now - 42 * M,
        updatedAt: now - 19 * M,
        endedAt: now - 19 * M,
        history: [
          { at: now - 42 * M, by: lead, action: 'created' },
          {
            at: now - 21 * M,
            by: 'user (desktop)',
            action: 'verdict',
            detail: 'approve at stage user',
          },
          { at: now - 19 * M, by: lead, action: 'status', detail: 'active → done' },
        ],
      },
      // It comes after goal 1; the lead asks before it plans.
      {
        id: 5,
        title: 'Two-step sign-in',
        brief: 'A second step after the password, for the accounts that want one.',
        status: 'planning',
        after: [1],
        questions: [
          {
            id: 1,
            text: 'Who must use the second step?',
            options: ['Every account', 'Only the accounts that turn it on', 'Only admins'],
            recommended: 2,
            why: 'For every account, each one sets it up at its next sign-in; turned on by choice, it is one switch on the account page.',
            askedAt: now - 3 * M,
            askedBy: lead,
          },
          {
            id: 2,
            text: 'Which kinds of second step should it offer?',
            options: ['A code from an authenticator app', 'A code by email', 'A passkey'],
            multi: true,
            freeText: true,
            recommended: 1,
            why: 'Each kind is tasks of its own; a code by email needs the reset email’s sender first.',
            askedAt: now - 3 * M,
            askedBy: lead,
          },
        ],
        createdBy: 'user (desktop)',
        createdAt: now - 6 * M,
        updatedAt: now - 3 * M,
        history: [
          { at: now - 6 * M, by: 'user (desktop)', action: 'created' },
          { at: now - 6 * M, by: 'user (desktop)', action: 'comes after', detail: 'goal 1' },
          { at: now - 3 * M, by: lead, action: 'asked', detail: 'questions 1, 2' },
        ],
      },
      // Its work done; the Windows installer waits for a computer that is
      // off, and its final review with it.
      {
        id: 6,
        title: 'Dark mode on the account page',
        brief: 'The account page follows the dark mode the rest of the shop has.',
        status: 'active',
        base: GOAL6_BASE,
        review: {
          at: { stage: 'reviewer', reviewer: 'role', by: 'reviewer', round: 1 },
          state: 'open',
          base: GOAL6_BASE,
          head: GOAL6_HEAD,
          openedAt: now - 15 * M,
          gate: {
            run: 1,
            state: 'queued',
            cmd: 'npm run build',
            queuedAt: now - 15 * M,
            startedAt: now - 15 * M,
            commit: GOAL6_HEAD,
            steps: [
              {
                check: 'build',
                cmd: 'npm run build',
                state: 'passed',
                exit: 0,
                tail: '✓ 214 modules transformed.\n✓ built in 40.87s',
              },
              {
                check: 'installer',
                cmd: 'npm run package',
                state: 'queued',
                machine: DESKTOP_PC.machine,
                machineName: DESKTOP_PC.name,
                waits: { why: 'DESKTOP-PC is offline.', since: now - 14 * M },
              },
            ],
          },
        },
        createdBy: lead,
        createdAt: now - 32 * M,
        updatedAt: now - 14 * M,
        history: [
          { at: now - 32 * M, by: lead, action: 'created' },
          { at: now - 31 * M, by: 'user (desktop)', action: 'status', detail: 'planning → active' },
          {
            at: now - 14 * M,
            by: 'Mother Claude',
            action: 'checks',
            detail: 'run 1 waits for DESKTOP-PC: DESKTOP-PC is offline.',
          },
        ],
      },
    ]);
    this.decisions.set(team.id, [
      {
        at: now - 22 * M,
        by: lead,
        task: 2,
        goal: 1,
        decided: 'bcrypt with a cost of 10 for the password hashes',
        why: 'The newsletter service uses it already; argon2 needs a native module.',
        costIfWrong: 'Every password is hashed again at its next sign-in.',
      },
    ]);
    const task = (
      id: number,
      title: string,
      role: string,
      status: TaskStatus,
      over: Partial<TeamTask> = {},
    ): TeamTask => ({
      id,
      title,
      goal: '',
      role,
      priority: 2,
      status,
      escalations: 0,
      createdAt: now - (60 - id) * M,
      updatedAt: now - (30 - id) * M,
      createdBy: 'lead (lead)',
      history: [
        { at: now - (60 - id) * M, by: 'lead (lead)', action: 'created', detail: `for ${role}` },
      ],
      ...over,
    });
    const tasks: TeamTask[] = [
      task(1, 'Map the auth code', 'scout', 'done', {
        class: 'search',
        goalId: 1,
        deliverables: ['docs/notes/auth-map.md', 'docs/notes/auth-flow.png'],
        result: {
          summary: 'Auth lives in src/server/auth; sessions in a cookie.',
          delivered: [
            {
              path: 'docs/notes/auth-map.md',
              state: 'ok',
              bytes: 468,
              blob: '3b18e512dba79e4c8300dd08aeb37f8e728b8dad',
            },
            {
              path: 'docs/notes/auth-flow.png',
              state: 'ok',
              bytes: 99,
              blob: '9a71f81a4b4754b686fd37cbb3c72e068ef1fb6e',
            },
          ],
        },
        model: { model: 'haiku', effort: 'low' },
        modelReason: "the role's default",
      }),
      task(2, 'Login API', 'backend', 'review', {
        class: 'implement',
        priority: 1,
        goalId: 1,
        dependsOn: [1],
        goal: 'POST /api/login checks the password and sets the session cookie.',
        acceptance: ['Wrong password answers 401', 'Tests cover both cases'],
        files: ['src/server/auth/**'],
        work: { base: BASE, head: HEAD },
        start: { tip: BASE, from: BASE },
        gate: {
          run: 2,
          state: 'passed',
          cmd: 'npm test',
          queuedAt: now - 11 * M,
          startedAt: now - 11 * M,
          endedAt: now - 10 * M,
          commit: HEAD,
          exit: 0,
          tail: GATE_TAIL,
          failedBefore: 1,
        },
        review: { stage: 'reviewer', reviewer: 'role', by: 'reviewer', round: 2, child: 8 },
        verdicts: [
          {
            at: now - 18 * M,
            by: 'reviewer',
            stage: 'reviewer',
            round: 1,
            verdict: 'changes',
            spec: 'missing',
            summary: 'A wrong password answers 401; a locked account is not handled.',
            findings: [
              {
                severity: 'important',
                file: 'src/server/auth/login.ts',
                line: 42,
                text: 'A locked account answers 200 and gets the session cookie.',
              },
              {
                severity: 'minor',
                file: 'src/server/auth/login.test.ts',
                text: 'Its tests are named "should …"; the folder\'s others are not.',
              },
            ],
            cannotVerify: ['How the cookie behaves behind the proxy.'],
            head: ROUND_1,
          },
        ],
        result: {
          summary: 'Endpoint and tests; bcrypt for the hash.',
          branch: 'worktree-backend',
          changedFiles: ['src/server/auth/login.ts', 'src/server/auth/login.test.ts'],
          concerns: ['The session cookie is not marked Secure on http://localhost.'],
          evidence: [
            {
              cmd: 'npm test -- src/server/auth',
              exit: 0,
              tail: ' ✓ login.test.ts (6 tests) 41ms\n Test Files  1 passed (1)\n      Tests  6 passed (6)',
            },
            { cmd: 'npm run lint', exit: 0, tail: 'All files pass linting.' },
            { cmd: 'npm test', exit: 0, tail: GATE_TAIL, verified: true },
          ],
          gatePassed: true,
          acceptance: [
            { item: 1, status: 'passed', note: 'login.test.ts: "a wrong password answers 401"' },
            { item: 2, status: 'passed', note: 'npm test -- src/server/auth: 6 passed' },
          ],
          // Mother Claude's own read of its work: PATCHES.
          changed: {
            files: 4,
            added: 30,
            removed: 3,
            names: [
              'package.json',
              'src/server/auth/login.test.ts',
              'src/server/auth/login.ts',
              'src/server/auth/password.ts',
            ],
            outside: ['package.json'],
            outsideTotal: 1,
          },
        },
        model: { model: 'sonnet', effort: 'medium' },
      }),
      task(3, 'Login form', 'frontend', 'in_progress', {
        class: 'implement',
        priority: 1,
        goalId: 1,
        dependsOn: [1],
        goal: 'A form on /login that posts to /api/login and shows errors.',
        files: ['src/app/login/login.component.ts'],
        claimedBy: ids.frontend,
        startedAt: now - 20 * M,
        start: {
          tip: NEWEST,
          from: GOAL3_BASE,
          commands: [`git merge --ff-only ${NEWEST}`],
        },
        progress: [{ at: now - 8 * M, by: 'frontend', text: 'Form and validation drafted.' }],
        blocked: 'Should "remember me" keep the email address in the form too?',
        wait: { kind: 'need', need: 'decision', askUser: true },
        model: { model: 'sonnet', effort: 'medium' },
      }),
      task(4, 'Remember me', 'backend', 'todo', {
        priority: 2,
        class: 'implement',
        goalId: 1,
        dependsOn: [2],
        blocked: 'Waits for task 2 to be done.',
        wait: { kind: 'deps', on: [2] },
      }),
      task(5, 'Password reset email', 'backend', 'todo', {
        priority: 3,
        goalId: 2,
        blocked: 'Waits for the plan of goal 2 to be approved.',
        wait: { kind: 'goal', on: [2] },
      }),
      task(6, 'Rate-limit login attempts', 'backend', 'failed', {
        goalId: 1,
        result: { summary: 'The rate limiter needs Redis, which is not in this project.' },
        escalations: 1,
      }),
      task(7, 'Show how strong the password is', 'frontend', 'todo', {
        goalId: 1,
        parent: 3,
        proposedBy: 'frontend',
        createdBy: 'frontend (frontend)',
        goal: 'A bar under the password field: weak, fair or strong.',
        blocked: 'Proposed: waits for the lead or the user to accept it.',
        wait: { kind: 'proposal' },
      }),
      task(8, 'Review task 2: Login API', 'reviewer', 'in_progress', {
        class: 'review',
        priority: 1,
        goalId: 1,
        reviewOf: 2,
        createdBy: 'Mother Claude',
        goal: 'Review the work of task 2 (backend) at stage reviewer, round 2: its diff (task_diff), then your verdict (task_review). It looks at: Does the change do what its task asks, and nothing more? Then: is it well made?',
        claimedBy: ids.reviewer,
        startedAt: now - 9 * M,
        start: { tip: HEAD, from: ROUND_1, commands: [`git reset --hard ${HEAD}`] },
        // Its session stopped without a verdict: asked once, it went on.
        resultAskedAt: now - 3 * M,
        model: { model: 'opus', effort: 'high' },
      }),
      task(9, 'Where do sessions expire?', 'scout', 'review', {
        class: 'search',
        goalId: 1,
        goal: 'Find where a session ends today, and what clears its cookie.',
        work: { base: BASE, head: BASE },
        result: {
          summary:
            'Sessions end after 30 days (src/server/auth/session.ts, MAX_AGE); logout clears the cookie in src/server/auth/logout.ts. Nothing ends them earlier.',
        },
        // A search goes to the lead's stage alone (the reviewer's takes code).
        review: { stage: 'lead', reviewer: 'lead', round: 1 },
        model: { model: 'haiku', effort: 'low' },
      }),
      task(10, 'Sign out of every device', 'backend', 'done', {
        class: 'implement',
        goalId: 3,
        goal: 'POST /api/logout?everywhere=1 ends every session of the account.',
        work: { base: GOAL3_BASE, head: GOAL3_HEAD },
        endedAt: now - 17 * M,
        merge: { state: 'found', commit: GOAL3_HEAD, at: now - 15 * M },
        result: {
          summary: 'sessions.endAll, the query parameter and a test with two devices.',
          changedFiles: ['src/server/auth/logout.ts', 'src/server/auth/logout.test.ts'],
        },
        model: { model: 'sonnet', effort: 'medium' },
      }),
      task(11, 'Final review of goal 3: Sign out everywhere', 'reviewer', 'done', {
        class: 'review',
        priority: 1,
        goalId: 3,
        reviewOfGoal: 3,
        createdBy: 'Mother Claude',
        goal: 'Review the whole change of goal 3 at stage reviewer: does it do what the goal\'s brief asks, and is it right as a whole? Give your verdict with task_review {"goal": 3}.',
        endedAt: now - 7 * M,
        result: { summary: 'approve: every session of the account ends.' },
        model: { model: 'opus', effort: 'high' },
      }),
      task(12, 'Last sign-in on the account page', 'frontend', 'done', {
        class: 'implement',
        goalId: 4,
        endedAt: now - 28 * M,
        deliverables: ['docs/notes/account-page.mp4'],
        result: {
          summary: 'A line under the email: when, which browser, which city.',
          delivered: [
            {
              path: 'docs/notes/account-page.mp4',
              state: 'ok',
              bytes: 2166,
              blob: '6f1ed002ab5595859014ebf0951522d9f2c1a3b4',
            },
          ],
        },
        model: { model: 'sonnet', effort: 'medium' },
      }),
      task(13, 'The account page in dark mode', 'frontend', 'done', {
        class: 'implement',
        goalId: 6,
        work: { base: GOAL6_BASE, head: GOAL6_HEAD },
        endedAt: now - 17 * M,
        merge: { state: 'found', commit: GOAL6_HEAD, at: now - 16 * M },
        result: { summary: 'The page uses the theme’s colours; both modes were checked.' },
        model: { model: 'sonnet', effort: 'medium' },
      }),
      // Set aside: it waits for something the user does in another app.
      task(14, 'Send mail from our own domain', 'scout', 'in_progress', {
        class: 'implement',
        goalId: 1,
        goal: 'Sign-in mails come from storefront.example, not from the service’s own address.',
        claimedBy: ids.scout,
        startedAt: now - 7 * M,
        updatedAt: now - 2 * M,
        blocked: `Set aside until ${resetClock(now + 118 * M)}: ${ASIDE}`,
        wait: {
          kind: 'later',
          until: now + 118 * M,
          note: ASIDE,
          forUser: 'Confirm storefront.example at the mail service: https://mail.example/domains',
        },
        model: { model: 'haiku', effort: 'low' },
      }),
    ];
    this.teams.set(team.id, team);
    this.running.set(team.id, {
      ...structuredClone(sd),
      integration: team.integration,
      approvals: team.approvals,
    });
    this.gateSha.set(team.id, commandsSha(team));
    // The lead asks for a role nobody on the team plays.
    this.requests.set(team.id, [
      {
        id: 1,
        byRole: 'lead',
        role: role({
          id: 'docs',
          title: 'Docs writer',
          description: 'Keeps the user guide in step with what the team builds.',
          charter:
            'For each finished feature, write or update its page under docs/guide/: what it does and how to use it, a screenshot when it has a screen. Ask the lead when a behaviour is unclear; never change code.',
          paths: ['docs/guide/**'],
          permissionMode: 'acceptEdits',
          model: 'sonnet',
          effort: 'medium',
          worktree: true,
          classes: ['summarize'],
        }),
        why: 'Sign-in and the password reset change what people see, and nobody on the team keeps the guide current; the lead should not write it between plans.',
        createdAt: now - 3 * M,
      },
    ]);
    this.tasks.set(team.id, tasks);
    this.nextTask.set(team.id, 15);
    // A weekly routine for the backend, and a daily one turned off.
    const monday = nextTimes({ kind: 'weekly', days: [1], time: '09:00' }, now, 1)[0];
    this.routines.set(team.id, [
      {
        id: 'rt_0a1b2c3d4e5f',
        repeat: { kind: 'weekly', days: [1], time: '09:00' },
        task: {
          title: 'Update the dependencies',
          goal: 'Bump the patch and minor versions, run the tests, and note any major version that waits.',
          role: 'backend',
          priority: 3,
          class: 'implement',
        },
        skipIfOpen: true,
        enabled: true,
        nextAt: monday,
        last: {
          at: monday - 7 * 1440 * M + 20_000,
          due: monday - 7 * 1440 * M,
          outcome: 'filed',
          task: 7,
        },
        lastTask: 7,
        runs: 3,
        createdAt: now - 30 * 1440 * M,
        createdBy: 'Desktop',
      },
      {
        id: 'rt_9f8e7d6c5b4a',
        repeat: { kind: 'daily', time: '08:30' },
        task: { title: 'Read the overnight error reports', priority: 2 },
        skipIfOpen: false,
        enabled: false,
        last: { at: now - 26 * 60 * M, due: now - 27 * 60 * M, outcome: 'missed' },
        runs: 12,
        createdAt: now - 20 * 1440 * M,
        createdBy: 'Phone',
      },
    ]);
    const week = 7 * 1440 * M;
    this.routineRuns.set('rt_0a1b2c3d4e5f', [
      { at: monday - 3 * week + 20_000, due: monday - 3 * week, outcome: 'filed', task: 3 },
      { at: monday - 2 * week + 20_000, due: monday - 2 * week, outcome: 'skipped', task: 3 },
      { at: monday - week + 20_000, due: monday - week, outcome: 'filed', task: 7 },
    ]);
    team.routines = this.routineViewsOf(team.id);
    // What was done to the team itself, as its audit lines say.
    const done = (
      ago: number,
      by: string,
      action: string,
      over: Partial<ActivityEvent> = {},
    ): ActivityEvent => ({ at: now - ago, kind: 'team', by, action, facts: {}, ...over });
    this.teamEvents.set(team.id, [
      done(27 * 60 * M, 'Mother Claude', 'routine.run', {
        title: 'Read the overnight error reports',
        facts: { outcome: 'missed', routine: 'rt_9f8e7d6c5b4a' },
      }),
      done(45 * M, 'user (desktop)', 'start', { goal: 1 }),
      done(30 * M, 'user (desktop)', 'role.start', { role: 'frontend' }),
      done(14 * M, 'frontend', 'guard.deny', {
        role: 'frontend',
        facts: { tool: 'Edit', file: 'session.ts', session: ids.frontend },
      }),
      done(10 * M, 'Mother Claude', 'gate', {
        task: 2,
        facts: { state: 'passed', exit: 0, run: 2 },
      }),
      done(3 * M, 'lead (lead)', 'role.request', { role: 'docs', facts: { request: 1 } }),
    ]);
    this.recount(team);
    const said = (
      id: number,
      ago: number,
      from: string,
      to: string,
      text: string,
      over: Partial<TeamMessage> = {},
    ): TeamMessage => ({ id, at: now - ago * M, from, to, text, ...over });
    this.threads.set(team.id, [
      said(
        1,
        40,
        'lead',
        THREAD_ALL,
        'Plan for sign-in: the scout maps the auth code first, then the login API and the form go in parallel. Keep the session cookie as it is.',
      ),
      said(
        2,
        26,
        'frontend',
        'backend',
        'Which error body does POST /api/login answer for a wrong password? I show its message under the form.',
        { task: 3 },
      ),
      said(
        3,
        24,
        'backend',
        'frontend',
        '401 with {"error":{"code":"bad_credentials","message":"…"}}. Show the message as it is.',
        { task: 3 },
      ),
      said(
        4,
        15,
        THREAD_USER,
        'lead',
        'Use the email provider we already have for the newsletter (Postmark) for the reset email.',
        { task: 5, by: 'desktop' },
      ),
      said(
        5,
        12,
        'lead',
        'backend',
        'Task 5 uses Postmark, the key is in the vault. It starts once the plan of goal 2 is approved; do it after Remember me.',
        { task: 5, waiting: ['backend'] },
      ),
    ]);
    this.events.push(
      {
        at: now - 50 * M,
        sessionId: 'a1b2c3d4-0000-4000-8000-000000000001',
        event: 'TaskCreated',
        teammate: 'researcher',
        subject: 'Compare the three vendors',
      },
      {
        at: now - 20 * M,
        sessionId: 'a1b2c3d4-0000-4000-8000-000000000001',
        event: 'TeammateIdle',
        teammate: 'researcher',
      },
    );
  }
}

/** How the board's `blocked` text says a wait of Mother Claude's. */
function waitText(w: TaskWait): string {
  const named = (ids: number[]) =>
    ids.length === 1 ? `task ${ids[0]}` : `tasks ${ids.join(', ')}`;
  switch (w.kind) {
    case 'goal':
      return `Waits for the plan of goal ${w.on?.[0] ?? ''} to be approved.`;
    case 'after': {
      const ended = w.ended ?? [];
      const on = w.on ?? [];
      if (ended.length) {
        const open = on.filter((g) => !ended.includes(g));
        const also = open.length ? ` It waits for ${goalsCalled(open)} too.` : '';
        return `Cannot start: its goal comes after ${goalsCalled(ended)}, which ${ended.length === 1 ? 'was' : 'were'} cancelled (open ${ended.length === 1 ? 'it' : 'them'} again, or change what its goal comes after).${also}`;
      }
      return `Waits for ${goalsCalled(on)} to be done: its goal comes after ${on.length === 1 ? 'it' : 'them'}.`;
    }
    case 'deps':
      return w.ended?.length
        ? `Cannot start: ${named(w.ended)} ended without being done (reopen ${w.ended.length === 1 ? 'it' : 'them'}, or change dependsOn).`
        : `Waits for ${named(w.on ?? [])} to be done.`;
    case 'merge':
      return `Waits for the work of ${named(w.on ?? [])} to be merged.`;
    case 'team':
      return w.on?.length
        ? `With the ${w.team} team: its goal ${w.on[0]}.`
        : `Goes to the ${w.team} team next.`;
    case 'proposal':
      return 'Proposed: waits for the lead or the user to accept it.';
    default:
      return 'Waits.';
  }
}

/** Why a task that waits for Mother Claude cannot be unblocked by hand. */
function stillWaits(id: number, w: TaskWait): string {
  const named = (ids: number[]) =>
    ids.length === 1 ? `task ${ids[0]}` : `tasks ${ids.join(', ')}`;
  if (w.kind === 'goal') {
    return `Task ${id} waits for the plan of goal ${w.on?.[0] ?? ''} to be approved, and starts once it is; or give it another goal (goalId).`;
  }
  if (w.kind === 'after') {
    const on = w.on ?? [];
    const ended = w.ended ?? [];
    if (ended.length) {
      return `Task ${id} cannot start: its goal comes after ${goalsCalled(ended)}, which ${ended.length === 1 ? 'was' : 'were'} cancelled. Open ${ended.length === 1 ? 'it' : 'them'} again, or change what its goal comes after (team_goal after).`;
    }
    return `Task ${id} waits for ${goalsCalled(on)} to be done, as its goal comes after ${on.length === 1 ? 'it' : 'them'}, and starts once ${on.length === 1 ? 'it is' : 'they are'}; or change what its goal comes after (team_goal after).`;
  }
  if (w.kind === 'merge') {
    const on = w.on ?? [];
    return `Task ${id} waits for the work of ${named(on)} to be merged, and starts once it is: the lead merges it, or says it was merged as another commit or needs no merge (task_update with merged true on that task); or change what it depends on (dependsOn).`;
  }
  if (w.ended?.length) {
    return `Task ${id} cannot start: ${named(w.ended)} ended without being done. Reopen ${w.ended.length === 1 ? 'it' : 'them'}, or change what it depends on (dependsOn).`;
  }
  const on = w.on ?? [];
  return `Task ${id} waits for ${named(on)} to be done, and starts once ${on.length === 1 ? 'it is' : 'they are'}; or change what it depends on (dependsOn).`;
}

/** Why a goal may not come after what was asked: a conflict (a cancelled
 * goal) or a bad request. */
interface AfterRefusal {
  message: string;
  conflict: boolean;
}

function afterRefused(r: AfterRefusal): Response {
  return r.conflict ? fail(409, 'goal_conflict', r.message) : fail(422, 'invalid_goal', r.message);
}

/** Goals as the board's texts name them: "goal 3", "goals 3, 4". */
function goalsCalled(ids: readonly number[]): string {
  return ids.length === 1 ? `goal ${ids[0]}` : `goals ${ids.join(', ')}`;
}

/** The deliverables a task names, as the board keeps them, or why not
 * (`board::deliverables_of`). */
function deliverablesProblem(given: readonly string[]): string[] | string {
  const out: string[] = [];
  for (const raw of given) {
    let p = String(raw).trim();
    if (!p) continue;
    if (p.startsWith('./')) p = p.slice(2);
    if (p.includes('\\')) return `Deliverable "${p}": write it with / between folders.`;
    const parts = p.split('/');
    if (
      p.length > 300 ||
      p.startsWith('/') ||
      parts.some((x) => x === '' || x === '.' || x === '..' || x.toLowerCase() === '.git')
    ) {
      return `Deliverable "${p}" is no path in its role's folder: name a file relative to that folder, with / between folders (no .., no leading /, nothing in .git), at most 300 characters.`;
    }
    if (!out.includes(p)) out.push(p);
  }
  if (out.length > 10) {
    return 'A task names at most 10 files to deliver: split it, or name the ones its review needs.';
  }
  return out;
}

/** A ruling with each of its parts. */
function fullRuling(r: Ruling): boolean {
  return !!(r?.decided?.trim() && r.why?.trim() && r.costIfWrong?.trim());
}

/** `patch` (a JSON merge patch, RFC 7386) applied to `target`. */
function applyMergePatch(target: unknown, patch: unknown): unknown {
  if (!patch || typeof patch !== 'object' || Array.isArray(patch)) return patch;
  const out: Record<string, unknown> =
    target && typeof target === 'object' && !Array.isArray(target)
      ? { ...(target as Record<string, unknown>) }
      : {};
  for (const [k, v] of Object.entries(patch as Record<string, unknown>)) {
    if (v === null) delete out[k];
    else out[k] = applyMergePatch(out[k], v);
  }
  return out;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function fail(status: number, code: string, message: string): Response {
  return json({ error: { code, message } }, status);
}

/** A role session a pause holds here: ours, on this computer. */
const pausesHere = (r: RoleView) => !!r.sessionId && !r.foreign && !r.machine;

/** What `409 confirm_pause` shows of a role session that works: the first
 * one runs a step (and a background agent), the next waits for an answer. */
function demoPreview(r: RoleView, i: number): Record<string, unknown> {
  const base = {
    session: r.sessionId,
    name: r.sessionName,
    can: true,
    channel: 'owned',
    working: true,
    agents: [] as unknown[],
    workflows: [] as unknown[],
    shells: [] as unknown[],
    canStopBackground: true,
    scheduled: 0,
    queued: 0,
    confirm: true,
  };
  if (i % 2 === 0) {
    return {
      ...base,
      waiting: false,
      step: { tool: 'Bash', detail: 'npm test -- sign-in', since: Date.now() - 95_000, more: 0 },
      moment: 'afterStep',
      agents: [{ label: 'Check the password rules', since: Date.now() - 4 * 60_000 }],
      queued: 1,
    };
  }
  return { ...base, waiting: true, moment: 'now' };
}

/** A refusal whose error object carries more (`confirm_command`'s command
 * and its SHA-256). */
function failWith(
  status: number,
  code: string,
  message: string,
  extra: Record<string, unknown>,
): Response {
  return json({ error: { code, message, ...extra } }, status);
}

/** A stand-in for a command's SHA-256: 64 hex digits that are always the
 * same for the same text (the client only sends back what it was given). */
/** A routine's task with what only the board's own tasks take (a goal,
 * what it depends on, where it comes from): why it is refused. */
function notInRoutine(t: RoutineTask | undefined): string | null {
  const extra = Object.keys(t ?? {}).filter((k) => ['goalId', 'dependsOn', 'parent'].includes(k));
  return extra.length
    ? `A routine's task takes no ${extra.join(', ')}: they change on the board meanwhile.`
    : null;
}

/** What is wrong with a routine's times, as the server says it. */
function repeatProblem(r: Repeat | null, now: number): string | null {
  if (!r) return 'Choose when it runs.';
  if (r.kind === 'once' && r.at < now - M) return 'That time has passed: choose one ahead.';
  if (r.kind === 'weekly' && !r.days.length) return 'Choose at least one day of the week.';
  if (r.kind === 'cron' && r.expr.trim().split(/\s+/).length !== 5) {
    return 'A cron expression has five fields: minute, hour, day of month, month, day of week.';
  }
  return null;
}

/** The next `n` times of `r` after `now`, in this device's time (a cron
 * expression: every hour, roughly). */
function nextTimes(r: Repeat, now: number, n: number): number[] {
  if (r.kind === 'once') return [r.at];
  if (r.kind === 'cron') return Array.from({ length: n }, (_, i) => now + (i + 1) * 60 * M);
  const [h, mm] = r.time.split(':').map(Number);
  const days = r.kind === 'weekly' ? r.days : [0, 1, 2, 3, 4, 5, 6];
  const out: number[] = [];
  const d = new Date(now);
  d.setHours(h, mm, 0, 0);
  for (let i = 0; out.length < n && i < 400; i++) {
    if (d.getTime() > now && days.includes(d.getDay())) out.push(d.getTime());
    d.setDate(d.getDate() + 1);
  }
  return out;
}

/** The demo's Windows computer (`mock-machines`). */
const DESKTOP_PC = { machine: 'f'.repeat(32), name: 'DESKTOP-PC' };

/** Where a check that names a computer runs: a Windows one on DESKTOP-PC,
 * one for macOS here, any other on the computer it names. */
function placeOf(c: Check): { machine?: string; name: string } {
  const spec = (c.machine ?? '').trim();
  if (['os:windows', DESKTOP_PC.machine, 'desktop-pc'].includes(spec.toLowerCase())) {
    return DESKTOP_PC;
  }
  if (spec === 'os:macos') return { name: 'MacBook' };
  return { machine: spec, name: spec };
}

/** `TeamView.checkMachines`: where each check that names a computer runs. */
function placesOf(t: Pick<TeamTemplate, 'integration'>): CheckPlace[] | undefined {
  if (!runsGateUnasked(t)) return undefined;
  const of = checksOf(t.integration).filter((c) => !!c.machine && !!c.cmd);
  return of.length ? of.map((c) => ({ check: c.id, ...placeOf(c) })) : undefined;
}

/** The log of the check `q` names, when it ran on another computer. */
function logThere(g: GateRun, q?: URLSearchParams | null): LogPage | null {
  const s = g.steps?.find((x) => !!x.machine && x.check === q?.get('check'));
  if (!s) return null;
  const text = `PS> ${s.cmd}\n\n${s.tail ?? ''}\n`;
  return { from: 0, to: text.length, size: text.length, text, more: false };
}

/** Run `g` once `by` went on without computer `machine`; else why not. */
function withoutComputer(g: GateRun | undefined, machine: string, by: string): GateRun | string {
  const waits = (g?.steps ?? []).filter((s) => s.machine === machine && s.state === 'queued');
  if (!g || !waits.length) return 'None of these checks waits for that computer.';
  const now = Date.now();
  const steps = g.steps!.map((s): GateStep => {
    if (!waits.includes(s)) return s;
    const { waits: w, coming, ...rest } = s;
    return coming
      ? {
          ...rest,
          state: 'passed',
          exit: 0,
          endedAt: now,
          note: `its files stay on ${s.machineName}, as ${by} decided`,
        }
      : { ...rest, state: 'cancelled', endedAt: now, skippedBy: by, note: w?.why };
  });
  if (steps.some((s) => s.state === 'queued' || s.state === 'running')) return { ...g, steps };
  const without = steps.some((s) => s.skippedBy);
  return { ...g, steps, state: without ? 'cancelled' : 'passed', endedAt: now };
}

/** Where a team's checks run, as the server's confirmation says it
 * (`routes::where_checks_run`): the gate and a check on each finished
 * task, a `whole` one on a goal's whole change. */
function whereChecksRun(i: TeamTemplate['integration']): string {
  const gate = typeof i?.gate === 'string' && i.gate.trim() !== '';
  const listed = checksOf(i).filter((c) => typeof c.cmd === 'string' && c.cmd.trim() !== '');
  const perTask = gate || listed.some((c) => !c.whole);
  const whole = listed.some((c) => c.whole);
  if (perTask && whole) {
    return "in each worker's worktree after the tasks they check, and on each goal's whole change before its final review";
  }
  if (whole) return "on each goal's whole change before its final review, in a folder of its own";
  return "in each worker's worktree after the tasks they check";
}

/** The SHA-256 a team keeps of the commands Mother Claude runs for it
 * (`gate::commands_sha256`): of the one command alone, else of the list;
 * '' when it runs none. */
function commandsSha(t: Pick<TeamTemplate, 'integration'>): string {
  const cmds = checkCommands(t.integration).map((c) => c.cmd);
  if (!cmds.length) return '';
  const checks = checksOf(t.integration);
  if (checks.some((c) => !!c.machine || !!c.artifacts?.length)) {
    const of = checks.map((c) => [c.id, c.machine ? placeOf(c).machine : null, c.artifacts ?? []]);
    return fakeSha256(JSON.stringify([cmds, of]));
  }
  return fakeSha256(cmds.length === 1 ? cmds[0] : JSON.stringify(cmds));
}

function fakeSha256(text: string): string {
  let out = '';
  for (let seed = 0; seed < 8; seed++) {
    let h = 0x811c9dc5 ^ seed;
    for (let i = 0; i < text.length; i++) {
      h ^= text.charCodeAt(i);
      h = Math.imul(h, 0x01000193);
    }
    out += (h >>> 0).toString(16).padStart(8, '0');
  }
  return out;
}
