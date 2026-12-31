# Using your browser from Claude Code

Mother Claude can let Claude Code sessions work in **your own browser** —
signed in as you, with your cookies and extensions — through the Mother
Claude browser extension. Every session gets its own tab group — in as
many browsers and windows as it works in, private (incognito, InPrivate)
windows too — every site is off until you open it, the risky steps wait
for your approval (on the Mac, on a phone you allowed, or in the
extension's side panel), and **Stop** in the extension ends a session's
browsing at once, in every browser.

It complements Claude Code's own *Claude in Chrome* (`claude --chrome`): this
one works for every account kind (token accounts, API keys), for the
sessions Mother Claude starts, in `bypassPermissions` sessions (Mother
Claude's approvals still apply), and entirely on this computer.

A **ChatGPT conversation** of Mother Claude's works in it the same way, by the
same site modes, approvals and Stop ([CHATGPT.md](CHATGPT.md)); the ChatGPT
app's own browser stays off in those. Where this page says a session, it means
both.

- The extension's side (building, loading, the side panel, its options):
  [BROWSER-EXTENSION.md](BROWSER-EXTENSION.md).
- The wire protocol between the two: [BROWSER-PROTOCOL.md](BROWSER-PROTOCOL.md).
- The design and its reasons: [PLAN-BROWSER-AND-TEAMS.md](PLAN-BROWSER-AND-TEAMS.md) §5, §10.

## 1. Install the extension

The extension is not in a store yet: download
`mother-claude-chrome-<version>.zip` from the
[release](https://github.com/codertapsu/mother-claude/releases) (under
**Assets**) and unzip it in a folder you will keep, or build it yourself (see
[BROWSER-EXTENSION.md](BROWSER-EXTENSION.md)).

1. Open `chrome://extensions` (Edge: `edge://extensions`, Brave:
   `brave://extensions`).
2. Turn on **Developer mode**.
3. **Load unpacked** and choose the unzipped folder.

Chrome, Edge, Brave and Chromium (version 116 or later) work; each browser
pairs on its own. Firefox and Safari are not supported yet.

## 2. Pair it

1. In Mother Claude open **Browser** (on a phone, *More ›
   Browser*) and choose **Pair a browser**. A code like
   `K7QD-8F3B` appears; it works once, for 5 minutes.
2. In the extension's options page type the code. It connects to
   `ws://127.0.0.1:6725/ws/browser` (the port Mother Claude listens on; change
   it in the options if you changed `MOTHER_CLAUDE_PORT`).
3. The browser appears under **Browsers** as *connected*.

Pairing is done on the Mac (or on a phone you granted dangerous actions).
The extension keeps its own token (`mcx_…`); Mother Claude keeps only its
SHA-256, and the token works only from the extension that paired (its id is
pinned). To remove a browser, use the bin next to it: its connection closes
at once and the extension forgets the token.

The channel is this computer only: Mother Claude refuses a connection from
another computer, through any proxy or tunnel (including a raw TCP tunnel
pointing at its port), and from anything but a Chrome extension.

## 3. How sessions use it

Sessions call the `browser_*` tools of Mother Claude's MCP server (through
the Mother Claude plugin, or the server Mother Claude gives the sessions it
starts): `browser_navigate`, `browser_snapshot`, `browser_click`,
`browser_type`, `browser_fill_form`, `browser_screenshot`, … A session's
first browser call opens its **lease** in a browser: a tab group, titled
after the session and coloured. The session acts only in its groups' tabs
(and in the active tab of a window only when you granted the extension that
tab). The lease stays however long the session goes without a browser
action — idle, busy with something else, or even ended (continued later, it
keeps its tabs) — until you disconnect it (Stop, or closing its group),
close the browser, or quit Mother Claude. If the extension loses its
connection for a moment, the session waits for it to come back.

**Several browsers.** A session can work in several browsers at once —
Chrome and Edge, say — with a lease in each: `browser_tabs` `open` with
`browser` (a paired browser's name, a word of it, or its id) opens a tab
there. With none named, a session's first tab goes to the browser you used
most recently, unless you pin one (*Use for new sessions*); after that,
an action without a `tabId` goes to the browser it worked in last (where it
opened, selected or was given a tab), and one with a `tabId` to that tab's
browser. Tab ids are the session's own: one number never names tabs in two
browsers. `browser_tabs` lists the tabs of every browser it works in, each
with its browser, and the paired browsers (connected, private windows
allowed, the one it works in now). Within a browser a lease has a group in
each window it uses; a tab never moves from one window to another. Closing
a window (or a whole browser) ends only what was there: the session's tabs
elsewhere stay, and it is no Stop.

**Private windows.** `browser_tabs` `open` with `private: true` opens the
tab in a private window — Chrome's Incognito, Edge's InPrivate, Brave's
private window — in the session's group there, with that window's own
cookies: nothing you are signed in to elsewhere. A tab opened without
`private` goes to the kind of window the session's active tab is in. The
extension works in private windows only where you let it: on its details
page (`chrome://extensions` › Mother Claude › **Details**) turn on **Allow
in Incognito** (Edge: **Allow in InPrivate**); until then the tool answers
`private_not_allowed` with those steps, and the browser's row on
**Browser** says *private windows allowed* once it is on. Sites keep their
modes there, and an approval card says when its tab is in a private
window. Needs extension 0.1.6 or later.

**Several sites at once.** A session can keep many tabs in its group — one
site in each, or several pages of one — and name the tab in any tool
(`tabId`). `browser_tabs` with `urls` opens up to ten sites at once, in
background tabs. Each tab runs one action at a time; actions in different
tabs run side by side, and each site keeps its own mode.

**Rich editors.** Facebook, Notion, Slack and many others write in an editor
of their own instead of a plain field. Extension 0.1.7 types a line there key
by key and pastes a longer text; when the editor made something else of it,
the session is told what it holds. A new line in a text never presses
*Enter*, which on many pages would send it: only `submit` does. Only the part
that was named is read, cleared and written, since a page may keep a whole
document in one editor. When a menu or a dialog takes the focus, or you press
Stop, the rest is not typed and nothing is sent.

**Beyond the page.** What a person would look at in the browser's developer
tools, sessions can too:

- `browser_network`: the requests the tab made (method, address, status,
  type, size, time; one request in full with its headers and, when asked,
  its bodies; WebSocket messages). Recording starts with the session's first
  action in the tab and keeps the last 500 requests, across page loads.
- `browser_cookies`: the cookies sent to the page — names, domains, expiry and
  flags (`HttpOnly` ones too) — and, when you approve it, their values; set
  or delete one of the site's own; or **export** their values to a file for
  a program on this computer, which the session never reads (§6).
- `browser_storage`: the site's local and session storage (keys and sizes;
  values when you approve it; set, remove, clear) and its IndexedDB
  databases, stores and records (read only).
- `browser_drag`: drag and drop (cards, list items, sliders, drop zones).

### Connect a session from the browser

The other way round: from the extension's side panel you choose a session
that is already running and give it the tab you are on (**Work here with a
session**). The desktop opens that session's lease in this browser (its
leases in other browsers stay; this one becomes where its actions without a
`tabId` go), lifting a Stop of it, and the extension puts your tab into its
group in that tab's own window — a private one too — as its active tab. What you write then reaches the
session through whatever reaches it (`routes::control::deliver_message`, as
the dashboard's composer): an owned session's stream, the hooks relay for a
foreign one (when it is idle, or at its next step), or its tmux pane. The
session keeps its conversation; nothing new starts.

- The message is your words plus your tab's **site** (its origin) and what
  the session may do there; never the page's title, path or query, which
  the page sets and which would reach the model as your own words.
- A session running in `bypassPermissions` gets the tab, but is told what to
  do from the desktop only (`needs_desktop`). Nor does a ChatGPT conversation
  hear anything from here while Claude goes on with it, its plan being used up
  (`used_up`). What OpenAI refuses of a message from here goes on with a Claude
  that asks before it runs anything (*Accept edits*), or waits where Claude has
  the conversation without permission prompts already.
- The list says which sessions have the browser tools (listed or called them
  since they started, kept in `mcp-sessions.json`) and which Mother Claude
  can send messages.
- Each connect and message is an audit line (`browser.session.connect`,
  `browser.session.tell`, never the text) and a notice on the desktop.

## 4. Site modes

Every site has a mode, set on the Browser page or in the extension's side
panel:

| Mode | Sessions may |
|---|---|
| **Off** (the default) | nothing: not open it, not see its title |
| **Read** | open it, read it (snapshots, text, find, screenshots, the console, network requests, cookie and storage names), scroll, wait |
| **Act** | also click, type, fill forms, press keys, drag, answer dialogs, upload, run scripts, change cookies and storage — the risky ones still ask you |

A mode belongs to an origin (`https://github.com`, `http://localhost:3000`;
the port counts, `https` and `http` are different sites). A wildcard such as
`https://*.example.com` covers every subdomain (not `example.com` itself).
**Every other site** (`*`) is the mode of all the rest. A site's own entry
wins over a wildcard, and the longest wildcard over a shorter one.

Letting sessions act on **every** site, on a wildcard, or on a sensitive site
is set on the Mac (or a phone holding the dangerous grant); the side panel
and other phones can set ordinary sites only.

### Sensitive sites

A built-in list of banking, payment and sign-in sites stays **off** whatever
*Every other site* or a wildcard says, until you give one its own mode — and
opening one, or acting on one, always asks you first. The list (domain and
its subdomains):

- **Payment**: paypal.com, venmo.com, stripe.com, squareup.com, wise.com,
  revolut.com, klarna.com, pay.google.com, payments.google.com, coinbase.com,
  binance.com, kraken.com
- **Banking**: chase.com, bankofamerica.com, wellsfargo.com, citi.com,
  capitalone.com, usbank.com, americanexpress.com, discover.com, schwab.com,
  fidelity.com, vanguard.com, robinhood.com, hsbc.com, hsbc.co.uk,
  barclays.co.uk, lloydsbank.com, natwest.com, santander.com, ing.com,
  monzo.com, n26.com, chime.com
- **Sign-in**: accounts.google.com, myaccount.google.com,
  login.microsoftonline.com, login.live.com, account.microsoft.com,
  appleid.apple.com, idmsa.apple.com, account.apple.com, okta.com, auth0.com,
  login.yahoo.com, 1password.com, bitwarden.com, lastpass.com

## 5. Approvals

Mother Claude decides — on the Mac, whatever the model asks and whatever the
page says — which browser actions wait for you:

- opening a sensitive site, and any action on one;
- filling or submitting a form on a page with password, card or one-time-code
  fields (typing *into* such a field is never allowed: see §6);
- `browser_eval` (a script in the page);
- `browser_upload` (files from this computer);
- on a **social site**, whatever publishes or sends something in your name:
  pressing *Publish*, *Post*, *Share*, *Schedule* or *Send* (in the languages
  people use these sites in most), *Enter* in a comment or a message or in a
  field whose form has such a button, submitting a form. While a text is
  written there or a file was handed over, *Comment*, *Reply*, *Submit* or
  *Save* too, and any button Mother Claude cannot tell (one without a name, in
  a language whose words it does not know all). The card shows what is written on the page, field by
  field, and that is what goes out: when that or the button changed while you
  decided, nothing is pressed. Writing, adding pictures and looking around ask
  nothing;
- reading cookie or storage **values** (exporting cookies to a file too),
  and every change to cookies or storage (they can hold your sign-in);
- more than the per-minute limit of actions on one site (30 by default: a
  session stuck in a loop);
- any session's action in a browser where you pressed Stop for another
  session less than a minute ago.

An approval is a card like any other approval in Mother Claude: in the
Inbox, on the session's page, on the Browser page — and in the extension's
side panel. The first answer wins. A phone can approve only when you granted
it dangerous actions (Phone & devices › Paired devices); any
device can deny. Nobody answering within 5 minutes counts as no. Every
approval allowed in the side panel also shows a notice on the Mac.

Social sites are facebook.com (Meta Business Suite included), messenger.com,
instagram.com, threads.net, threads.com, x.com, twitter.com, linkedin.com,
tiktok.com, youtube.com, reddit.com, pinterest.com and zalo.me.

**Always allow** on a card adds a standing grant ("sessions may run scripts
on `http://localhost:3000`"): it skips that one kind of approval on that one
site from then on. Grants are listed under *Always allowed*, where any of
your devices can remove them; adding one needs the Mac (or a granted phone).
The Stop rule has no grant.

## 6. Secrets

- A model never types into a password, card number, security code,
  one-time-code or other secret field: Mother Claude refuses, and tells the
  session to ask you to type it yourself.
- Values of those fields show as `«redacted»` in what a session reads; Mother
  Claude redacts again what the extension sends (private keys, well-known
  token formats, bearer credentials, `password=…` pairs), before a model sees
  it.
- Cookie and storage **values** reach a session only when you approve it
  (or allowed "read or change cookies and site storage" on that site for
  good); names, sizes and flags need no approval. Even then, well-known token
  formats stay `«redacted»`.
- **Cookies for another program.** When a program on this computer needs
  your sign-in to a site (a downloader that takes a `cookies.txt`, for
  example), a session can have Mother Claude write that site's cookie values
  (all of them, or the ones it names) to a private file and give the program
  its path: `browser_cookies` with `export`. The session gets the path, the
  cookies' names and expiry, and the names that are not set, never a value.
  It asks you first, as reading values does. The file is in Mother Claude's
  own data folder (`exports/`, readable only by you, never uploaded); the
  program deletes it after reading it, and Mother Claude deletes it after 10
  minutes, and any left when it starts. The format is Netscape's
  `cookies.txt` (`HttpOnly` cookies marked `#HttpOnly_`, as curl and yt-dlp
  write them) or JSON.
- In network requests, credential headers (`Authorization`, `Cookie`,
  `Set-Cookie`, API keys, CSRF and session tokens) always show as
  `«redacted»`; bodies, addresses and values are redacted like page text.
- A script (`browser_eval`) could read anything the page can, which is why
  every script asks first (unless you allowed scripts on that site for good);
  the card says when one mentions cookies, storage or credentials.
- Screenshots show what is on screen (password fields show dots); turn them
  off under *Options* on the Browser page if you prefer.

## 7. Stop

**Stop** in the extension's side panel (or closing the session's last tab
group: ungrouping it or closing its tabs, not closing its window) ends that
session's browsing at once, in every browser it works in: the action in
flight fails, its approvals go, its groups are ungrouped (your tabs stay
open), and its browser actions are refused for a minute — the model is told
you stopped it and not to retry on its own. *Resume* on the Browser page,
or in the side panel, lifts that early (a Resume from the side panel shows
a notice on the desktop). During that minute any **other** session acting
in a browser the stopped one worked in needs your approval.

The Browser page has a **Stop** button for each session too (one row per
session, listing every browser it works in), and so has the sheet of a
session's tabs on its page (below).

### Which tabs a session has

A session's page shows, once it used the browser, a chip in its header row:
the colour of its tab group in the browser it works in now and how many
tabs it has in all of them, with an eye when some are in private windows
(dashed while that browser is not connected; *Browser stopped* during a
Stop; its tooltip names every browser). The session list's summaries carry
the same (`SessionSummary.browser`: `browser`, `others`, `tabs`,
`privateTabs`, rebuilt with every summary). Tapping it opens the tabs by
browser (`GET /api/sessions/{id}/browser`, `extension::session_view`):
whether each browser is connected and its last action, then each tab's
title and address — its origin and path, never a query string or a
fragment, which can carry a token — *private window* where it is one, the
one it acts in marked, with **Stop** (or **Resume**) for this computer's
sessions. The list reads again on every
browser frame, and a tab that navigates or closes sends one (`tab.updated`,
`tab.closed`). Another computer's session is read through its proxy with
the **See** permission it gave this one (`peer_route_grant`), and stopped
there.

## 8. Uploads

`browser_upload` reads files only from the session's project folder or a
folder you added under *Browser › Options › Folders sessions may
upload files from*
(adding one needs the Mac; a folder covers its subfolders). Never from a
Claude Code configuration folder, Mother Claude's own data, `~/.ssh`, shell
startup files or git hooks, and never a file that usually holds secrets
(`.env`, keys, `.npmrc`, `.netrc`, credentials files): upload those
yourself. At most 10 files at a time, and every upload asks first (unless
you allowed uploads to that site for good); the card says how much.

- **Up to 5 MB in all**, Mother Claude sends the files' contents to the page
  (a drop zone works too).
- **Larger files** (a video: up to 4 GB each) go by path. Mother Claude
  checks them as above and gives the extension only their paths; Chrome
  reads them from this computer itself as the page uploads them, so nothing
  large passes through Mother Claude or the session. They go into a file
  input only, and need extension 0.1.5 or later with Chrome's **Allow access
  to file URLs** on for it (chrome://extensions → Mother Claude → Details;
  Chrome restarts the extension when you change it). The page uploads at
  its own pace afterwards, and the session follows its progress.
- **A button that opens the file dialog** (*Add photo/video*) works as well,
  with extension 0.1.7 and its **Debugger** permission: the extension presses
  it, keeps the system's dialog shut and gives the page the files.

## 9. What is recorded

- **Activity** (the Browser page, per session): what each session did — the
  tool, the site and path (never the query string), the outcome, how long it
  took, whether you approved it. Never what it typed or read. Kept in memory
  (the last 500 actions).
- **Audit** (`audit.jsonl` in Mother Claude's data folder, with the rest of
  its audit): one line per browser action, approval, pairing, removal, site
  mode, grant, Stop and resume — who, from where, the session, the site, the
  action, the outcome. Never values, page content or tokens.
- **Cookie exports** (§6): files in `exports/` in Mother Claude's data folder
  that live for at most 10 minutes; the audit line names the site and the
  cookies, never a value.
- **Settings** (`browser-settings.json`: site modes, grants, settings) and
  **paired browsers** (`browsers.json`: names, versions, the pinned extension
  id, token hashes), both private (0600) in Mother Claude's data folder.
  Nothing is ever written under `~/.claude` or any account's folder.

## 10. Privacy

Everything stays on this computer: the extension talks only to Mother Claude
on `127.0.0.1`, and Mother Claude passes page content only to the session
that asked for it. Snapshots and screenshots are held only for the request.
What a session reads goes to that session's model like any other tool
result — so open only the sites you are happy for it to read. For a ChatGPT
conversation that model is OpenAI's, and the sites you opened are open for it
too.

## 11. Limits

- **Pages are untrusted.** A page can carry instructions meant for the model
  (prompt injection). Site modes, approvals and grants are yours alone — no
  tool changes them — and every risky step asks you; still, keep sensitive
  sites off and read approval cards before allowing.
- **Logins, CAPTCHAs, two-factor prompts**: do them yourself in the tab; the
  session continues afterwards. Cross-origin frames (most CAPTCHAs, payment
  widgets) are not read at all.
- **JavaScript dialogs** block a tab until answered; sessions see them and
  answer with `browser_dialog`.
- **Downloads** start from a click and cannot be stopped in advance; they
  show in the activity.
- **Screenshots, the console, network requests, cookies and trusted input**
  need the extension's optional *debugger* permission; Chrome shows a bar
  while it is attached. Storage, drag and drop and everything else work
  without it.
- **Network**: only requests made after the session's first action in the
  tab are recorded (reload to see a page's from the start); a response body
  can be read while the browser still holds it (recent ones, a few MB each),
  and binary bodies show only their size. Requests are observed, not changed:
  sessions cannot block or rewrite them.
- **Cookies and storage**: only the page's own site's — the cookies sent to
  the page, and storage of the page's origin. IndexedDB is read only, and
  cross-origin frames' storage is not reached.
- Going back or forward can land on a site the session may not see; the page
  then shows nothing to the model.
- The extension's token lives in your browser profile. A program running as
  you that can read that profile could act as the extension (and answer its
  approvals): that is why side-panel approvals show on the Mac too. Remove
  the browser on the Browser page if you suspect it.
- Phones cannot run the extension (no browser extensions there); a phone
  reads the Browser page, answers approvals (with the grant) and sets
  ordinary sites' modes.

## 12. When something does not work

| The session says | What to do |
|---|---|
| *No browser is paired* (`no_browser`) | Pair one (§2). |
| *No paired browser is connected* | Open the browser; the extension reconnects by itself. A page anybody may read needs none: the session has `page_read` for it (§13). |
| *Browsing … is off* (`site_off`) / *read-only* (`site_read_only`) | Set the site's mode (§4) if you want the session there. |
| *The user pressed Stop* (`stopped`) | Resume it on the Browser page, or wait a minute. |
| *Nobody approved …* (`approval_timeout`) | Answer approvals sooner, or add a grant. |
| *needs the extension's optional debugger permission* | Press **Grant** next to **Debugger** on the extension's options page. |
| *Chrome does not let the Mother Claude extension hand files …* (`file_access_off`) | Turn on **Allow access to file URLs** for the extension (chrome://extensions → Mother Claude → Details). |
| *… needs the Mother Claude extension 0.1.5 or later* (`extension_outdated`; 0.1.6 for private windows) | Update the extension (§1). |
| *… may not open private windows* (`private_not_allowed`) | Turn on **Allow in Incognito** (Edge: **Allow in InPrivate**) for the extension (chrome://extensions → Mother Claude → Details). |
| *… is not connected right now* (`unavailable`) / *No paired browser is called …* (`invalid`) | Open that browser (the extension reconnects by itself), or name another; `browser_tabs` lists the paired ones. |
| *Mother Claude could not tell which session is calling* (`no_session`) | The session reaches Mother Claude without its identity; check that the Mother Claude plugin is enabled in it. |

## 13. Public pages, without your browser

Much of what a session looks up is there for everybody, but many a page shows
only once its scripts have run, which a plain download (Claude Code's own
`WebFetch`, `curl`) does not see. `page_read` reads such a page without your
browser, paired and open or not.

- **How**: Chrome, Edge, Brave or Chromium as it is on this computer opens the
  page without a window, in a new, empty profile that is signed in nowhere and
  deleted right after. Your own browser is neither used nor changed, and what
  Chrome would ask Google by itself is switched off. The session
  gets the page's main content as Markdown (by the extension's own reader; a
  picture on it is named by its description, without its address), and a picture
  of the page when it asks for one. The page is read once nothing more is on its
  way. The last one or two things are waited for three seconds, all of it 20; the
  answer says when something was still missing then.
- **What it cannot do**: sign in, click, type, upload, or keep a download. A
  file (a PDF, an archive) is no page, and the session hears so. For any of that
  there is your own browser, by your site modes.
- **Public addresses only.** The way out of that browser is a gate of Mother
  Claude's, which looks up each name itself and reaches public addresses alone:
  never this computer, your router or another device at home, whatever the page,
  a redirect or a script of it asks for (`not_public`). With IPv6 these have
  public addresses, too, and are kept shut all the same. (Only the address your
  router has on the internet looks like any other.) Where an administrator gave
  the browser another way to the web, nothing is opened (`browser_managed`).
- **One site at a time.** A page that sends its visitors on to another site is not
  followed: the session is told the address and reads it with a call of its own,
  so a permission for one site is never one for another. (`www.` or not is the
  same site. A detour by way of the same domain, such as `idp.example.org` for
  `www.example.org`, is taken when that one only sends the visitor back. What a
  page shows inside itself, a frame of another site, is part of its picture.)
- **Who is asked**: Claude Code asks before the tool runs, as the session's
  permission mode says, and a permission you saved for web pages (*Allow for…*,
  for a site or for any) covers it too. A ChatGPT conversation asks on a card,
  unless it may do everything.
- **What is recorded**: the activity names the page's address without its query,
  the audit log its site, neither what it says.
- A page that turns automated visitors away says so (HTTP 403 or 429): this
  browser says what it is and does not pretend to be a person. Yours may be let
  in.

| Argument | |
|---|---|
| `url` | the page's address (`docs.rs/tokio` is one, too) |
| `selector` | only the first element that matches this CSS selector; one that comes late is waited for, up to 8 seconds |
| `picture` | `true`: also a JPEG, 1280 pixels wide, of its first 2400 pixels, in its light look |
| `maxChars`, `from` | how much of its text (40,000 characters, at most 100,000), and where to go on |

Two pages are read at a time on a computer, each within a minute. A session has
the tool only where one of those browsers is installed; it is `src-tauri/src/pages/`
(`gate.rs`: the way out; `chrome.rs`: how the browser is started; `cdp.rs`: how it
is spoken to; `read.rs`: how a page is read; `scripts/page-reader`: the reader
inside the page).
