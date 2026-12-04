import { tr } from '../core/i18n/i18n';
import { SessionPaused } from '../core/models';
import { windowText } from '../core/usage-guard';
import { formatCountdown, formatDuration, resetClock } from './util';

/**
 * How a paused session is spoken of (`claude::usage_guard`): near a plan
 * limit (Settings › Usage limits) or paused by hand (*Pause…*). Its marker
 * in lists, and the sentences its page and the tooltips say. Every helper
 * reads the session summary's `paused` (`sessionPaused`); the banner and
 * Settings turn a pause's entry into the same shape (`pausedOf`).
 */

/** The marker: "Pausing…", "Paused until 21:11", or "Paused" while it
 * waits for someone to resume it. */
export function pausedLabel(p: SessionPaused, now: number): string {
  if (p.state === 'pausing') return tr('Pausing…');
  if (p.resumeAt) return tr('Paused until {time}', { time: resetClock(p.resumeAt, now) });
  return tr('Paused');
}

/** Why it is paused and when it goes on, in two short sentences (a card's
 * tooltip). */
export function pausedDetail(p: SessionPaused, now: number): string {
  const tried = p.error && !p.kept ? ` ${lastResume(p.error)}` : '';
  return detailText(p, now) + tried;
}

function detailText(p: SessionPaused, now: number): string {
  if (p.kind === 'manual') return manualText(p, now);
  if (p.state === 'held') {
    const first = tr(
      'Its scheduled run waits: Mother Claude paused this account at {pct} % of {window}.',
      limitWords(p),
    );
    return `${first} ${runWaits(p, now)}`;
  }
  const first = tr('Mother Claude paused it at {pct} % of {window}.', limitWords(p));
  const when = p.resumeAt
    ? tr('It resumes at {time} (in {left}).', at(p.resumeAt, now))
    : tr('It waits until you resume it.');
  return `${first} ${when}`;
}

/** `pausedDetail` for the session page's line, beside `pausedWhat`: for a
 * held run, why and until when, without saying twice that a run waits. */
export function pausedWhy(p: SessionPaused, now: number): string {
  if (p.kind === 'manual' || p.state !== 'held') return pausedDetail(p, now);
  const first = tr('Mother Claude paused this account at {pct} % of {window}.', limitWords(p));
  const tried = p.error ? ` ${lastResume(p.error)}` : '';
  return `${first} ${runWaits(p, now)}${tried}`;
}

/** What stopped, or which run waits, then the messages it holds ('' while
 * it pauses with none, or when nothing stopped: it was between turns). */
export function pausedWhat(p: SessionPaused, now: number): string {
  return [stoppedWhat(p, now), heldText(p.messages ?? 0)].filter(Boolean).join(' ');
}

/** The messages queued behind its turn that the pause holds (they go to
 * it when it goes on). */
function heldText(n: number): string {
  if (n <= 0) return '';
  return n === 1
    ? tr('A message sent to it waits until it goes on.')
    : tr('{n} messages sent to it wait until it goes on.', { n });
}

function stoppedWhat(p: SessionPaused, now: number): string {
  if (p.state === 'pausing') return '';
  if (p.state === 'held') {
    const time = p.runAt ? resetClock(p.runAt, now) : '';
    if (p.run && time) return tr('Its scheduled run “{run}” ({time}) waits.', { run: p.run, time });
    if (p.run) return tr('Its scheduled run “{run}” waits.', { run: p.run });
    return tr('Its scheduled run waits.');
  }
  const doing = p.doing ?? [];
  if (doing.length) return tr('Stopped: {what}.', { what: doing.map(doingText).join(', ') });
  if (p.state === 'stopped') return tr('Its work was stopped.');
  return p.kind === 'manual' && !p.kept ? tr('Nothing was running: it waits between turns.') : '';
}

/** One thing a pause stopped, as the server words it for the session
 * (English), in the page's language. */
export function doingText(d: string): string {
  if (d === 'the turn it was working on') return tr('the turn it was working on');
  if (/^the turn (its|a) scheduled run/.test(d)) return tr('the turn its scheduled run started');
  if (d.startsWith('a turn that started by itself while it was paused')) {
    return tr('a turn that started by itself while it was paused');
  }
  const cut = /^the turn it was working on, cut off in the middle of its step “(.*)”/.exec(d);
  if (cut) return tr('the turn it was working on, cut off during “{step}”', { step: cut[1] });
  const named = /^(Agent|Workflow) “(.*)”$/.exec(d);
  if (named) {
    return named[1] === 'Agent'
      ? tr('agent “{name}”', { name: named[2] })
      : tr('workflow “{name}”', { name: named[2] });
  }
  return d;
}

/** A pause by hand: pausing (what it waits for), or paused (by whom). */
function manualText(p: SessionPaused, now: number): string {
  if (p.state === 'pausing') {
    if (p.nextTool) return tr('Pausing: it stops at its next tool call.');
    if (p.step) {
      const running = p.stepSince ? formatDuration(Math.max(0, now - p.stepSince)) : '';
      return running
        ? tr('Pausing: it stops once its step “{step}” is done (running for {time}).', {
            step: p.step,
            time: running,
          })
        : tr('Pausing: it stops once its step “{step}” is done.', { step: p.step });
    }
    return tr('Pausing: it stops in a moment.');
  }
  const first = p.kept
    ? p.error
      ? tr('Mother Claude couldn’t reach it to resume it: {why}', { why: sentence(p.error) })
      : tr('Mother Claude couldn’t reach it to resume it.')
    : p.by
      ? tr('You paused it ({by}).', { by: p.by })
      : tr('You paused it.');
  return `${first} ${tr('It waits until you resume it.')}`;
}

/** A pause whose last resume reached nothing (it holds the session again,
 * with everything): why. */
function lastResume(why: string): string {
  return tr('Its last resume couldn’t reach it: {why}', { why: sentence(why) });
}

/** The server's reason, ending as a sentence does. */
function sentence(why: string): string {
  const t = why.trim();
  return /[.!?…]$/.test(t) ? t : `${t}.`;
}

function limitWords(p: SessionPaused): { pct: number; window: string } {
  return { pct: Math.round(p.pct ?? 0), window: windowText(p.window ?? '', p.label ?? '') };
}

function runWaits(p: SessionPaused, now: number): string {
  return p.resumeAt
    ? tr('The run waits until {time} (in {left}).', at(p.resumeAt, now))
    : tr('It waits until you resume it.');
}

function at(ms: number, now: number): { time: string; left: string } {
  return { time: resetClock(ms, now), left: formatCountdown(ms - now) };
}
