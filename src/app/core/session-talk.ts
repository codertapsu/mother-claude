// A session asking to read, message, ask or start another session through
// Mother Claude's `session_*` tools (docs/MCP.md "Sessions working
// together"): the approval card's input, read tolerantly, and its words.
// Between Claude and ChatGPT the card says whose words go to whom.

import { tr } from './i18n/i18n';

export type SessionTalkAction = 'list' | 'read' | 'send' | 'ask' | 'start' | 'picture';

/** What the card shows (`PendingItem.input` of a `session` card). */
export interface SessionTalkInput {
  action: SessionTalkAction;
  /** The session it reads, messages or asks (absent for a start). */
  session: string;
  sessionName: string;
  /** Its project, or the project a start runs in. */
  sessionProject: string;
  /** Its folder, or the folder a start runs in. */
  folder: string;
  /** The computer: this one or a paired one, by name. */
  computer: string;
  /** On this computer. */
  here: boolean;
  /** Running now (absent for a start). */
  live: boolean | null;
  status: string;
  permissionMode: string;
  /** The message, question or first prompt. */
  message: string;
  /** A read: how many messages, and whether with what its tools returned. */
  last: number | null;
  tools: boolean;
  /** A question whose answer comes by itself: the session does not wait. */
  later: boolean;
  /** The asking session's name. */
  from: string;
  /** The other session (or the started one) is a ChatGPT conversation. */
  toChatGpt: boolean;
  /** A ChatGPT conversation asks. */
  fromChatGpt: boolean;
}

const ACTIONS: readonly SessionTalkAction[] = ['list', 'read', 'send', 'ask', 'start', 'picture'];
const str = (v: unknown): string => (typeof v === 'string' ? v : '');

/** A session card's input (null: not one). */
export function sessionTalkInput(input: unknown): SessionTalkInput | null {
  if (!input || typeof input !== 'object') return null;
  const o = input as Record<string, unknown>;
  const action = ACTIONS.find((a) => a === o['action']);
  if (!action) return null;
  return {
    action,
    session: str(o['session']),
    sessionName: str(o['sessionName']) || str(o['session']).slice(0, 8),
    sessionProject: str(o['sessionProject']),
    folder: str(o['folder']),
    computer: str(o['computer']),
    here: o['here'] !== false,
    live: typeof o['live'] === 'boolean' ? o['live'] : null,
    status: str(o['status']),
    permissionMode: str(o['permissionMode']),
    message: str(o['message']),
    last: typeof o['last'] === 'number' ? o['last'] : null,
    tools: o['tools'] === true,
    later: o['later'] === true,
    from: str(o['from']),
    toChatGpt: o['assistant'] === 'chatgpt',
    fromChatGpt: o['fromAssistant'] === 'chatgpt',
  };
}

/** The card's heading: "Message the session “docs”?", "Ask the ChatGPT
 * conversation “launch” on DESKTOP-PC?". */
export function sessionTalkHeading(v: SessionTalkInput): string {
  const computer = v.computer;
  const session = v.toChatGpt
    ? tr('the ChatGPT conversation “{name}”', { name: v.sessionName })
    : tr('the session “{name}”', { name: v.sessionName });
  switch (v.action) {
    case 'list':
      return tr('Show ChatGPT which sessions you have?');
    case 'picture':
      return v.here
        ? tr('Have ChatGPT make a picture?')
        : tr('Have ChatGPT on {computer} make a picture?', { computer });
    case 'read':
      return v.here
        ? tr('Read {session}?', { session })
        : tr('Read {session} on {computer}?', { session, computer });
    case 'send':
      return v.here
        ? tr('Message {session}?', { session })
        : tr('Message {session} on {computer}?', { session, computer });
    case 'ask':
      return v.here
        ? tr('Ask {session}?', { session })
        : tr('Ask {session} on {computer}?', { session, computer });
    default: {
      const project = v.sessionProject || tr('a project');
      if (v.toChatGpt) {
        return v.here
          ? tr('Start a ChatGPT conversation in {project}?', { project })
          : tr('Start a ChatGPT conversation in {project} on {computer}?', { project, computer });
      }
      return v.here
        ? tr('Start a session in {project}?', { project })
        : tr('Start a session in {project} on {computer}?', { project, computer });
    }
  }
}

/** Between Claude and ChatGPT: which words go to the other one's company
 * (`mcp::sessions::approve` `leaves`); '' for two of one kind. */
export function sessionTalkLeaves(v: SessionTalkInput): string {
  if (v.action === 'list') return tr('Their names go to ChatGPT (OpenAI).');
  if (v.toChatGpt === v.fromChatGpt) return '';
  if (v.action === 'read') {
    return v.fromChatGpt
      ? tr('What was said there goes to ChatGPT (OpenAI).')
      : tr('What was said there goes to Claude (Anthropic).');
  }
  if (v.action === 'send' && v.fromChatGpt) {
    return tr('What ChatGPT says goes to Claude (Anthropic).');
  }
  return v.fromChatGpt
    ? tr('What Claude says there goes to ChatGPT (OpenAI).')
    : tr('It goes to ChatGPT (OpenAI).');
}

/** The server's title of a session card (`mcp::sessions::approve::title`)
 * in the language shown; `null` when it is not one. */
export function sessionTalkTitle(title: string): string | null {
  if (title === 'See which sessions you have') {
    return sessionTalkHeading({ ...EMPTY, action: 'list' });
  }
  const picture = /^Make a picture with ChatGPT(?: on (.+))?$/s.exec(title);
  if (picture) {
    const computer = picture[1] ?? '';
    return sessionTalkHeading({ ...EMPTY, action: 'picture', computer, here: !computer });
  }
  const m = /^(Read|Message|Ask) the (session|ChatGPT conversation) “(.*)”(?: on (.+))?$/s.exec(
    title,
  );
  if (m) {
    return sessionTalkHeading({
      ...EMPTY,
      action: m[1] === 'Read' ? 'read' : m[1] === 'Message' ? 'send' : 'ask',
      toChatGpt: m[2] !== 'session',
      sessionName: m[3],
      computer: m[4] ?? '',
      here: !m[4],
    });
  }
  const s = /^Start a (session|ChatGPT conversation) in (.+?)(?: on (.+))?$/s.exec(title);
  if (s) {
    return sessionTalkHeading({
      ...EMPTY,
      action: 'start',
      toChatGpt: s[1] !== 'session',
      sessionProject: s[2],
      computer: s[3] ?? '',
      here: !s[3],
    });
  }
  return null;
}

const EMPTY: SessionTalkInput = {
  action: 'read',
  session: '',
  sessionName: '',
  sessionProject: '',
  folder: '',
  computer: '',
  here: true,
  live: null,
  status: '',
  permissionMode: '',
  message: '',
  last: null,
  tools: false,
  later: false,
  from: '',
  toChatGpt: false,
  fromChatGpt: false,
};

/** The sentence a detail begins with when words leave for the other one's
 * company, and what follows it. */
const LEAVES =
  /^(It goes to ChatGPT \(OpenAI\)\.|What Claude says there goes to ChatGPT \(OpenAI\)\.|What ChatGPT says goes to Claude \(Anthropic\)\.|What was said there goes to (?:ChatGPT \(OpenAI\)|Claude \(Anthropic\))\.|Their names go to ChatGPT \(OpenAI\)\.) (.*)$/s;

/** The server's detail of a session card in the language shown; any other
 * text as it came. */
export function sessionTalkDetail(detail: string): string {
  const leaves = LEAVES.exec(detail);
  if (leaves) return `${tr(leaves[1])} ${sessionTalkDetail(leaves[2])}`;
  const list =
    /^“(.*)” wants to see your sessions: their names, projects and computers, and whether they run\.$/s.exec(
      detail,
    );
  if (list) {
    return tr(
      '“{from}” wants to see your sessions: their names, projects and computers, and whether they run.',
      { from: list[1] },
    );
  }
  const read =
    /^“(.*)” wants to read its last (\d+) messages(, with what its tools did and returned)?\.$/s.exec(
      detail,
    );
  if (read) {
    const what = { from: read[1], n: +read[2] };
    return read[3]
      ? tr(
          '“{from}” wants to read its last {n} messages, with what its tools did and returned.',
          what,
        )
      : tr('“{from}” wants to read its last {n} messages.', what);
  }
  const send = /^“(.*)” sends: (.*)$/s.exec(detail);
  if (send) return tr('“{from}” sends: {text}', { from: send[1], text: send[2] });
  const picture = /^“(.*)” asks for: (.*)$/s.exec(detail);
  if (picture) return tr('“{from}” asks for: {text}', { from: picture[1], text: picture[2] });
  const ask = /^“(.*)” asks, and waits for the answer: (.*)$/s.exec(detail);
  if (ask)
    return tr('“{from}” asks, and waits for the answer: {text}', { from: ask[1], text: ask[2] });
  const later = /^“(.*)” asks, and gets the answer later: (.*)$/s.exec(detail);
  if (later)
    return tr('“{from}” asks, and gets the answer later: {text}', {
      from: later[1],
      text: later[2],
    });
  const start = /^“(.*)” starts it in (.+?) with: (.*)$/s.exec(detail);
  if (start) {
    return tr('“{from}” starts it in {folder} with: {text}', {
      from: start[1],
      folder: start[2],
      text: start[3],
    });
  }
  return detail;
}

/** Whether a permission mode runs without prompts (what it is told runs
 * with nobody approving it). */
export function runsUnapproved(mode: string): boolean {
  return mode === 'bypassPermissions' || mode === 'dontAsk';
}
