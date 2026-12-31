import { HelpGroup, HelpTopic, HelpTopicSource, resolveTopic } from './help-model';

/*
 * The Help center's content: one entry per topic, rendered by
 * HelpComponent. Write for someone using the app, not reading the code:
 * short sentences, "you", the labels exactly as the app shows them (in
 * **bold**), one action per step. Say "your computer" or "the desktop app",
 * not "the Mac", unless quoting a label that says Mac. Check every claim
 * against the docs and the templates when the app changes.
 */

export const HELP_GROUPS: readonly HelpGroup[] = [
  { id: 'basics', title: 'Basics' },
  { id: 'sessions', title: 'Your sessions' },
  { id: 'teams', title: 'Teams' },
  { id: 'machines', title: 'Your computers' },
  { id: 'data', title: 'Accounts and data' },
  { id: 'settings', title: 'Settings and connections' },
  { id: 'troubleshooting', title: 'Troubleshooting' },
];

const TOPICS: HelpTopicSource[] = [
  // ───────────────────────────────────────────────────────────── Basics
  {
    id: 'getting-started',
    title: 'Getting started',
    icon: 'sparkle',
    group: 'basics',
    summary: 'Install the app, connect it to Claude Code and grant its permissions.',
    intro:
      'Mother Claude runs on the computer where you use Claude Code. It shows every Claude Code session there, lets you control them, and serves the same dashboard to your phone.',
    keywords: [
      'install',
      'download',
      'setup',
      'first launch',
      'onboarding',
      'welcome',
      'jump to',
      'search',
      'command palette',
    ],
    sections: [
      {
        heading: 'What you need',
        points: [
          'A Mac with Apple silicon, or a Windows PC (x64). Intel Macs are not supported yet.',
          'The **Claude Code CLI** (`claude`), installed and signed in on the same computer. Mother Claude reads its sessions and starts new ones with it.',
          'Optional: `tmux`, to type into sessions that run in a tmux pane.',
        ],
      },
      {
        heading: 'Install on a Mac',
        steps: [
          "Download the `.dmg` from the project's **Releases** page.",
          'Open it and drag **Mother Claude** to Applications.',
          'Open Mother Claude.',
        ],
        tips: ['The Mac app is signed and notarized, so macOS opens it like any other app.'],
      },
      {
        heading: 'Install on Windows',
        steps: [
          "Download the `…-setup.exe` from the project's **Releases** page (or the `.msi`, for managed installs).",
          'Run it.',
          'If SmartScreen warns you, choose **More info**, then **Run anyway**.',
          'Open Mother Claude.',
        ],
        notes: ['SmartScreen warns because the Windows installers are not signed yet.'],
      },
      {
        heading: 'Grant Full Disk Access on a Mac',
        where: 'desktop',
        intro:
          'macOS protects the folder where Claude Code keeps its sessions. The first time you open the app, the **Welcome to Mother Claude** screen asks for **Full Disk Access**. Windows needs nothing like it.',
        steps: [
          'Click **Open System Settings**.',
          "Under Privacy & Security › Full Disk Access, find **Mother Claude**. If it isn't listed, click **+** and add it; **Reveal app in Finder** shows where it is.",
          'Turn its switch on. macOS may ask you to quit and reopen the app.',
          'Come back and click **Re-check**.',
          'Click **Continue to dashboard →**.',
        ],
        tips: [
          "**Skip for now** lets you in, but the app can't read your sessions and a banner stays until you finish. Come back any time under **Computers › This Mac**: **Permissions** opens the list.",
          'Local Network is optional: when macOS asks whether Mother Claude may find devices on your local network, click **Allow**, so your phone can reach it.',
        ],
        links: [{ label: 'Open Computers', path: '/computers' }],
      },
      {
        heading: 'Find your way around',
        points: [
          'On the desktop app, the sidebar has three groups. **Work**: **Sessions**, **Inbox** and **Teams**. **Connections**: **Computers**, **Phone & devices**, **Sessions started elsewhere**, **Browser** and **HTTP API**. **Manage**: **Accounts**, **Backups**, **Permissions** and **Settings**. **Help** is at the bottom.',
          'A place with more than one page shows them as tabs under its name: **Sessions**, **Agents**, **Projects** and **Scheduled**; **Teams**, **Templates** and **Capacity**; **Computers**: **Overview**, **Code sync**, **Activity** and **Options**; **Accounts**: **Accounts**, **Usage** and **Recent changes**. **Settings** opens **Claude Code tools** on a page of its own.',
          'On a phone, the tabs at the bottom are **Sessions**, **Inbox**, **Teams** and **More**. **More** has the other places under the same headings, **Connections** and **Manage**, then **Help**, each with a line saying how it stands or what it is for.',
          'The dot at the bottom of the sidebar (at the top on a phone) shows the connection. **Live** means updates arrive as they happen.',
          'The button beside it switches the theme between dark, light and system. **Settings › Appearance** also has the language, the accent colour and the background.',
          'The first time, a short **Welcome to Mother Claude** note explains how the app works. Press **Got it** to close it.',
        ],
      },
      {
        heading: 'Jump to…',
        intro:
          '**Jump to…** finds anything by a few letters of its name: a session on any of your computers, a project, a computer, a page, a part of **Settings** or a Help topic.',
        steps: [
          'Press ⌘K on a Mac (Ctrl+K on Windows), or **Jump to…** at the top of the sidebar; on a phone, the search button at the top.',
          "Type a few letters: of a session's name, its project, folder or branch; of a page's name (old names work too); of a Help topic.",
          'Move with ↑ and ↓, and press Enter to open what is chosen. Esc closes it.',
        ],
        points: [
          'What you opened lately comes first, and leads the list before you type.',
          'A project opens its settings; another computer opens its sessions.',
          'Accents can be left out: “sao luu” finds “sao lưu”.',
        ],
      },
      {
        heading: 'What to do next',
        points: [
          'Start a session with **New session** on the **Sessions** page: sessions started there can be fully controlled.',
          'Pair your phone on the desktop app, under **Phone & devices**.',
          'To answer sessions you started in a terminal or VS Code, install the Mother Claude plugin under **Sessions started elsewhere**.',
        ],
        links: [
          { label: 'Open New session', path: '/new' },
          { label: 'See Use it from your phone', path: '/help/phone' },
          { label: 'See Sessions started elsewhere', path: '/help/foreign-sessions' },
        ],
      },
    ],
  },
  {
    id: 'good-to-know',
    title: 'Good to know',
    icon: 'book',
    group: 'basics',
    summary: 'How Mother Claude works, and the limits worth knowing.',
    intro:
      'A few things about how Mother Claude bridges your computer to your phone, and what it can and cannot do.',
    keywords: [
      'limitations',
      'limits',
      'awake',
      'sleep',
      'laptop',
      'message by message',
      'one driver',
      'local first',
      'privacy',
    ],
    sections: [
      { heading: 'The short version', embed: 'limitations' },
      {
        heading: 'Sessions Mother Claude runs, and the others',
        intro:
          'Mother Claude can fully control a session only when it started it: such a session is **owned**. Sessions you start in a terminal, VS Code, JetBrains or Claude Desktop are started elsewhere. You can always watch them, and answer and message them through the Mother Claude plugin or tmux.',
        points: [
          'Owned sessions take messages, images, approvals, model, effort and mode changes, interrupts and slash commands, and their replies stream word by word.',
          '**Continue here** turns any session into an owned one. A session still running elsewhere goes on here as a new session, a copy; an ended one resumes in place.',
          "Each session's badge says how far it can be controlled: **Full control**, **Via hooks**, **Via tmux**, **Experimental** or **Watch only**. Tap it to see what works and why.",
        ],
        links: [
          { label: 'See Messages and control', path: '/help/messaging' },
          { label: 'See Sessions started elsewhere', path: '/help/foreign-sessions' },
        ],
      },
      {
        heading: 'What stays on your computer',
        points: [
          'Your sessions, transcripts and tokens stay on your computer. There is no Mother Claude cloud.',
          'Each paired phone has its own key, and you can revoke any device on its own.',
          "Mother Claude never edits your Claude Code settings. Its plugin is installed and removed with Claude Code's own `claude plugin` commands.",
          "It writes into Claude Code's folders only when you ask it to: adding a directory account, moving, copying or deleting conversations, copying customizations, restoring or pulling a backup.",
        ],
      },
      {
        heading: 'Risky actions stay with you',
        intro:
          'Some actions are **dangerous**: they let Claude run without approval, or change settings beyond one request.',
        points: [
          'Examples: switching a session to **Bypass permissions**, remembering an answer for a whole project or everywhere, saving "always allow" rules to settings files, approving a tool call marked dangerous, removing or deleting sessions, and sending raw keys to a terminal.',
          'The desktop app can always do them. A phone can only after you allow it on the desktop app under **Phone & devices**, separately for your home network and for the internet.',
        ],
        links: [{ label: 'See Internet access and devices', path: '/help/internet' }],
      },
    ],
  },
  {
    id: 'settings',
    title: 'Settings and updates',
    icon: 'settings',
    group: 'settings',
    summary: 'Notifications, theme, connection and software updates.',
    intro:
      'Settings holds what you set once: this device’s notifications, theme and connection, and Mother Claude’s tools for Claude Code. In the desktop app it also has software updates; macOS permissions are under **Computers › This Mac**.',
    keywords: ['preferences', 'theme', 'dark mode', 'light mode', 'update', 'upgrade', 'version'],
    sections: [
      {
        heading: "What's in Settings",
        terms: [
          {
            term: 'Notifications',
            text: 'Push notifications for this device, the events that notify you, and in-app alerts.',
          },
          {
            term: 'Usage limits',
            text: 'Pause sessions near a plan limit and resume them after it resets, and the sessions you paused yourself.',
          },
          {
            term: 'Sessions working together',
            text: 'Let sessions read, message, ask and start each other without asking, and the permissions you kept for it.',
          },
          {
            term: 'Bypass permissions',
            text: 'Never ask sessions that run so, not even about the risky commands Claude Code still asks about.',
          },
          {
            term: 'Appearance',
            text: 'The language, the theme (**Dark**, **Light** or **System**), the accent colour and the background.',
          },
          {
            term: 'Claude Code',
            text: '**Claude Code tools**: a row saying how they stand, which opens their page, where **Settings** at the top goes back.',
          },
          {
            term: 'Connection',
            text: 'The server, how this device connects, whether it may take dangerous actions, and live updates.',
          },
          {
            term: 'Home Screen app',
            text: 'A one-time code for the iPhone Home Screen app (paired devices only).',
          },
          {
            term: 'Startup and quitting',
            text: 'Start Mother Claude when you sign in, in the tray, and ask before quitting (desktop app only).',
          },
          { term: 'Software updates', text: 'New versions of the app (desktop app only).' },
          { term: 'About', text: 'The version, and **Help**.' },
        ],
        links: [{ label: 'Open Settings', path: '/settings' }],
      },
      {
        heading: 'Language, theme and colours',
        steps: [
          'Open **Settings** (on a phone, under **More**).',
          'Under **Appearance**, pick the **Language**: **English** or **Tiếng Việt**. The whole app switches at once.',
          'Pick the **Theme**: **Dark** (the default), **Light**, or **System** to follow your computer or phone.',
          'Pick an **Accent** colour, and a **Background**: **Standard**, **Midnight**, **Black** (true black, easy on OLED screens) or **Warm**.',
        ],
        tips: [
          'On the desktop app, the button at the bottom of the sidebar switches the theme too.',
          'Each device keeps its own choices: the desktop app and your phone can differ.',
          "Some text still comes in English whatever the language: what the desktop app's own service writes (error messages, the reasons on **Capacity**, decisions in a conversation, notifications on your phone) and the browser extension.",
        ],
      },
      {
        id: 'plan-usage-refresh',
        heading: 'Plan usage moved to Accounts',
        intro:
          "Settings no longer has **Plan usage**. How often your Claude plan's usage is read is **Read usage every** on **Accounts › Usage**, beside how much of each plan is left.",
        links: [
          { label: 'Open Usage', path: '/accounts/usage' },
          {
            label: 'See How often usage is read',
            path: '/help/accounts',
            fragment: 'how-often-usage-is-read',
          },
        ],
      },
      {
        id: 'connections-moved',
        heading: 'Connections and Backups moved to the sidebar',
        intro:
          'Settings no longer lists **Connections**, and **Accounts** no longer has a **Backups** tab. **Phone & devices**, **Sessions started elsewhere**, **Browser** and **HTTP API** are places of their own under **Connections** in the sidebar, and **Backups** under **Manage**; on a phone they are in **More**, under the same headings. Old links and bookmarks still open them.',
      },
      {
        heading: 'Update the app',
        where: 'desktop',
        intro:
          'The desktop app looks for a new version when it starts. When one is ready, **Update available** shows at the bottom of the sidebar.',
        steps: [
          'Click **Update available**, or open **Settings › Software updates**.',
          'To look again right now, click **Check for updates**.',
          'Read the release notes.',
          'Click **Download & install**.',
          'Wait while it shows **Downloading…**, **Installing…** and **Update installed — restarting…**. The app restarts by itself.',
        ],
        notes: [
          'On Windows the app closes while the update installs.',
          'After the restart the HTTP API is off until you start it again: **HTTP API**.',
        ],
      },
      {
        heading: 'Start when you sign in',
        where: 'desktop',
        intro:
          'A computer nobody opens Mother Claude on after a restart, such as a build box or a desktop at home, can start it by itself, with no window, so your phone and your other computers still reach it.',
        steps: [
          'Open **Settings** in the desktop app.',
          'Under **Startup and quitting**, switch on **Start Mother Claude when you sign in, in the tray**.',
        ],
        points: [
          'The next time you sign in to the computer, Mother Claude starts with no window, only its icon in the tray (the menu bar on a Mac), and serves your phone and your other computers as usual.',
          'On Windows, click the icon to show the window, or right-click it for **Open Mother Claude** and **Quit Mother Claude**. On a Mac, click the icon in the menu bar and choose **Open Mother Claude**.',
          'Closing the window keeps it running in the tray; **Quit Mother Claude** ends it.',
          'Opening Mother Claude again while it runs brings its window to the front: a second copy never starts.',
          'It is off until you switch it on, and switching it off removes it from the computer’s startup items. On Windows, **Task Manager › Startup apps** can switch it off too: **Settings** then says so, and switching it on here starts it again.',
        ],
      },
      {
        heading: 'Ask before quitting',
        where: 'desktop',
        intro:
          'Quitting Mother Claude disconnects your phone and your other computers, and the sessions it started can’t take messages until you open it again. So it asks first.',
        points: [
          'On a Mac, **⌘Q**, **⌘W** and the window’s close button ask **Quit Mother Claude?** first; on Windows, the close button and **Alt+F4** do. Choose **Quit** or **Cancel**.',
          'The question says how many sessions Mother Claude started are busy.',
          'It is on until you switch it off: **Settings › Startup and quitting › Ask before quitting**.',
          'The tray’s **Quit Mother Claude**, and the restart after an update, quit without asking.',
        ],
      },
      {
        heading: 'Connection',
        points: [
          '**Connection** shows the server this device uses, how it connects, whether it may take dangerous actions, and the state of live updates.',
          '**Reconnect** connects again right away.',
          'In the desktop app, **Pair a phone** opens **Phone & devices**. On a phone, **Unpair this device** removes it.',
        ],
        links: [{ label: 'See Use it from your phone', path: '/help/phone' }],
      },
    ],
  },

  // ─────────────────────────────────────────────────────── Your sessions
  {
    id: 'sessions',
    title: 'The Sessions list',
    icon: 'sessions',
    group: 'sessions',
    summary: "Every Claude Code session on your computer, what it's doing, and how to find one.",
    intro:
      '**Sessions** lists every Claude Code session on your computer that is live or was active in the last 24 hours, whatever started it: a terminal, VS Code, JetBrains, Claude Desktop, a background job or Mother Claude itself. Its other tabs, **Agents**, **Projects** and **Scheduled**, show the agents at work, every project on disk and every scheduled prompt.',
    keywords: [
      'list',
      'filter',
      'status',
      'app',
      'surface',
      'projects',
      'agents',
      'teammates',
      'agent teams',
      'fleet',
      'project settings',
      'split view',
      'keyboard',
      'pin',
      'pinned',
    ],
    sections: [
      {
        heading: 'How the list is grouped',
        terms: [
          {
            term: 'Needs you',
            text: 'A permission, question or plan waits for you. The oldest comes first.',
          },
          { term: 'Working', text: 'Claude is working on a turn, or the session is starting.' },
          {
            term: 'Pinned',
            text: 'The sessions you pinned, whatever they are doing — also ones that ended long ago. The ones that need you, are working or will resume come first, then idle ones, then ended ones; within each, the order you pinned them. They show only here.',
          },
          {
            term: 'Will resume',
            text: "The turn ended, but work it started still runs, or a scheduled wakeup will wake it. It isn't done.",
          },
          { term: 'Idle', text: 'Waiting for your next message.' },
          { term: 'Ended recently', text: 'Ended, failed or stopped in the last 24 hours.' },
        ],
      },
      {
        heading: 'Read a session card',
        points: [
          'A card shows the status, what Claude is doing right now, and chips for where it runs, its model, effort, mode, agents, context and cost.',
          'When one simple request waits, you can answer it on the card. Otherwise press **Review**.',
          "Tap the session's name to open its page.",
          'With more than one Claude account, a coloured chip names the account.',
        ],
      },
      {
        heading: 'Pin the sessions you work with',
        steps: [
          'Press the pin at the end of the card’s top row (with a mouse it shows when you point at the card), or open the session and choose **⋮ › Pin to the top**.',
          'It moves to **Pinned** on **Sessions**, right below **Needs you** and **Working**. Press the pin again, or **⋮ › Unpin**, to put it back.',
        ],
        points: [
          'Pins are kept by Mother Claude, so they are the same on the desktop and on your phone.',
          'Search and the filters apply to pinned sessions too.',
        ],
      },
      {
        heading: 'A session beside the list',
        intro:
          "On a wide screen, 1280 pixels or more, a session you open from **Sessions**, **Agents** or the **Inbox** shows beside the list instead of taking its place. Its address stays its own, so a bookmark, the browser's **Back** and a notification open it as before.",
        points: [
          'The open session is marked in the list. Open another and it takes its place beside the list, which stays where you left it.',
          '**✕** at the top left of the session, or **Esc**, closes it and gives the list the whole width again.',
          'A narrower window, or a phone, opens a session on its own page.',
        ],
        tips: [
          'On a keyboard, **↓** and **↑** move through the list and **Enter** opens what you are on; from **Search sessions**, **↓** goes into the list.',
        ],
      },
      {
        heading: 'Right now',
        intro:
          'The row at the top counts what is going on: sessions **working**, sessions that **will resume**, **agents running**, sessions that **need you**, and the cost so far today. Each part is a shortcut.',
        points: [
          "Beside it, your Claude plan's usage shows the 5-hour window and the week. Tap it to open **Accounts › Usage**: every window of every account, with its reset time.",
          'Costs are estimates, counted since midnight.',
        ],
      },
      {
        heading: 'Find a session',
        steps: [
          'Type in **Search sessions**.',
          'Choose **Live**, **Needs you** or **All**.',
          'Narrow it with **All apps** (the app a session runs in: the CLI, VS Code, JetBrains, Claude Desktop…) and **All projects**, and with several accounts or computers, **All accounts** and **All computers**.',
          'Press **Show ended sessions** to include earlier ones (it switches to **All**); **Load more** goes further back.',
        ],
        tips: ['When nothing matches, **Clear filters** shows everything again.'],
      },
      {
        heading: 'Sessions a restart stopped',
        intro:
          'A session that was running when your computer or Mother Claude restarted stays on **Sessions**, under **Stopped by a restart**, until you continue or dismiss it. Its card says what stopped it.',
        steps: [
          'Press **Continue** on its card: it goes on where it stopped, with the model, effort and permission mode it ran with, and its page opens.',
          'Or press **Dismiss** to take it off the list; **Dismiss all** does it for the whole group. The conversation stays: **Show ended sessions** and a search still find it.',
        ],
        points: [
          'When only Mother Claude restarted (an update, or quitting it), only the sessions it ran are kept: sessions in a terminal or an editor ran on without it.',
          'Under **Live** and **Needs you**, a line says how many there are; **Show** opens them.',
          'To have them leave the list by themselves after some days, open **Settings › Session list**. By default they stay until you continue or dismiss them.',
        ],
        links: [{ label: 'Open Settings', path: '/settings', fragment: 'session-list' }],
      },
      {
        heading: 'Select several sessions',
        steps: [
          'Press **Select**.',
          'Tick the sessions you want, or press **Select all** to take every session the search and filters match.',
          'Press **Delete N…** or **Move or copy N…**.',
          'Press **Done** when you have finished.',
        ],
        links: [{ label: 'See Move, copy and delete', path: '/help/move-data' }],
      },
      {
        heading: 'Projects',
        intro:
          '**Projects**, a tab of **Sessions**, lists every project folder that holds conversations, in every account: how many conversations it has, how many run, their size and the last activity.',
        points: [
          "A project's menu opens its settings, shows its folder on disk (desktop app), copies its path, moves or copies it, or deletes it.",
          '**Select** picks several projects to delete, move or copy together.',
          'Deleted projects stay under **Recently deleted** for seven days, with **Undo**. It shows the newest three; **See all** opens every delete on **Accounts › Recent changes**.',
        ],
        links: [{ label: 'Open Projects', path: '/projects' }],
      },
      {
        heading: "A project's settings",
        intro:
          "A project's own settings are in one sheet: press **⚙** on its row in **Projects**, or **Project settings…** in a session's **⋮** menu. Each part is changed here as on its own page.",
        terms: [
          {
            term: 'Account',
            text: 'The account new sessions in its folder run under: its own, or the default. The same rules as **Accounts › Defaults › Per project**.',
          },
          {
            term: 'On each computer',
            text: 'Where it is on your other computers, through the folders they share (**Computers › Options**).',
          },
          {
            term: 'Code sync',
            text: 'Whether its code is kept the same on another computer, with **Sync now** and **Turn off**.',
          },
          {
            term: 'When it moves',
            text: 'How its code travels and lands, what Claude is asked to run after a move, the files git ignores that go with it, the computers that keep a copy of its sessions, and turning code sync on.',
          },
          {
            term: 'Team limits',
            text: 'How many role sessions its teams run at once and what it may spend a day, with what it spent today.',
          },
        ],
        notes: [
          'The computers’ parts show once **Computers** is in use. On a phone, what only the desktop app changes shows how it is set, and says so.',
        ],
      },
      {
        heading: 'Agents',
        intro:
          '**Agents**, a tab of **Sessions**, shows every running subagent, workflow agent, background shell and monitor, grouped by session.',
        points: [
          'Tap an agent to read its own transcript, live while it runs. A shell or monitor shows its output.',
          'Stop one where its session allows it.',
          'The number on **Agents** counts the agents running.',
          "**Teammates**, below them, lists what Claude Code's own agent teams in your interactive sessions reported: a teammate gone idle, a task created or completed. Mother Claude only observes them; they are not its teams.",
        ],
        links: [
          { label: 'Open Sessions', path: '/' },
          { label: 'Open Agents', path: '/agents' },
        ],
      },
    ],
  },
  {
    id: 'session-page',
    title: "A session's page",
    icon: 'file',
    group: 'sessions',
    summary: 'Chat, agents, changes and info for one session, and its menu.',
    intro:
      'Tap a session to open its page. The top shows its name, its status and what Claude is doing right now. Below are four tabs: **Chat**, **Agents**, **Changes** and **Info**.',
    keywords: ['transcript', 'conversation', 'diff', 'git', 'tabs', 'menu', 'status'],
    sections: [
      {
        heading: 'The top of the page',
        points: [
          'The arrow at the top left goes back to **Sessions**; beside the list on a wide screen it is **✕**, which closes the session. The line under the name says what Claude is doing, such as the tool it runs, and for how long.',
          'The next row shows where the session runs and how it is reached (for example **VS Code · Via hooks**), then its model, permission mode and effort, its context use and cost.',
          "Tap a chip to change it. A chip that can't be changed explains why when you tap it.",
          'A session Mother Claude runs that was started without **Bypass permissions** available restarts when you switch it to that mode: the same conversation goes on, with its model and effort. Not while Claude works or its background work runs.',
          'For a role of a team the list of permission modes says which ones the role keeps: the one you choose holds when the role starts again, too. **Plan** is for this session only.',
          '**⋮** opens the session menu: what you can do with the session.',
        ],
      },
      {
        heading: 'What the status means',
        terms: [
          { term: 'Working', text: 'Claude is working on a turn.' },
          { term: 'Needs you', text: 'A permission, question or plan waits for you.' },
          {
            term: 'Background work',
            text: 'The turn ended, but work it started (agents, shells, monitors) still runs. It takes messages like an idle session.',
          },
          {
            term: 'Scheduled',
            text: 'A wakeup or a scheduled job will wake it. The page says when.',
          },
          { term: 'Idle', text: 'Waiting for your next message.' },
          { term: 'Starting', text: 'Claude is starting.' },
          { term: 'Ended', text: 'The session ended. You can continue it.' },
          { term: 'Failed', text: 'It stopped on an error.' },
          { term: 'Stopped', text: 'It was stopped.' },
        ],
        tips: [
          'A session that resumes by itself says so on its page, and what would stop it (for example closing VS Code).',
        ],
      },
      {
        heading: 'Chat',
        points: [
          "The conversation: your messages, Claude's replies, the tools it ran and their results.",
          'Sessions Mother Claude runs stream word by word. Sessions started elsewhere show each message when it is complete.',
          '**Load earlier** shows older messages.',
          'Waiting approvals, questions and plans appear above the message box, one at a time.',
        ],
        links: [{ label: 'See Messages and control', path: '/help/messaging' }],
      },
      {
        heading: 'Agents',
        points: [
          '**Running now**, on top, is what works at this moment: background shells and monitors first, then subagents as a tree, then workflow runs with their phases.',
          '**Finished**, below, is what is over, the newest first. It shows the last few; **Show all** shows the rest.',
          'Tap an agent to read its transcript, or press **Output** for what a background task printed. Stop one where the session allows it.',
        ],
      },
      {
        heading: 'Changes',
        points: [
          "The session's git changes. **Uncommitted** shows work not yet committed; **Whole branch** shows everything since the branch left the default branch.",
          "Show the files as a **List** or a **Tree**, and a file's changes **Unified** or **Split**.",
          '**Refresh** reads them again.',
        ],
      },
      {
        heading: 'Info',
        terms: [
          {
            term: 'Session',
            text: "Name, status, id, project and folder, the transcript's path, where it runs, its Claude account, branch and pull request. Every path has **Copy path**.",
          },
          {
            term: 'Model and usage',
            text: 'Model, permission mode, effort, ultracode, thinking, fast mode, cost and tokens.',
          },
          {
            term: 'Plan usage',
            text: "The plan of the session's account, with **Refresh**. In the desktop app, **Change in Accounts › Usage** sets how often it is read.",
          },
          {
            term: 'From here you can',
            text: 'What works for this session, and the button that fixes each limit.',
          },
          { term: 'MCP servers', text: 'The MCP servers of a session Mother Claude runs.' },
        ],
        tips: [
          "Info holds what is known about the session; what you can do with it is the session menu. In the desktop app, **Show in Finder** or **Show in File Explorer** beside the transcript's path opens its folder.",
        ],
      },
      {
        heading: 'The session menu',
        intro:
          'Press **⋮** at the top right. It offers what applies to this session, in four groups:',
        terms: [
          {
            term: 'Continue',
            text: "**Continue here** takes over a session Mother Claude doesn't run, with launch options; while it still runs elsewhere, **Continue here, as a new session** drives a copy from here. **Bring back to this Mac** (or **this PC**) brings back one another computer runs. **Switch account…** runs it under another Claude account, **Continue on another account…** for a session started elsewhere. **Continue on another computer…** moves it, with its code, to another of your computers; **Keep a copy on…** keeps a copy there after each turn.",
          },
          {
            term: 'Organize',
            text: '**Rename…** (for a VS Code session the new name shows only in Mother Claude), **Move or copy…** the conversation, or its whole project with **Move or copy this project…**, to another account or a storage, and **Delete…**, with seven days to undo.',
          },
          {
            term: 'This session',
            text: 'On a phone, its **Notifications** (**Follow**, **Default** or **Mute**) and **Notify me when this turn finishes** while it works. **Pause this session**, at a safe moment, and **Resume** once it is paused. **Terminal view**, what its terminal shows (tmux sessions and background jobs), with the keys that answer a dialog open there; **Open in VS Code**; **Session info**, the **Info** tab; and the `claude --resume …` command, which **Copy** puts on your clipboard.',
          },
          {
            term: 'Its process',
            text: "A background job's **Stop**, **Restart** and **Remove**. **Remove** needs the desktop app, or a device allowed dangerous actions.",
          },
        ],
        tips: [
          'Another computer’s session leaves out what only that computer does (switching its account, moving, copying, deleting it), and the menu says so.',
        ],
      },
    ],
  },
  {
    id: 'messaging',
    title: 'Messages and control',
    icon: 'send',
    group: 'sessions',
    summary:
      'Send messages and files, Send now, schedule prompts, interrupt or pause a session, and switch model, effort and mode.',
    intro:
      'What you can do with a session depends on who started it. Sessions Mother Claude started (**owned**) can be fully controlled. Sessions started elsewhere are reached through the Mother Claude plugin or tmux, or taken over with **Continue here**.',
    keywords: [
      'owned',
      'foreign',
      'composer',
      'steer',
      'queue',
      'queued',
      'fork',
      'slash',
      'attach',
      'image',
      'photo',
      'full size',
      'zoom',
      'schedule',
      'scheduled',
      'later',
      'timer',
      'reminder',
      'cron',
      'daily',
      'weekly',
      'pause',
      'paused',
      'resume',
      'hold',
      'safe moment',
    ],
    sections: [
      {
        heading: 'How far you can control a session',
        intro: 'Every session shows a badge for how it is reached. Tap it for what works and why.',
        terms: [
          {
            term: 'Full control',
            text: 'Started by Mother Claude (from **New session** or **Continue here**). Everything works at once, and replies stream word by word.',
          },
          {
            term: 'Via hooks',
            text: "Started in a terminal, VS Code, JetBrains or Claude Desktop and reached through the Mother Claude plugin. Approvals work; messages arrive at Claude's next stopping point.",
          },
          { term: 'Via tmux', text: 'Runs in a tmux pane; Mother Claude types into it.' },
          {
            term: 'Experimental',
            text: 'A background job (`claude --bg`) typed into through its terminal. It may not work reliably.',
          },
          {
            term: 'Watch only',
            text: 'You can watch it, not drive it. **Continue here** takes it over.',
          },
        ],
        links: [{ label: 'See Sessions started elsewhere', path: '/help/foreign-sessions' }],
      },
      {
        heading: 'Send a message',
        steps: [
          'Open the session and stay on **Chat**.',
          'Type in **Message Claude…**.',
          'Press **Send** (or Enter on a keyboard).',
        ],
        tips: [
          'Shift+Enter adds a new line. On a phone, Enter adds a new line, so use **Send**. Cmd+Enter or Ctrl+Enter always sends.',
          'Your draft is kept for each session until it is sent. If sending fails, the text stays: **Retry** sends it again.',
        ],
      },
      {
        heading: 'Send while Claude works',
        intro:
          "You don't have to wait for the turn to end. In a session Mother Claude runs, Claude reads a message you send while it works as soon as its current step ends (a command, a file edit), inside the same turn.",
        steps: [
          'While Claude works, type your message.',
          'Press **Send**. The message waits above the box, marked **after its current step**.',
          'To have Claude read it right away, press **Send now** on the waiting message (or **Send now** beside **Send** before you send).',
        ],
        points: [
          '**Send now** makes Claude read it at once: Claude Code stops the step it is on, or moves it to the background, to take your message.',
          'Press **✕** on a waiting message to take it back before Claude reads it.',
          "In a session started elsewhere, a message waits for Claude's next tool call or the end of its turn (**waiting for next step**). **Interrupt & send** interrupts the turn and sends it.",
        ],
      },
      {
        heading: 'Schedule a prompt',
        intro:
          'Have Mother Claude send a prompt to a session later: once (in 2 hours, say), every day, on chosen days of the week, or by a cron expression. Mother Claude keeps the time itself, so nothing is spent until the prompt goes out.',
        steps: [
          'Type the prompt in the message box (or leave it empty and write it in the next step).',
          'Press the clock beside **Send**.',
          'Under **When**, choose **Once** (tap **In 2 hours**, say, or pick a date and time), **Every day**, **Every week** (with its days) or **Cron**.',
          'Check the time shown under it, and press **Schedule prompt**.',
        ],
        points: [
          'The session shows a chip with a clock at the top, such as **Prompt in 2 h**, and so does its card in the Sessions list. Tap the chip to see its scheduled prompts, and to **Edit**, **Pause**, **Send now** or **Remove** one.',
          'If the session is in the middle of a turn when the time comes, the prompt waits up to an hour for the turn to end, then goes anyway: Claude reads it after its current step. While the session is paused (by you, or near a usage limit), the prompt waits until it is resumed.',
          'An ended session is continued with the prompt, as **Resume** would. For a role of a team it waits while the role can’t start: its team is paused, or has no room for it yet.',
          'Daily, weekly and cron times are the local time of the computer the session runs on. When your device keeps another time zone, the form says which.',
          'If Mother Claude wasn’t running at that time (the computer was off or asleep), a one-time prompt still goes within a day and a repeating one within 15 minutes; later, it is marked **Missed** and a repeating one waits for its next time.',
          'A prompt that could not be sent shows why in the list, and a notice tells you.',
        ],
        tips: [
          'A cron expression has five fields: minute, hour, day of month, month and day of week. `0 9 * * 1-5` is 9:00 from Monday to Friday; `*/30 * * * *` is every 30 minutes. Tap an example to start from it.',
        ],
      },
      {
        heading: 'Every scheduled prompt in one place',
        intro:
          '**Sessions › Scheduled** lists the scheduled prompts of every session, on this computer and on your other computers.',
        steps: [
          'Open **Sessions** and choose the **Scheduled** tab.',
          'Find the prompt. They are grouped as **Due now**, **Coming up**, **Paused** and **Finished**, the soonest first.',
          'Press **Edit** to change its prompt or its times, or **Pause**, **Resume**, **Send now** or **Remove…**.',
        ],
        points: [
          'Each one names its session (tap the name to open it) and its project, and another computer’s names that computer.',
          '**Due now** holds a prompt whose time came while its session was busy or paused: it goes once the turn ends or the session is resumed.',
          '**New schedule** asks which session first, then the prompt and when.',
          'Another computer keeps and sends its own sessions’ prompts: what you change there goes to it, so it has to be online.',
        ],
      },
      {
        heading: 'Attach images and files',
        steps: [
          'Press the camera button to add a photo, or the paperclip to attach a file.',
          'Pick the files.',
          'Add your message and press **Send**.',
        ],
        points: [
          'You can also paste a screenshot, or an image or file you copied, into the message box (Ctrl+V; ⌘V on a Mac), or drop files on it.',
          'Sessions Mother Claude runs take images inline; photos are scaled down to at most 2048 pixels.',
          'Other files, and every file sent to a session started elsewhere, are uploaded and given to Claude as a file path.',
          'Press **✕** on a thumbnail to remove it before sending.',
          'Tap an image in the conversation to see it at full size. A large one opens fitted to the window: **Actual size** (or a tap on it) shows every pixel, and you move around it by scrolling or dragging. **Close**, Escape or a tap beside it goes back.',
        ],
      },
      {
        heading: 'Slash commands and file paths',
        points: [
          'Type `/` to open the list of commands. `/model`, `/effort`, `/mode` and `/rename` open the matching picker; `/clear` and `/compact` ask first.',
          'Type `@` to complete a file path from the project.',
          'Slash commands work in sessions Mother Claude runs and in tmux sessions. In tmux, all but the common ones (such as `/compact`, `/clear`, `/model` and `/effort`) need a device allowed dangerous actions.',
        ],
        links: [
          {
            label: 'See Sessions in tmux',
            path: '/help/foreign-sessions',
            fragment: 'sessions-in-tmux',
          },
        ],
      },
      {
        heading: 'Interrupt Claude',
        steps: ['While Claude works, press **Interrupt** under the message box.'],
        points: [
          "In a session started elsewhere the button says **Interrupt at next tool**: it lands at Claude's next tool call, not mid-sentence.",
          'With exactly one permission waiting, **Deny & send as feedback** refuses it and sends your text as the reason; **Queue after this** sends your message after it.',
        ],
      },
      {
        heading: 'Pause a session',
        intro:
          'Pause stops a session at a safe moment and keeps it stopped until you resume it. Nothing is lost: when it goes on, Claude is told exactly what stopped.',
        steps: [
          'Press **Pause** beside **Interrupt** under the message box, or **Pause this session** in the **⋮** menu, also between turns.',
          'If work runs, Mother Claude shows it first: the step Claude is on, an answer it waits for, its background agents, workflows and commands. Press **Pause after this step** (or **Pause**), or **Pause now**.',
          'To go on, press **Resume** on its page, or send it a message.',
        ],
        points: [
          'A session Mother Claude runs stops once its current step (a command, a file edit) is done, never halfway. One started elsewhere stops at its next tool call, through the Mother Claude plugin or its tmux pane. **Pause now** cuts the step off, and Claude is told to check whether it finished.',
          "While it waits for that moment it shows **Pausing…** and the step it waits for; **Don't pause** calls it off.",
          'Background agents and workflows of a session Mother Claude runs can finish their work (their results wait for the resume) or stop with it (Claude is told to start them again). One started elsewhere lets them finish. Background commands keep running.',
          'While it is paused nothing starts a new turn: a `/loop` wakeup, a cron job or a background result is stopped and kept for the resume, its scheduled prompts wait, and other sessions can’t message it.',
          'Messages waiting behind its turn (ones you sent while it worked) are held too, so they don’t start a new turn, and go to it when it goes on, after what stopped. If one of them has images, or came from a device not allowed dangerous actions, they all stay in its queue: the turn they start is stopped at once, their text stays in the conversation, and Claude is told when it goes on. Messages to a session started elsewhere stay where they were.',
          'Its conversation, files and to-do list stay as they are. **Resume**, or a message you send, tells Claude what stopped, and it goes on from there.',
          'A paused session whose process ended (when Mother Claude restarted, say) is still paused after **Continue here**: press **Resume**, or send it a message, to go on. If Claude Code ends before it takes that message, the session stays paused with everything it held.',
          'If **Resume** can’t reach the session (its folder is gone, say), it stays paused with everything it held and says why: try again once it can be reached.',
          'A paused session shows **Paused** in the Sessions list and on its page, also on your other computers, and **Settings › Usage limits** on the computer it runs on lists it. You can pause a session on another of your computers from here too.',
        ],
      },
      {
        heading: 'Change model, effort or mode',
        steps: [
          'Open the session.',
          'Tap the model, mode or effort chip: on **Chat** just above the message box, on the other tabs in the row at the top.',
          'Pick the new value.',
        ],
        terms: [
          { term: 'Ask', text: 'Ask before edits and commands.' },
          { term: 'Accept edits', text: 'File edits go through; commands ask.' },
          { term: 'Plan', text: 'Plan first, change nothing.' },
          { term: 'Auto', text: 'A classifier decides what needs you.' },
          {
            term: 'Bypass permissions',
            text: 'Never ask, but for a few risky commands Claude Code itself stops at (**Permissions** says how to end those too). Dangerous: only in the desktop app, or on a device allowed dangerous actions.',
          },
        ],
        points: [
          'The models are the ones Claude Code, or ChatGPT, offers your account: a new one is listed once it knows it.',
          'Effort goes from **Low** through **Medium**, **High** and **Extra high** to **Max**. Ultracode and thinking have their own switches in sessions Mother Claude runs.',
          "Sessions started elsewhere can't switch model or effort through the plugin. tmux sessions take `/model` and `/effort`, which also change your default for new sessions.",
        ],
      },
      {
        heading: 'Continue here',
        intro: '**Continue here** turns a session into one Mother Claude runs, with full control.',
        steps: [
          'Open the session.',
          'Press **⋮**.',
          'Under **Continue**, choose **Continue here**, or **Continue here, as a new session** for a session still running elsewhere.',
          'To choose the model, effort or mode, open **Launch options (model · effort · mode)**.',
          'Press **Continue here** (or **Continue here, as a new session**).',
        ],
        points: [
          'A session still running elsewhere goes on here as a new session: you drive a copy with a new id, and the original keeps running where it is.',
          'An ended session resumes in place. Typing a message into it does the same: its button says **Resume**.',
          'A role of a running team goes on as that role, with the team’s settings for it: its permission mode, model and effort, its instructions and the team’s tools.',
          'A session Mother Claude ran before it restarted (after an update, say) and that kept running can’t take messages from here. Below its conversation, **Continue here…** goes on with the same session: its old process stops first, with whatever it was still doing, and Claude is told what stopped with your next message.',
          'If the conversation started on another computer, you may be asked to choose its folder here first.',
        ],
        notes: [
          'Drive a conversation from one place at a time: typing in VS Code or a terminal and here at once splits it in two.',
          'From a phone, this works only in folders Claude Code already trusts on your computer.',
        ],
        links: [
          {
            label: 'See Continue a conversation from another computer',
            path: '/help/backup',
            fragment: 'continue-a-conversation-from-another-computer',
          },
        ],
      },
    ],
  },
  {
    id: 'approvals',
    title: 'Approvals and the Inbox',
    icon: 'inbox',
    group: 'sessions',
    summary:
      'Answer permission prompts, questions and plans from any session, and fix what stopped working.',
    intro:
      "When Claude needs you, a card appears: above the message box on the session's page, on its card in the list, and in the **Inbox**, which gathers everything that waits for you: every session's requests and every computer's, and what to fix.",
    keywords: [
      'permission',
      'allow',
      'allow for',
      'remember',
      'deny',
      'approve',
      'question',
      'plan',
      'dangerous',
      'pending',
    ],
    sections: [
      {
        heading: 'The Inbox',
        points: [
          "**Needs you** lists what you can answer from here, oldest first, with how long each has waited: every session's requests, your other computers' while they are online, and on the desktop app a device that wants to pair, what your other computers asked of this one, a computer one of them introduces and a setting one suggests.",
          '**To fix** lists what stopped working or works worse, each with its fix.',
          '**Waiting where it runs** lists what can only be answered where the session runs, and what would let you answer it here.',
          'The number on **Inbox** counts what you can answer from here; a dot says something waits to be fixed.',
          'With several Claude accounts, the **Account** filter shows one account at a time; with another computer paired, the **Computer** filter shows one computer.',
          'On a phone, what only the desktop app answers or fixes says so, and is not counted.',
        ],
        tips: [
          "On a keyboard, J and K (or ↓ and ↑) move between requests and Enter opens a request's session; A allows, Shift+A opens **Allow for…**, D denies, F adds feedback.",
          '**Dismiss** puts a failure away on this device; failures leave by themselves after a day.',
        ],
        links: [{ label: 'Open Inbox', path: '/inbox' }],
      },
      {
        heading: 'What waits besides requests',
        terms: [
          {
            term: 'A device wants to pair',
            text: 'On the desktop app, press **Approve…** and type the number the device shows, or **Deny**. The same dialog also opens by itself.',
          },
          {
            term: 'Asked by your other computers',
            text: 'A fix, a sign-in, a clone or keeping a project in sync that another computer asks of this one. Nothing runs until someone here confirms it.',
          },
          {
            term: 'An introduction',
            text: 'One of your computers introduces another it is paired with: **Pair with …** pairs this one with it, after the same six digits on both; **Not now** says no. While they pair, **Show the pairing** opens it again.',
          },
          {
            term: 'A suggested setting',
            text: 'Another computer uses another relay, or moves code another way: **Use it here too** takes its setting, **Keep mine** keeps yours.',
          },
          {
            term: 'A required check fails',
            text: 'On this computer, run its fix here; on another, **Ask … to fix** shows the fix to whoever is there.',
          },
          {
            term: 'Needs an update',
            text: 'Two computers run versions apart: update the older one, or ask it to.',
          },
          {
            term: 'Changed on both computers',
            text: 'Code sync of that project is paused: **Choose…** opens **Computers › Code sync**, where you keep one side.',
          },
          {
            term: 'A copy is paused',
            text: 'A copy kept on another computer waits for something only you can change there, such as its **Move** permission.',
          },
          {
            term: 'A backup, move or delete failed',
            text: 'In the last day: **Try again** runs a backup again; **Details** opens its kind on **Accounts › Recent changes**.',
          },
          {
            term: 'Not revoked everywhere yet',
            text: 'A computer you revoked everywhere that some of yours, such as one that is offline, still have to be told of: each revokes it when it next connects, and lets it in until then. **Dismiss** puts it away.',
          },
          {
            term: 'A sign-in',
            text: 'An account signed out, refused, without its token here, or signed in as someone else: **Sign in…**, or **Keep it**.',
          },
          {
            term: 'An update or a permission',
            text: 'On the desktop app: **Install…** opens **Settings › Software updates**; a missing macOS permission opens System Settings.',
          },
        ],
      },
      {
        heading: 'Answer a permission request',
        intro: 'Read what Claude wants to run or change, then choose:',
        terms: [
          { term: 'Allow once', text: 'Lets this one call run.' },
          {
            term: 'Allow for…',
            text: 'Allows it now and remembers your answer: in this session, in its project or everywhere, or only for what matches patterns you write. Requests like it stop asking.',
          },
          {
            term: 'Always…',
            text: "Shown instead when Mother Claude can't remember the request: allows it now and saves Claude Code's own rule, for **This session only** or in a settings file for the project or for you.",
          },
          { term: 'Deny', text: 'Refuses it.' },
          {
            term: 'Deny with feedback…',
            text: 'Refuses it and tells Claude what to do instead. Tick **Also stop the current turn** to stop it too.',
          },
        ],
        notes: [
          'Remembering an answer for a project or everywhere, and saving a rule to a settings file, need the desktop app or a device allowed dangerous actions. Any device may remember it for this session.',
        ],
        links: [{ label: 'See Permissions', path: '/help/permissions' }],
      },
      {
        heading: 'Answer a question',
        steps: [
          'Pick an answer for each question, or type your own.',
          'Press **Send answer** (**Send answers** for several).',
        ],
        points: ['**Skip** declines to answer.'],
      },
      {
        heading: 'Review a plan',
        steps: [
          'Press **Read the full plan**.',
          'Press **Approve & auto-accept edits** or **Approve & review each edit**.',
        ],
        points: [
          '**Keep planning…** asks for changes instead: write what should change and press **Send feedback**.',
        ],
      },
      {
        heading: 'Dangerous requests',
        intro:
          "Mother Claude marks some requests **dangerous**: for example writes to Claude Code's settings, `.mcp.json`, shell startup files or git hooks. The card says why.",
        points: [
          'The desktop app can approve them.',
          'A phone needs **Allow dangerous actions** for the network it is on, set in the desktop app under **Phone & devices**.',
          'Any device can deny them.',
          'They are never remembered: their card offers **Allow once** only, so they ask every time. In a session in **Bypass permissions** you can choose never to be asked (see **Permissions**).',
        ],
      },
      {
        heading: 'Sessions started elsewhere',
        points: [
          'With the Mother Claude plugin installed (**Sessions started elsewhere**), a permission request from a terminal or VS Code session shows here while the session shows its own dialog. Whoever answers first wins; the other prompt goes away.',
          'Without it, those requests show under **Waiting where it runs**, and while nothing waits the **Inbox** says where to install it.',
          'A session in **Bypass permissions** asks almost nothing, so few requests reach you.',
        ],
        links: [{ label: 'See Sessions started elsewhere', path: '/help/foreign-sessions' }],
      },
      {
        heading: "Hear about it when you're away",
        points: [
          'Push notifications tell your phone about requests, questions, plans and finished turns, even with the app closed.',
          'Requests from the browser extension and the HTTP API appear here too, as the same cards.',
        ],
        links: [
          {
            label: 'See Use it from your phone',
            path: '/help/phone',
            fragment: 'push-notifications',
          },
        ],
      },
    ],
  },
  {
    id: 'permissions',
    title: 'Permissions',
    icon: 'shield',
    group: 'sessions',
    summary:
      'Let Claude do what you trust without asking you each time, and change it whenever you like.',
    intro:
      'A permission is an answer Mother Claude remembers for you. When Claude asks to run a command or change a file, choose **Allow for…** instead of **Allow once**: requests like it are allowed from then on, as far as you said. Anything else, and anything dangerous, still asks.',
    keywords: [
      'permissions',
      'allow for',
      'always allow',
      'sessions without asking',
      'remember',
      'rules',
      'patterns',
      'standing grant',
      'ask for everything',
      'pause',
      'stop asking',
    ],
    sections: [
      {
        heading: 'Remember an answer',
        steps: [
          'On a request, press **Allow for…**.',
          'Choose how far it goes: **In this session**, **In … (every session)** for its project, or **Everywhere on this Mac** (**Everywhere on this PC**).',
        ],
        points: [
          'It runs at once, and requests like it stop asking where you chose. Each choice says what it covers, such as “Any Bash command, in every session of shop.”',
          'A command for another of your computers offers **Commands from this session**, **Commands from …** and **Every command on …**; a task handed to one offers **Tasks from …** the same way.',
          "A request a permission allows shows no card: the session's timeline says **Allowed by your permission** and which one.",
        ],
      },
      {
        heading: 'Allow only some',
        intro:
          'A choice without patterns allows every use of the tool there: every Bash command, every file change. To allow less, press **Only matching…**. Its rows start from what Claude asked.',
        terms: [
          {
            term: 'Commands',
            text: 'The words a command starts with: `cargo test` covers `cargo test --lib`, never `cargo test-foo`. A command that chains or redirects (`;`, `&&`, `|`, `>`, `$(`) always asks.',
          },
          {
            term: 'Files',
            text: 'Paths in the project: `src/**` is everything under `src`, `*.md` every Markdown file.',
          },
          { term: 'Sites', text: 'A site, or every site under one: `docs.rs`, `*.github.com`.' },
        ],
        steps: [
          'Change the rows: **Add a pattern** adds one (up to 20), × removes one.',
          'Under **Where it applies**, pick the session, the project or everywhere.',
          'Press **Allow and remember**.',
        ],
      },
      {
        heading: 'Who may remember what',
        points: [
          'Anyone who may answer a request may remember it **In this session**.',
          'A project, or everywhere, needs the desktop app or a phone allowed dangerous actions (**Phone & devices**). Elsewhere those choices are greyed out and say where to answer instead.',
          'Dangerous actions always ask: their card says **Can’t be remembered** and offers **Allow once** only. There are two exceptions, both for the desktop app or a device allowed dangerous actions: a message to a session that runs without permission prompts, where the permission says so (**Also sessions without permission prompts**), and what Claude Code still asks in **Bypass permissions** (below).',
        ],
      },
      {
        heading: 'Never be asked in Bypass permissions',
        intro:
          'Even in **Bypass permissions** Claude Code asks before a few risky commands, such as one that deletes a folder it can’t name for sure. If you don’t want to be asked about those either, say so once. It is off until you do, and takes the desktop app or a device allowed dangerous actions.',
        terms: [
          {
            term: 'One session or project',
            text: 'On such a request, press **Allow for…**, then **Never ask this session** or **Never ask any session of …**.',
          },
          {
            term: 'A team',
            text: 'Tick **Never ask me, not even about dangerous actions** as you start it, or press **Never ask me…** on its page. **Never ask this team** on a role’s request does the same.',
          },
          {
            term: 'This computer',
            text: 'Turn on **Never ask sessions in Bypass permissions** in **Settings › Bypass permissions**. Each computer has its own. A session in a terminal or an editor is covered once Mother Claude’s plugin is installed (**Sessions started elsewhere**).',
          },
        ],
        points: [
          'These questions are Claude Code’s last safety check: without it a wrong command can delete the wrong folder before anybody sees it. Use it where the work is yours to lose.',
          'Some still ask, and their card says why: what touches Mother Claude’s own data, what a rule in Claude Code’s settings or a hook says to ask about, and everything while **Ask for everything** is on.',
          'Questions, plans, posting through your browser, and running something on another computer ask as before.',
          'To be asked again: **Remove** it in **Permissions**, or press **Ask me again** on the team’s page. What ran without asking shows on the session’s page as **Allowed without asking you**.',
        ],
        links: [
          { label: 'Open Settings', path: '/settings', fragment: 'bypass-permissions' },
          { label: 'Open Permissions', path: '/permissions' },
        ],
      },
      {
        heading: 'Change them later',
        steps: [
          'Open **Permissions**: in the sidebar on the desktop app, under **More** on a phone.',
          'Find the permission: they are grouped by computer, then by where they apply.',
          'Press **Edit** to change its patterns or where it applies, or **Remove** to be asked again.',
        ],
        points: [
          'Each one says what it allows, its patterns, how often it was used and when last.',
          '**Ask for everything** pauses them all: Claude asks before everything, and your permissions are kept until you switch it off.',
          'Allowing more (more or wider patterns, a project or everywhere) needs the same right as remembering it there.',
        ],
        links: [{ label: 'Open Permissions', path: '/permissions' }],
      },
      {
        heading: "Claude Code's own settings",
        points: [
          "Under the choices, **Or save it in Claude Code’s own settings** lists what Claude Code itself offers, such as a rule in `.claude/settings.local.json`. Those rules live in Claude Code's settings, not in **Permissions**.",
          "A request Mother Claude can't remember shows **Always…** instead, when Claude Code offers anything.",
        ],
      },
    ],
  },
  {
    id: 'new-session',
    title: 'Start a new session',
    icon: 'plus',
    group: 'sessions',
    summary: 'Start a session Mother Claude runs, with full control from any device.',
    intro:
      'Sessions started from **New session** are owned by Mother Claude: approvals, questions, interrupts and model switches all work from this computer and your phone.',
    keywords: ['start', 'launch', 'create', 'spawn', 'project', 'first prompt'],
    sections: [
      {
        heading: 'Start one',
        steps: [
          'On **Sessions**, press **New session**.',
          'Pick a project under **Project**, or type a path under **Or any folder on this computer** (desktop app).',
          'With several Claude accounts, check **Runs under**.',
          'Under **Options**, pick a **Model**, **Effort** and **Permissions**, or leave them on **Default** to use your own Claude settings.',
          'Optional: write a **First prompt**, and press **Add images** to attach some.',
          'Press **Start session**.',
        ],
        tips: [
          'Images can be PNG, JPEG, GIF or WebP: up to 10, 5 MB each.',
          '**Model** lists what Claude Code offers your account, each model by its id (such as `claude-opus-5-6`). Under **Always the newest**, a choice such as **Newest Opus** goes on to mean the next Opus.',
          'If the ChatGPT app is on this computer, **Assistant** chooses between Claude and ChatGPT.',
        ],
        links: [
          { label: 'Open New session', path: '/new' },
          { label: 'Talk to ChatGPT', path: '/help/chatgpt' },
        ],
      },
      {
        heading: 'Which account it runs under',
        points: [
          "With several accounts, **Runs under** starts on the project's account, or on the default for new sessions.",
          "An account that can't run here (signed out, or no token on this computer yet) is greyed out.",
        ],
        links: [{ label: 'See Claude accounts', path: '/help/accounts' }],
      },
      {
        heading: 'From a phone',
        points: [
          'Pick one of the recent projects: typing any folder is for the desktop app.',
          'A new session starts only in a folder Claude Code already trusts on your computer (opened there once). Otherwise you see `untrusted_cwd`: open the folder in Claude Code on the computer once.',
          '**Bypass permissions** can be chosen only in the desktop app, or on a device allowed dangerous actions.',
        ],
      },
    ],
  },
  {
    id: 'chatgpt',
    title: 'Talk to ChatGPT',
    icon: 'sparkle',
    group: 'sessions',
    summary:
      'Use the ChatGPT on this computer beside Claude: for writing, pictures or another opinion.',
    intro:
      'With the ChatGPT app installed and signed in, you can talk to ChatGPT here. Its conversations are in the same list as your Claude sessions, ask you in the same cards and work from your phone. They use your own ChatGPT plan, and what ChatGPT reads goes to OpenAI, as in its app.',
    keywords: ['openai', 'gpt', 'codex', 'image', 'picture', 'draw', 'write', 'post', 'assistant'],
    sections: [
      {
        heading: 'Turn it on',
        steps: [
          'Install the ChatGPT app from chatgpt.com/download and sign in to it. On Windows, install Codex, OpenAI’s command-line program, and sign in to that instead.',
          'In the desktop app, open **Accounts** and press **Use ChatGPT** under **ChatGPT**.',
          "If nobody is signed in, press **Sign in**: ChatGPT's own page opens in your browser.",
        ],
        points: [
          'It uses your ChatGPT plan, never an API key. **Accounts** › **Usage** shows how much of its 5 hours and its week is used. The ChatGPT app uses the same plan, and pictures use more of it than text.',
          'There is no sign-out here: it would sign the ChatGPT app out too.',
        ],
        links: [{ label: 'Open Accounts', path: '/accounts' }],
      },
      {
        heading: 'Start a conversation',
        intro:
          'The quickest way: open **ChatGPT** in the menu, write what you want and press **Start**. To choose more:',
        steps: [
          'Press **New session** and choose **ChatGPT** under **Assistant**.',
          'Pick a project, and ChatGPT works in that folder. With **No project** it works in a folder of its own, **Mother Claude** in your home folder. **Accounts** changes which one, in the desktop app.',
          'Under **Options**, choose a **Model**, an **Effort** and **What ChatGPT may do**, or leave them as they are.',
          'Write the first prompt and press **Start session**.',
        ],
        tips: [
          'A message you send while ChatGPT works goes into the same answer. **Send now** stops what it is doing and starts with your message.',
          'You can schedule a prompt for it, as for a Claude session.',
        ],
        links: [
          { label: 'Open ChatGPT', path: '/chatgpt' },
          { label: 'Open New session', path: '/new' },
        ],
      },
      {
        heading: 'From a computer without ChatGPT',
        intro:
          'When one of your computers has ChatGPT and another does not, the other one uses it too. Both must be on and paired.',
        points: [
          'Open **ChatGPT** in the menu, or choose **ChatGPT** in **New session**: the conversation starts on the computer that has it. The page names that computer, and you drive the conversation from where you are.',
          "A Claude session can ask it and have it make pictures, as on a computer that has it. The picture is saved into that session's own project, and the card says whose ChatGPT makes it.",
          'It uses the ChatGPT plan signed in on that computer. **Accounts** shows which computer it is and how full the plan is.',
          'It needs the **Drive** permission, which that computer gives this one under **Computers**.',
          "This computer's own ChatGPT comes first when it is ready. Otherwise the computer whose ChatGPT has the most of its plan left is used, and when none can, you read what each one lacks.",
        ],
        links: [
          { label: 'Open Computers', path: '/computers' },
          { label: 'What each computer may do', path: '/help/machines-permissions' },
        ],
      },
      {
        heading: 'What it may do',
        terms: [
          {
            term: 'Read only',
            text: 'It reads the folder and changes nothing. It asks before it does more.',
          },
          {
            term: 'Work in this folder',
            text: 'It changes files in the folder. It asks before anything outside it, and before it uses the network.',
          },
          {
            term: 'Full access',
            text: 'It does everything without asking. Only the desktop app, or a device allowed dangerous actions, can choose it.',
          },
        ],
        points: [
          'It asks in a card, as Claude does: with the command, or with every file and its changes. **Allow for…** and your saved permissions work the same.',
          'Change it above the message box whenever you like. It holds from the next answer on.',
          "ChatGPT's own control of your browser and your computer stays off in these conversations. For websites it has your browser through Mother Claude's extension, by the same rules as Claude.",
        ],
        links: [
          { label: 'How approvals work', path: '/help/approvals' },
          { label: 'How permissions work', path: '/help/permissions' },
        ],
      },
      {
        heading: 'Pictures',
        points: [
          'Ask for a picture in your own words. It appears in the conversation; press it to see it at full size.',
          '**Save to the project** puts it into the folder `pictures` of the project. It never replaces a file.',
          'You can send ChatGPT pictures too: attach them to a message.',
        ],
      },
      {
        heading: 'When its plan is used up',
        intro:
          'ChatGPT stops until its 5 hours or its week start again. Claude goes on in its place, so that nothing stands still.',
        points: [
          'A conversation goes on in a Claude session in the same folder, which knows what was said. The conversation shows where, with **Open it**, and what you write in it meanwhile goes there. So does a conversation you start then.',
          'A role of a team is Claude’s until there is room again. Between two tasks it is ChatGPT’s then, in the conversation it had. Its card says until when, and **Keep Claude** makes it stay.',
          'Claude goes on with the newest Opus, effort **Max** and **Bypass permissions**. Change that in the desktop app: **Accounts**, under **ChatGPT**. There you also turn it off, so that everything waits.',
          'What another session asked, or a device not allowed dangerous actions, Claude does with **Accept edits**: it asks before it runs a command. Where it already goes on with **Bypass permissions**, they cannot write to it.',
          'What was said to ChatGPT goes to Anthropic then.',
          'Pictures wait: Claude cannot make them.',
          'In a project, Claude goes on only where you have used Claude Code before. Elsewhere the conversation says so: ask again once there is room.',
        ],
        links: [{ label: 'Open Accounts', path: '/accounts' }],
      },
      {
        heading: 'With your Claude sessions',
        intro:
          'Claude knows your code; ChatGPT writes and draws. They can ask each other, and you decide what goes from one to the other.',
        terms: [
          {
            term: 'In a ChatGPT conversation',
            text: '"Ask the session shop-app what is new in this version, then write a short post about it, with a picture."',
          },
          {
            term: 'In a Claude session',
            text: '"Ask ChatGPT for three names for this feature", or "Have ChatGPT make a banner from logo.png, 3:1, and save it in docs/img".',
          },
        ],
        points: [
          "**Work with ChatGPT on this…** in a session's **⋮** menu starts a ChatGPT conversation that knows which session to ask.",
          "The first time, a card asks you. It says whose words go to which company: Claude's to OpenAI, or ChatGPT's to Anthropic.",
          'To stop the asking, choose **Allow for…** on the card, or turn on **Also between Claude and ChatGPT** in **Settings › Sessions working together**.',
          'ChatGPT asks before it sees which sessions you have. It gets their names and projects, never their folders.',
          "A picture made for a Claude session is saved into that session's folder, in `pictures` unless you say where. It never replaces a file.",
          'When a picture must have an exact size, such as 1200 x 630 for a link preview, say so. ChatGPT only comes near it, so Mother Claude scales the file to that size and cuts off evenly what stands over. It still says that AI made it.',
          'ChatGPT runs no commands on your other computers. It can run a role in one of your teams.',
        ],
        links: [{ label: 'How sessions work together', path: '/help/sessions-together' }],
      },
      {
        heading: 'Together with the ChatGPT app',
        points: [
          'A conversation started here is in the ChatGPT app too. It stays there when you **Take it out of this list**.',
          'To go on here with one from the app: **New session**, **ChatGPT**, **Go on with a conversation from the ChatGPT app…**.',
          'Only one of the two can write in a conversation at a time. Mother Claude lets go of it 10 minutes after the last answer, or at once with **Close it here** in its menu.',
          'If the app has it open, **Go on in a copy** continues it here, and the first one stays as it is.',
        ],
      },
      {
        heading: 'What is different from a Claude session',
        points: [
          'There are no slash commands, plugins, ultracode or pause. **Interrupt** stops it.',
          'It stays on the computer it was started on: Mother Claude does not move it, copy it to another computer or back it up.',
          'It is never reachable through the HTTP API.',
        ],
      },
    ],
  },
  {
    id: 'sessions-together',
    title: 'Sessions working together',
    icon: 'sessions',
    group: 'sessions',
    summary:
      'Let a session read, message, ask or start your other sessions, on this computer or your other ones.',
    intro:
      "With Mother Claude's tools, a Claude Code session or a ChatGPT conversation can work with your other sessions: find them, read what one said, send it a message, ask it something and wait for the answer, or start a new session in a project. It works for sessions on this computer and on your other computers.",
    keywords: [
      'session_list',
      'session_read',
      'session_send',
      'session_ask',
      'session_start',
      'another session',
      'talk to',
      'share',
      'collaborate',
      'cross-session',
    ],
    sections: [
      {
        heading: 'Ask a session to do it',
        steps: [
          'In a session, ask for it in your own words, such as "Ask the session f6a178a5 how it set up the dubbing" or "Start a session in multilingual-dubbed-video on DESKTOP-PC and ask it to run the tests".',
          'The session uses the tools: `session_list` finds the others, `session_read` reads one, `session_send` sends a message, `session_ask` asks and waits for the answer, `session_start` starts a new session.',
          'Answer the card that appears (below).',
        ],
        tips: [
          'A session is named by its id, the first 8 characters of it, or its exact name.',
          'Sessions get the tools as they get the browser and the task board: see **Claude Code tools**.',
        ],
        links: [{ label: 'See Claude Code tools', path: '/help/claude-code-tools' }],
      },
      {
        heading: 'What the other session gets',
        points: [
          'Every message starts with a line that names the session it comes from, its project and computer, and how to answer.',
          "`session_ask` waits for the end of the other session's turn and returns its answer: 5 minutes unless the session asks for longer, 30 at most. If it is still working then, `session_read` shows the answer later.",
          'When the answer may take longer, the session can ask in the background: it goes on working or ends its turn, and the answer comes to it by itself as a message. Mother Claude waits for it for up to a day, also after a restart. A session that has ended gets the answer once you go on with it.',
          'A session that ended is continued with the message, as a session Mother Claude runs. If another app still holds it, a copy continues as a new session.',
          'A session never reads, messages or asks itself.',
        ],
      },
      {
        heading: 'Approve it, or allow it from now on',
        points: [
          'Reading, messaging, asking and starting each show a card on the session that asks: which session, where, and the message.',
          'Press **Allow once**, or **Allow for…** and choose **With … only** for these two sessions, both ways, **From this session**, **From …** for its project, or **From every session on this Mac** (**From every session on this PC**). A project or every session needs the desktop app or a device allowed dangerous actions.',
          'To never be asked, turn on **Let sessions talk to each other without asking** in **Settings › Sessions working together**. It stays on until you turn it off there.',
          'A message to a session that runs without permission prompts (**Bypass permissions**) is marked **dangerous**: only the desktop app or a device allowed dangerous actions can allow it. Remembering it covers such sessions too, and says so: **Also sessions without permission prompts**. In Settings, that is **Also sessions that run without permission prompts**.',
          'Between Claude and ChatGPT, the card also says whose words go to which company. Only a permission that says so covers it: one saved from such a card, or **Also between Claude and ChatGPT** in Settings.',
          'When Claude Code asks first whether a session may use these tools, the same permission answers that too: one card at most.',
          'What you allowed is on **Permissions**, as **Talking to other sessions**, and in **Settings › Sessions working together**, where **Remove** takes one back.',
        ],
        links: [
          { label: 'Open Permissions', path: '/permissions' },
          { label: 'Open Settings', path: '/settings' },
        ],
      },
      {
        heading: 'On your other computers',
        points: [
          'A session finds the sessions your other computers show on this one, and any other one there by its id.',
          'Reading needs the **See** permission that computer gave this one; messaging, asking and starting need **Drive**.',
          'A new session there starts only in a folder Claude Code already used on that computer.',
        ],
        links: [{ label: "See Use another computer's sessions", path: '/help/machines-sessions' }],
      },
      {
        heading: 'Which sessions a message reaches',
        points: [
          'Sessions Mother Claude runs, ChatGPT conversations, and conversations of the HTTP API: at once.',
          'Sessions started in a terminal, VS Code or JetBrains: through the Mother Claude plugin, at their next step, or typed into their tmux pane.',
          'Each read, message, question and start is kept in the audit log with the sessions and the computer, never the text.',
        ],
      },
    ],
  },

  // ───────────────── Settings and connections: the phone, sessions elsewhere
  {
    id: 'phone',
    title: 'Use it from your phone',
    icon: 'phone',
    group: 'settings',
    summary:
      'Pair a phone on your Wi-Fi, trust the certificate, add it to the Home Screen, get push.',
    intro:
      'Your phone opens the same dashboard as the desktop app, served by your computer. Pair it once on your home Wi-Fi; for access from anywhere, see Internet access.',
    keywords: [
      'pair',
      'qr',
      'code',
      'wifi',
      'lan',
      'iphone',
      'android',
      'certificate',
      'push',
      'notifications',
      'devices',
      'remote',
    ],
    sections: [
      {
        heading: 'Pair a phone on the same Wi-Fi',
        steps: [
          'In the desktop app, open **Phone & devices**.',
          'Under **Pair a phone**, choose **Same Wi-Fi**.',
          'Press **Show pairing code**. A QR code and a 12-character code appear.',
          "Scan the QR code with the phone's camera.",
          'The phone opens your sessions, paired.',
        ],
        tips: [
          "Can't scan? Open the address shown under the code on the phone and type the code on its **Pair this device** page, then press **Pair**.",
          'A code works once and expires after 5 minutes. With several network addresses, pick the one the phone can reach under **Address**.',
        ],
        notes: [
          'A **Same Wi-Fi** code works only on your own network. Pair only on a network you control.',
        ],
        links: [{ label: 'Open Phone & devices', path: '/devices' }],
      },
      {
        heading: "Trust your computer's certificate",
        intro:
          'At home the phone connects over HTTPS with a certificate your computer made, so it warns once ("not private"). Trusting it turns on live updates on iPhone, the Home Screen app and push notifications.',
        steps: [
          "On the phone's Pair page, open **Trust this Mac (recommended)**.",
          'iPhone or iPad: tap **Download the profile**, then install it under Settings › General › VPN & Device Management.',
          'iPhone or iPad: under Settings › General › About › Certificate Trust Settings, turn on full trust for “Mother Claude”.',
          "Android: tap **Download the Mac's certificate** and install it under Settings › Security › Install a certificate › CA certificate.",
          'Reload the page.',
        ],
        points: [
          "**Phone & devices** on the desktop app shows the certificate's fingerprint, so you can compare it with what the phone shows.",
          'This certificate can only vouch for private addresses, so it cannot be used to impersonate a public website.',
        ],
      },
      {
        heading: 'Add it to the iPhone Home Screen',
        intro:
          'An app added to the Home Screen keeps its own storage, separate from Safari, so it pairs on its own.',
        steps: [
          'In Safari, tap Share › Add to Home Screen.',
          'In a paired Safari tab, open **More › Settings** and press **Set up the Home Screen app**.',
          'Open the app from the Home Screen.',
          'Type the code on its Pair page and press **Pair**.',
        ],
        tips: [
          'The code works once, for 5 minutes, and only for this device. The same code pairs this phone at another address too, such as your tunnel.',
        ],
      },
      {
        id: 'push-notifications',
        heading: 'Push notifications',
        intro:
          'Push reaches your phone even when the app is closed. It needs a trusted HTTPS address: your tunnel address, or your home address once the certificate is trusted. On iPhone it works only in the Home Screen app.',
        steps: [
          'On the phone, open **More › Settings**.',
          'Under **Notifications**, press **Enable** next to **Push notifications**.',
          'Allow notifications when the browser asks.',
          'Pick the events you want: **Permission requests**, **Questions**, **Plans**, **Finished**, **Failures**, **When Claude asks** and **Waiting for you**.',
          'Press **Send a test**.',
        ],
        points: [
          '**Show details** adds the command or question to a notification.',
          'For one session: open its **⋮** menu and choose **Follow** or **Mute**, or **Notify me when this turn finishes**.',
          'Nothing is pushed to a device that has the app open in front of you, and bursts from one session are combined.',
          'The desktop app needs no push: it shows everything live.',
        ],
        notes: ['Your computer sends every notification, so it has to be awake and online.'],
      },
      {
        heading: 'What a phone can do',
        points: [
          'The tabs at the bottom are **Sessions** (with **Agents** and **Projects** as tabs), **Inbox**, **Teams** (with **Templates** and **Capacity**) and **More**: under **Connections**, **Computers**, **Phone & devices**, **Browser** and **HTTP API**; under **Manage**, **Accounts** (with **Usage** and **Recent changes**), **Backups**, **Permissions** and **Settings** (with **Claude Code tools**); then **Help**.',
          'Watch every session, answer approvals, questions and plans, send messages and images, start sessions and continue them.',
          'Pairing devices, internet access, what each device may do and installing the plugin are changed only in the desktop app.',
          'Dangerous actions need a grant for this device in the desktop app (**Phone & devices**, under **Paired devices**).',
        ],
      },
      {
        heading: 'Phone & devices on a phone',
        intro:
          'On a phone, **Phone & devices** shows this phone and every device paired with your computer, read only.',
        terms: [
          {
            term: 'This device',
            text: 'Its **Name**, the **Network** it reaches your computer through, and whether it may take **Dangerous actions** there.',
          },
          {
            term: 'Paired devices',
            text: 'Every paired device, this one first: online, or when it was last seen, and the dangerous actions it may take.',
          },
        ],
      },
      {
        heading: 'Unpair this phone',
        steps: [
          'On the phone, open **More › Settings**.',
          'Under **Connection**, press **Unpair this device**.',
          'Press **Tap again to unpair**.',
        ],
        points: [
          'Its push notifications stop and the desktop app forgets it. You can also revoke it on the desktop app, under **Phone & devices**.',
        ],
      },
    ],
  },
  {
    id: 'internet',
    title: 'Internet access and devices',
    icon: 'shield',
    group: 'settings',
    summary: 'Reach your computer through a tunnel, approve devices, and manage their rights.',
    intro:
      'Away from home, your phone reaches your computer through a tunnel you run (Tailscale, ngrok or Cloudflare). Mother Claude never opens a port to the internet itself, and internet access is off until you turn it on.',
    keywords: ['tunnel', 'tailscale', 'ngrok', 'cloudflare', 'remote', 'away', 'revoke', 'grant'],
    sections: [
      {
        heading: 'Turn on internet access',
        where: 'desktop',
        steps: [
          'Open **Phone & devices**.',
          'Under **Internet access**, turn on **Allow access through a tunnel**.',
          'Under **Start a tunnel**, copy the command for the tunnel you use.',
          'Run it in a terminal on your computer.',
          'Wait for the address to show under **Public address**.',
        ],
        terms: [
          {
            term: 'Tailscale Serve',
            text: 'Recommended: only devices signed in to your tailnet can reach it.',
          },
          { term: 'ngrok', text: 'A random address, or your static domain.' },
          {
            term: 'Cloudflare quick tunnel',
            text: 'A new address every run, so phones have to pair again.',
          },
          { term: 'Tailscale Funnel', text: 'Public: anyone can reach the address.' },
        ],
        tips: [
          'Mother Claude finds the address of ngrok, Cloudflare quick tunnels and Tailscale by itself. For any other tunnel, type its `https://` address under **Or enter it yourself**.',
        ],
        links: [{ label: 'Open Phone & devices', path: '/devices' }],
      },
      {
        heading: 'Pair a phone through the internet',
        where: 'desktop',
        steps: [
          'Under **Pair a phone**, choose **Internet**.',
          'Press **Show pairing code**.',
          'Scan it with the phone (on mobile data, for example). The phone shows 4 digits.',
          'In the desktop app, **Approve a new device?** opens by itself; or press **Approve…** on its card in the **Inbox**.',
          'Type the 4 digits the phone shows in **Number shown on the device**, and press **Approve**.',
        ],
        points: [
          'Nobody gets in through the internet without you typing those digits on your computer. Three wrong tries deny the request.',
          'A phone paired at home starts unpaired at the tunnel address, because browsers keep storage per address. Where it is paired, press **Settings › Set up the Home Screen app** for a code, and type it on the Pair page at the new address.',
        ],
      },
      {
        heading: 'Tailscale addresses',
        points: [
          "**Also listen on Tailscale** serves the dashboard on your computer's Tailscale address (100.x.y.z) too.",
          'A request there counts as coming from the internet: **Same Wi-Fi** codes are refused, and the internet grant applies.',
        ],
      },
      {
        heading: 'Turn internet access off',
        steps: ['Under **Internet access**, turn off **Allow access through a tunnel**.'],
        points: [
          'That stops the tunnel port and cuts every connection that came through it.',
          'Point tunnels at port 6726, as the commands under **Start a tunnel** do. A tunnel pointed at 6725 instead keeps working after you switch this off.',
        ],
      },
      {
        heading: 'Manage paired devices',
        where: 'desktop',
        intro:
          '**Paired devices**, on **Phone & devices**, lists every device with its platform, how and when it last connected, and its open connections.',
        terms: [
          { term: 'The pencil', text: 'Renames the device.' },
          {
            term: 'Revoke',
            text: 'Press it twice (**Tap again to revoke**). The device is cut off at once and has to pair again.',
          },
          {
            term: 'Allow dangerous actions (LAN)',
            text: 'Lets the device do what is otherwise kept for the desktop app, while it is on your home network.',
          },
          {
            term: '… over the internet',
            text: 'The same through a tunnel or a Tailscale address. Leave it off unless you really need it: with it, a stolen phone could run anything on your computer.',
          },
        ],
        points: [
          'Dangerous actions are bypass-permissions mode, rules saved to settings, removing sessions, raw terminal keys, and approving commands flagged dangerous. They are off for every device by default.',
          'Devices unused for 30 days are unpaired automatically.',
          'Every new device, and every dangerous action a device takes, shows a notice in the desktop app.',
        ],
      },
      {
        id: 'warnings-on-the-remote-page',
        heading: 'Warnings under Internet access',
        terms: [
          {
            term: "ngrok's inspector is recording",
            text: 'Restart ngrok with `--inspect=false`, as the ngrok command under **Start a tunnel** does.',
          },
          {
            term: "The quick tunnel's address changes",
            text: 'Phones have to pair again and push stops. Use Tailscale, an ngrok static domain or a named Cloudflare tunnel.',
          },
          { term: 'Tailscale Funnel is public', text: 'For your own devices, use Serve.' },
          {
            term: 'A tunnel points at the API port',
            text: "Anyone who finds the address could try to drive Claude, so the API's tokenless mode is off until that tunnel stops.",
          },
          { term: 'A raw TCP tunnel', text: 'Use an HTTP tunnel instead.' },
        ],
      },
    ],
  },
  {
    id: 'foreign-sessions',
    title: 'Sessions started elsewhere',
    icon: 'plug',
    group: 'settings',
    summary:
      'Answer and message terminal, VS Code and JetBrains sessions with the plugin, or tmux.',
    intro:
      'Mother Claude shows every Claude Code session on your computer, whatever started it, and you can watch them right away. To answer and message the ones you started in a terminal, VS Code, JetBrains or Claude Desktop, install the Mother Claude plugin under **Sessions started elsewhere**.',
    keywords: [
      'foreign',
      'foreign-session control',
      'plugin',
      'hooks',
      'hooks plugin',
      'vs code',
      'jetbrains',
      'terminal',
      'tmux',
      'reload-plugins',
      'background job',
    ],
    sections: [
      {
        id: 'install-foreign-session-control',
        heading: 'Install the Mother Claude plugin',
        where: 'desktop',
        steps: [
          'Open **Sessions started elsewhere**.',
          "On your Claude account's row, press **Install** (a token account uses the first row, the Default's).",
          'Wait until **Plugin** says **On**.',
          'In each session that was already running, type `/reload-plugins` (or restart it).',
        ],
        points: [
          "It installs the Mother Claude plugin with Claude Code's own `claude plugin install`. Your `settings.json` and your own hooks are never touched.",
          'New sessions report in by themselves: **Sessions reporting** counts them. Below the table, a line counts the running sessions started before the install, which still need `/reload-plugins`.',
          'With Mother Claude closed, your sessions behave exactly as before.',
        ],
        tips: [
          'From a session you can only watch, **Set up Sessions started elsewhere** (under its message box, or beside what does not work and why) opens the same page. On a phone, the same place says what to press on your computer.',
        ],
        notes: [
          "**Install** is greyed out when Claude Code's `claude` command is not found. Install Claude Code, or start the app from a shell where `claude` works.",
        ],
        links: [{ label: 'Open Sessions started elsewhere', path: '/elsewhere' }],
      },
      {
        heading: 'One table for every account',
        intro:
          "Each Claude account that keeps its own folder has its own copy of the plugin, so **Sessions started elsewhere** has a row for each: the Default first, then each directory account. A token account uses the Default's folder, and its row.",
        terms: [
          { term: 'Claude account', text: 'The account, and the folder the plugin goes in.' },
          {
            term: 'Plugin',
            text: '**On**, **Installed, switched off** (there, but doing nothing) or **Not installed**, with its version.',
          },
          {
            term: 'Sessions reporting',
            text: 'Running sessions whose plugin reports to Mother Claude.',
          },
          { term: 'Last hook event', text: 'When the plugin last reported something.' },
        ],
        points: [
          "In the desktop app, each account's **Sessions started elsewhere** line on **Accounts** leads there too.",
          'On a phone the table is read only: installing and uninstalling are done in the desktop app.',
        ],
      },
      {
        heading: 'What works through the plugin',
        points: [
          "Approve permissions and answer questions and plans. The session's own dialog stays: whoever answers first wins.",
          "Send messages. They arrive at Claude's next tool call or at the end of its turn, and an idle session is woken to read them. They reach Claude but don't show in the session's own window; only Claude's reply does.",
          'Interrupt. It lands at the next tool call.',
          'Model, effort and slash commands cannot be changed this way, and the permission mode only together with an approval (a plan, for example). **Continue here** gives you all of them.',
        ],
      },
      {
        heading: 'Sessions in tmux',
        points: [
          "Mother Claude types into the session's tmux pane, so messages, slash commands and Esc work as if you typed them.",
          'It refuses while a dialog is open, so it never answers one by accident. Answer it, or open **Terminal view**.',
          'Without the plugin, approvals there are answered with keys, under **Terminal view** in the session menu.',
          '`/compact`, `/clear`, `/context`, `/usage`, `/cost`, `/status`, `/todos`, `/model`, `/effort`, `/rename` and `/btw` work from any device. Other commands, keys and a leading `!` need a device allowed dangerous actions.',
        ],
      },
      {
        heading: 'Background jobs',
        points: [
          'Jobs started with `claude --bg` can be stopped, restarted and removed from their **⋮** menu, under **Its process**.',
          '**Terminal view** shows what the job prints.',
          'Typing into a job is experimental and needs a device allowed dangerous actions.',
        ],
      },
      {
        heading: 'Take a session over',
        intro: 'For full control of any session, use **Continue here**.',
        points: [
          'A session still running elsewhere goes on here as a new session, a copy you drive here; the original keeps running.',
          'An ended session resumes in place.',
        ],
        links: [{ label: 'See Continue here', path: '/help/messaging', fragment: 'continue-here' }],
      },
      {
        heading: 'Uninstall',
        where: 'desktop',
        steps: [
          'Open **Sessions started elsewhere**.',
          "On the account's row, press **Uninstall**.",
          'Press **Tap again to uninstall**.',
        ],
        points: [
          'The hooks that running sessions already loaded go quiet first; then Claude Code removes the plugin.',
        ],
      },
    ],
  },

  // ───────────────────────────────────────────────────── Your computers
  {
    id: 'machines-setup',
    title: 'Set up your computers',
    icon: 'monitor',
    group: 'machines',
    summary:
      'Connect your computers: the checks on each one, what fixes them, the test before it turns on, and what each tab of Computers holds.',
    intro:
      "Pair your computers, and from any of them you see and drive every computer's Claude Code sessions, and move a session, with its code, to another computer and back. It all happens on **Computers**, which is off until you set it up in the desktop app. The setup runs on each computer, because only a computer can check itself.",
    keywords: [
      'machines',
      'computers',
      'another computer',
      'second computer',
      'setup',
      'checks',
      'firewall',
      'local network',
      'relay',
      'health',
      'long paths',
      'full disk access',
      'daemon',
    ],
    sections: [
      {
        heading: 'What you need',
        points: [
          'Mother Claude, this version or newer, on each computer.',
          'Each computer switched on, with the internet or on the same network as the others.',
          "On Windows, an administrator's OK once, for the firewall.",
          'About 10 minutes, with each computer at hand.',
        ],
      },
      {
        heading: 'Run the setup',
        where: 'desktop',
        intro:
          'Open **Computers** and, on the **Off on this Mac** card (**Off on this PC** on Windows), press **Set up your computers**. Seven steps follow: **Next** and **Back** move between them, and **Go on with the setup** on that card brings you back to the one you left.',
        steps: [
          '**This Mac** (or **This PC**): fix what its checks find. Required ones come first.',
          '**Your computers**: pair each of your other computers.',
          "**Every computer**: each computer's checks, side by side.",
          '**What each may do**: what each computer may do on this one. Press **Save** after a change.',
          '**Accounts and folders**: your accounts and shared folders on every computer.',
          "**Options**: the relay, how a moving session's code travels and where it lands, and each project's own options.",
          '**Test, then turn on**: press **Run the test**, then **Turn on Computers**.',
        ],
        tips: [
          '**Turn on Computers** stays greyed out while a required check is left, and says how many. Until it is on, your computers only pair and run the setup and its test with each other: none sees, drives or moves the sessions of a computer where it is still off.',
          "The checks keep running afterwards: the head of **Computers** says how your computers stand (**All good**, or how many checks are recommended or required), each computer's card lists its checks that fail, with their fix, and a red dot on **Computers** in the sidebar says something broke again.",
        ],
        links: [
          { label: 'Open Computers', path: '/computers' },
          { label: 'See Pair your computers', path: '/help/machines-pair' },
        ],
      },
      {
        heading: 'What is checked',
        intro:
          'A **Required** check has to pass before it turns on; a **Recommended** one works, but worse. Each says why it matters, and its button fixes it or opens the right settings page.',
        terms: [
          {
            term: 'Mother Claude',
            text: 'Every computer needs a version that speaks the same protocol: a different one is required to update. A computer behind another one is recommended to: **Update Mother Claude** opens **Software updates**, and on another computer **Ask … to fix** shows it there.',
          },
          {
            term: 'Stays awake while used',
            text: 'A computer asleep cannot answer the others. **Keep awake while used** keeps it awake while a paired computer is connected; no system setting changes.',
          },
          {
            term: 'Starts when you sign in',
            text: 'After a restart, the others reach this computer only once Mother Claude runs again. **Turn on** makes it start when you sign in, in the tray, as **Settings › Startup and quitting** does.',
          },
          {
            term: 'Local Network access (Mac)',
            text: 'Without it, the Mac reaches your other computers only through the relay, even at home. Allow it when macOS asks, or press **Open Local Network settings** and switch Mother Claude on.',
          },
          {
            term: 'The firewall (Mac)',
            text: 'If it blocks Mother Claude, the others reach the Mac only through the relay. Press **Open Firewall settings** and allow Mother Claude.',
          },
          {
            term: 'The network type (Windows)',
            text: 'On a Public network, Windows blocks incoming connections. Press **Open network settings** and set your home or office network to Private.',
          },
          {
            term: 'The firewall (Windows)',
            text: "Without a rule, the others reach the PC only through the relay. **Allow through the firewall** adds one rule for Mother Claude, after Windows asks for an administrator's OK.",
          },
          {
            term: 'The relay',
            text: 'Across networks, your computers meet through it. Check its address, or pick the public relays under **Options**.',
          },
          {
            term: 'Paired computers',
            text: 'Only computers you paired work together. Each pair needs the same protocol and relay setting: **Use this setting everywhere** offers yours to the others, in their **Inbox**.',
          },
          {
            term: 'git',
            text: "A session's code moves through git, 2.30 or newer, on both computers: **Install the command line tools** on a Mac, **Install Git for Windows** on Windows.",
          },
          {
            term: 'Long paths (Windows)',
            text: "Git for Windows leaves out paths longer than 260 characters unless long paths are on. **Turn on for git** turns them on for you; Windows' own setting needs an administrator.",
          },
          {
            term: 'Claude Code',
            text: 'Sessions run in it, and one moved to an older version may not resume. **Update Claude Code** runs `claude update` when you press it.',
          },
          {
            term: 'Claude Code tools',
            text: "Sessions here run commands on your other computers through Mother Claude's tools. Recommended; once another computer lets this one run commands there, those tools wait for it, but the rest works without it. **Turn on** switches them on.",
          },
          {
            term: 'Each account',
            text: "Signed in on this computer. Only that account's sessions wait for it: the rest works without it. **Sign in…** starts its sign-in here.",
          },
          {
            term: 'Free space',
            text: "Moves land in Mother Claude's data folder first: 5 GB free is recommended.",
          },
        ],
        notes: [
          'The network checks are required only with **No relay**. With a relay they are recommended: your computers still meet, through the relay, more slowly.',
        ],
      },
      {
        heading: 'Accounts and folders',
        intro:
          'Set in the setup, and changed afterwards under **Computers › Options › Accounts and folders**.',
        points: [
          'An account is matched by its name on each computer, whatever the case of its letters, and the Default by the Default. A session moves to the account of the same name and runs only where it is signed in.',
          "Another computer sees only your accounts' names, kinds and whether they are signed in: never a token, an email or a folder.",
          'A shared folder is one folder on each computer, such as `~/development/projects` on a Mac and `D:\\development\\projects` on Windows: a project under it on one is the same project, at the same place, on the other.',
          "The setup proposes shared folders from your projects' git remotes: press **Use** to take one, or **Add a folder** to add your own. Your folder pairs from **Backups** are kept.",
          "A project only one computer has offers **Clone it on …** or **Clone it here**. A project with no git remote can't move with its code.",
          '**Sign in on …**, **Add it on …** and **Clone it on …** are asked of that computer: someone there confirms them, in its **Inbox**.',
        ],
        links: [
          { label: 'Open Options', path: '/computers/options', fragment: 'accounts-folders' },
        ],
      },
      {
        heading: 'Options',
        intro:
          'Set in the setup, and changed afterwards under **Computers › Options**: **General** (press **Change**) and **Each project**.',
        terms: [
          {
            term: 'Relay',
            text: "**Public relays (default)** work at once, anywhere. **Your own relay** is an `iroh-relay` you run, on a NAS or a small server: type its `https://` address and, if you like, its certificate's SHA-256, so only that certificate is taken (a self-signed one too). **No relay**: your computers meet on the same network only. A relay only ever carries encrypted traffic.",
          },
          {
            term: 'How code travels when a session moves',
            text: '**Computer to computer (default)**: straight to the other computer, nothing pushed anywhere. **Through your git remote**: hidden refs on your remote, deleted after the move unless you keep them; both computers need access to it without a password prompt.',
          },
          {
            term: 'Where the code lands',
            text: "**In the project folder, when it has no changes of its own (default)**, or **Always in a separate folder (a worktree), never the project folder**: a worktree in Mother Claude's data folder on the computer it goes to.",
          },
          {
            term: 'Keep awake',
            text: 'While another computer uses this one, Mother Claude keeps it awake. No system setting changes.',
          },
        ],
        points: [
          'Use the same relay on every computer (two computers on different relays may never meet), and best the same code options: a change here is offered to the others, in their **Inbox**, and each takes it when someone there presses **Use it here too** (or **Keep mine**). A move follows the options of the computer it starts from.',
          "**Each project** can move its code another way, and has a recipe: **After a move, ask Claude to run**, one command a line, for macOS, Windows and Linux. They go to Claude, which runs them through the session's own approvals. **Files git ignores that travel with it**, such as `.env.local`, go with each of its moves: they usually hold secrets, so adding one, and carrying them, need the dangerous right.",
          "**Check the remote** checks whether a project's git remote answers without a password prompt on each computer. It runs only when you press it, and again before each move through the remote.",
        ],
        links: [{ label: 'Open Options', path: '/computers/options' }],
      },
      {
        heading: 'Computers, tab by tab',
        intro: 'Once your computers are set up, **Computers** has four tabs:',
        terms: [
          {
            term: 'Overview',
            text: '**This Mac** (or **This PC**), then a card for each paired computer: how it is connected, its versions, how much memory and disk is free and how busy it is, its sessions (**Open its sessions**), its checks that fail with their fix, what each may do on the other (**Change**), **Rename**, **Revoke** and **Revoke everywhere**. Then **Pair your computers with each other** and **Copies**.',
          },
          {
            term: 'Code sync',
            text: 'The projects kept the same on two computers, and **Keep a project in sync…**.',
          },
          {
            term: 'Activity',
            text: 'What went between your computers: **Recent moves**, **Runs**, **Tasks** and **Team roles**. The chips at the top show one kind. Commands allowed without asking are in **Permissions**.',
          },
          {
            term: 'Options',
            text: '**General** (the relay, how code moves, copies, keeping awake), **Accounts and folders** and **Each project**, then **Run the setup again** and **Turn Computers off**.',
          },
        ],
        points: [
          '**This Mac** (or **This PC**) shows its versions, whether **Claude Code tools** are on, its checks that fail with their fix, and when they last ran: **Check again** runs them now. On a Mac it also shows the macOS permissions at a glance: **Permissions** opens their list.',
          '**What it has** on each card opens the rest: its sessions and how many more of a team fit, whether ChatGPT is ready there, how full each Claude plan is, and the programs on it with their versions (Docker, Node.js, Xcode and more). A session reads the same, so you can ask: *which of my computers has Docker and room for this build?* Only names, versions and numbers travel, and only to the computers you let see this one.',
          '**Claude Code’s background service** says whether it runs and how many background jobs it has. **Details** shows it, with the MCP servers configured for Claude Code and the background jobs.',
          'What your other computers ask of this one, a computer one of them introduces and a setting one suggests wait in the **Inbox**.',
          'On a phone, **Computers** is under **More**: pairing, the setup, permissions and options are changed in the desktop app.',
        ],
        links: [
          { label: 'Open Code sync', path: '/computers/sync' },
          { label: 'Open Activity', path: '/computers/activity' },
        ],
      },
    ],
  },
  {
    id: 'machines-pair',
    title: 'Pair your computers',
    icon: 'key',
    group: 'machines',
    summary: 'Pair two computers with a one-time code, and check the same six digits on both.',
    intro:
      'Two computers pair once, in their desktop apps: on the same network or across the internet, with no port to open and no tunnel to run.',
    keywords: ['pair', 'join', 'code', 'nearby', 'six digits', 'revoke', 'unpair', 'rename', 'key'],
    sections: [
      {
        heading: 'Pair two computers',
        where: 'desktop',
        steps: [
          'On the first computer, open **Computers** and press **Pair a computer**. An 8-character code appears: it works once, for five minutes.',
          'On the other computer, open **Computers** and press **Join…**.',
          'In **Join another computer**, type the code in **Code** and press **Join**.',
          'Check that both screens show the same six digits.',
          'On each computer, choose what the other may do on it, then press **The numbers match — Pair**.',
        ],
        tips: [
          '**Nearby** lists the computers on your network that show a code, so you can check which one shows it: you still type its code, as joining needs it. None nearby? The code works across the internet too.',
          'The setup has the same buttons in its **Your computers** step. Before the setup, **Computers** offers only **Set up your computers**.',
        ],
        links: [{ label: 'Open Computers', path: '/computers' }],
      },
      {
        heading: 'Across the internet',
        points: [
          'When the other computer joined over the internet, the first one does not show the digits: type the six the other computer shows, then press **Pair**.',
          'A wrong number ends the pairing, and nothing is paired. Start again with a new code.',
        ],
      },
      {
        heading: 'Why it is safe',
        points: [
          'Only someone with the code can start a pairing: the code finds the other computer, and proves you have it.',
          "The six digits come from both computers' keys, so a computer in the middle, even one that saw the code, would make the two screens show different numbers.",
          'Nothing is stored until both computers confirm.',
          'A paired computer is recognised by its key alone, kept in your Keychain or Windows Credential Manager. Reinstalling Mother Claude makes a new key: pair that computer again.',
        ],
      },
      {
        heading: 'Rename or revoke a computer',
        where: 'desktop',
        points: [
          "On **Computers**, each paired computer's card has **Rename** (its name on this computer) and **Revoke**.",
          '**Revoke**, then **Tap again to revoke**: this computer forgets the other and cuts its connections at once.',
          '**Revoke** works on this computer only. For a lost or stolen computer, use **Revoke everywhere** on any of your others: it is cut from all of them.',
          "**Turn Computers off** (**Computers › Options**) does not unpair, but while it is off a paired computer can only pair and run the setup with this one: it can't see, drive or move its sessions, and this one doesn't use the others'. **Revoke** forgets a computer.",
        ],
      },
    ],
  },
  {
    id: 'machines-more',
    title: 'Three computers or more',
    icon: 'monitor',
    group: 'machines',
    summary:
      'Pair a new computer with the others through one you have, cut a lost one from all of them, and keep their versions in step.',
    intro:
      'Each pair of your computers is paired on its own: one computer can introduce two others, but nothing is trusted for them. Revoking a lost computer everywhere, and the versions each one runs, are on **Computers** too.',
    keywords: [
      'third computer',
      'introduce',
      'introduction',
      'revoke everywhere',
      'lost',
      'stolen',
      'versions',
      'update',
      'older',
    ],
    sections: [
      {
        heading: 'Pair a new computer with the others',
        where: 'desktop',
        intro:
          'Pair the new computer with one of yours first (**Pair your computers**). That one then offers **Also pair … with …?** for each of your other computers the new one is not paired with, right after pairing and on **Computers**, under **Pair your computers with each other**.',
        steps: [
          'Press **Introduce them**. Both computers are told who the other is; nothing is paired yet.',
          'On each of the two, open the **Inbox**: under **Needs you**, **… introduces …** says which computer introduced which. Press **Pair with …**.',
          'Check that both screens show the same six digits. When one came over the internet, the other asks you to type them, as when you pair with a code.',
          'On each computer, choose what the other may do on it, then press **The numbers match — Pair**.',
        ],
        tips: [
          '**Not now** on either computer ends it there and tells the other: nothing is paired. While they pair, **Show the pairing** opens it again.',
          'An introduction waits ten minutes for both answers: after that, introduce them again.',
          'The setup has the same offers in its **Your computers** step.',
        ],
        links: [
          { label: 'Open Computers', path: '/computers' },
          { label: 'Open Inbox', path: '/inbox' },
        ],
      },
      {
        heading: 'Why an introduction is safe',
        points: [
          "The computer that introduces them passes on only each one's name, id, public key and last addresses: never a secret, and never what either may do.",
          'Each of the two connects to the other by the key it was told, and nothing else gets in for that introduction.',
          "The six digits come from both computers' keys, as with a code: a computer in the middle would make the two screens show different numbers.",
          'Each desktop decides and confirms on its own; until both have, nothing is stored. Trust is never passed on: being paired with a computer gives nothing on the computers it is paired with.',
        ],
      },
      {
        heading: 'Revoke a computer everywhere',
        where: 'desktop',
        intro:
          'For a lost or stolen computer: cut it from all your computers from any one of them.',
        steps: [
          "On **Computers**, find the computer's card and press **Revoke everywhere**.",
          'Press **Tap again to revoke everywhere**.',
        ],
        points: [
          'This computer forgets it and cuts its connections at once, and asks each of your other computers to do the same. Each does it at once, and shows a notice that you revoked it on all your computers.',
          'A computer that is off or away does it when it next connects, and lets it in until then: the **Inbox** says which ones still have to, under **To fix** (**… is not revoked everywhere yet**). **Dismiss** puts it away.',
          'It only ever removes trust: it adds nothing anywhere, and a computer can never use it to revoke the one that asked.',
        ],
      },
      {
        heading: 'Versions',
        points: [
          "Each computer's card on **Computers** shows its system, its Mother Claude, its protocol and its Claude Code.",
          'A computer that runs an older Mother Claude says so, with **Ask … to update**: that computer shows its **Software updates** page once someone there confirms it. When this computer is the older one, **Update it** opens **Software updates** here.',
          "An older computer also says what it can't do until it updates, such as **take tasks** or **keep code in sync**. Two computers on different protocols don't work together at all until one updates.",
          'An older Claude Code there has **Ask … to update** too; here, **Update it** runs `claude update`.',
        ],
      },
    ],
  },
  {
    id: 'machines-permissions',
    title: 'What another computer may do',
    icon: 'shield',
    group: 'machines',
    summary:
      'The permissions each computer gives the others, on the same network and over the internet.',
    intro:
      'Each computer decides what each of the others may do on it. You choose when you pair, and can change it later on **Computers**.',
    keywords: [
      'permissions',
      'grants',
      'see',
      'drive',
      'move',
      'run',
      'dangerous',
      'audit',
      'internet',
      'same network',
    ],
    sections: [
      {
        heading: 'The permissions',
        terms: [
          {
            term: 'See',
            text: 'List its sessions, read their transcripts, see their approvals and questions. On by default.',
          },
          {
            term: 'Drive',
            text: 'Send messages, answer ordinary approvals, interrupt, stop, and set model, effort and mode. On by default.',
          },
          { term: 'Move', text: 'Move sessions to this computer and away from it. On by default.' },
          {
            term: 'Run',
            text: "Run commands here for its sessions, in a work folder of their own, and take tasks they hand over, in a worktree of their own: this computer's copy of the project is never touched. Each is approved on the other computer. Off by default.",
          },
          {
            term: 'Dangerous',
            text: "Bypass permissions, approve tool calls flagged dangerous, send raw keys, carry a folder's trust and the files git ignores with a move, and run commands flagged dangerous. Off by default.",
          },
        ],
        points: [
          'Driving needs seeing; moving, running commands and dangerous actions need driving. Ticking one ticks what it needs; unticking one unticks what needs it.',
        ],
        links: [
          { label: 'See Run commands on another computer', path: '/help/machines-run' },
          { label: 'See Hand a task to another computer', path: '/help/machines-task' },
        ],
      },
      {
        heading: 'Same network or internet',
        points: [
          'Each permission has two columns: **Same network**, for a direct path on your local network, and **Internet**, for everything else, the relay included.',
          "A computer's card on **Computers** shows how it is connected now: **Direct (same network)**, **Direct (internet)** or **Through the relay (slower)**.",
        ],
      },
      {
        heading: 'Change them',
        where: 'desktop',
        steps: [
          'Open **Computers**.',
          "On the other computer's card, next to **On this Mac, … may** (or **On this PC, … may**), press **Change**.",
          'Tick or untick the boxes, then press **Save**.',
        ],
        points: [
          '**On …, this Mac may** shows what the other computer lets this one do. Only that computer can change it.',
          'The setup has the same table in its **What each may do** step.',
        ],
        links: [{ label: 'Open Computers', path: '/computers' }],
      },
      {
        heading: 'Dangerous actions through another computer',
        points: [
          "A dangerous action on another computer needs both: that computer's **Dangerous** permission for this one, and your own right here. A phone without the dangerous permission on this computer can't reach for it through this computer. A move you start from here for another computer's session comes back to this one from it: carrying a folder's trust or the files git ignores then needs each computer's **Dangerous** permission for the other.",
          "Every change another computer makes here is written to this computer's audit log, with who acted through it; a dangerous one also shows a notice here.",
          'With **Dangerous**, another computer can run anything here: give it only to a computer you trust as much as this one.',
          'With **Run**, another computer runs commands and starts Claude Code sessions here as you, each approved on that computer, not on this one: give it only to a computer you would let type into a terminal here.',
        ],
      },
    ],
  },
  {
    id: 'machines-sessions',
    title: "Use another computer's sessions",
    icon: 'sessions',
    group: 'machines',
    summary:
      "See and drive every computer's sessions from any of them, and start one on another computer.",
    intro:
      "Once two computers are paired and both have Computers on, each lists the other's Claude Code sessions. Open one and use it as if it ran here.",
    keywords: [
      'other computer',
      'machine filter',
      'computer filter',
      'chip',
      'inbox',
      'offline',
      'where',
      'new session',
      'phone',
      'remote control',
      'sync',
      'hide',
      'choose sessions',
    ],
    sections: [
      {
        heading: 'Find them',
        points: [
          "**Sessions** lists every computer's sessions. Another computer's have a chip with its name; this computer's have none.",
          'The **Computer** filter picks one computer: **All computers**, **This Mac** (or **This PC**), or another computer by name.',
          "On **Computers**, a computer's card says how many sessions it has and how many run; **Open its sessions** lists them.",
          '**Inbox** lists what waits on you everywhere, each request with its computer. Answer it here: the first answer wins, as with a phone.',
        ],
        links: [{ label: 'Open Sessions', path: '/' }],
      },
      {
        heading: 'Drive them',
        points: [
          "Open one: its page says **Runs on … — you drive it from here.** The message box, approvals, stop, model, effort and mode work as for this computer's sessions.",
          "Without the other computer's **Drive** permission, the page says **Runs on … — you can watch it from here.**, and what you try says why, for example **… lets this Mac watch its sessions, not drive them.**",
          'Switching its account, moving or copying it to another account or a storage, deleting it, showing its files and opening it in VS Code are done on the computer it runs on.',
        ],
      },
      {
        heading: 'Choose which sessions show here',
        intro:
          "Each computer chooses which of another's sessions it shows. It only changes what this computer lists: nothing is deleted or changed on the other one.",
        steps: [
          "On **Computers**, press **Choose sessions…** on the other computer's card.",
          'Pick **All of …’s sessions** (new ones show here too) or **Only the ones you choose** (a new one shows once you choose it).',
          'Tick or untick a session: it shows here, or stops showing, at once.',
        ],
        points: [
          "On one of its sessions' pages, the **⋮** menu has **Stop syncing to this Mac** (or **this PC**), and **Sync to this Mac** once it is hidden.",
          "While some of its sessions don't show, **Sessions** says so, for example **Showing 3 of …’s sessions**, with **Choose**.",
          "A hidden session goes on there, and what it asks doesn't reach this computer's **Inbox**: answer it there, or sync it again.",
        ],
        links: [{ label: 'Open Computers', path: '/computers' }],
      },
      {
        heading: 'Start a session on another computer',
        steps: [
          'Open **New session**.',
          'Under **Where**, pick the other computer.',
          'Pick a project, or type a path under **Or any folder on …** (desktop app).',
          'Press **Start on …**.',
        ],
        points: [
          "It runs under that computer's account for the folder, and you drive it from here.",
          'Claude Code must already trust the folder there: open it there with Claude Code once.',
        ],
        links: [{ label: 'Open New session', path: '/new' }],
      },
      {
        heading: 'When a computer is offline',
        points: [
          'Its sessions stay listed, greyed, under **On computers that are offline**, until it is back.',
          "A session's page says since when its computer is offline. What you see is from then, and sending waits until it is back.",
          'A computer asleep cannot answer: **Keep awake while used** keeps each one awake while another uses it.',
        ],
      },
      {
        heading: 'From a phone',
        points: [
          'A phone paired with any of your computers sees and drives all of them through it.',
          "A dangerous action on another computer needs the phone's dangerous permission on the computer it is paired with, and that computer's **Dangerous** permission on the other.",
          "A phone on **Limited** (refreshing every few seconds instead of live updates) sees the other computers' sessions too, on the same refresh.",
          'Setting up your computers, pairing them and changing their permissions are done in the desktop app; a phone finds **Computers** under **More**.',
        ],
      },
    ],
  },
  {
    id: 'machines-move',
    title: 'Move a session to another computer',
    icon: 'move',
    group: 'machines',
    summary: 'Continue a session on another computer, with its code, then bring it back or undo.',
    intro:
      'A session can go on on another of your computers: the same conversation, with its code, where it stands. A session lives on one computer at a time; the computer it left keeps its copy, read only, and says where it lives now.',
    keywords: [
      'move',
      'continue on another computer',
      'bring back',
      'take over',
      'undo',
      'worktree',
      'recipe',
      'code',
      'lives on',
    ],
    sections: [
      {
        heading: 'Move it',
        steps: [
          "Open the session's **⋮** menu and choose **Continue on another computer…**.",
          'Under **Computer**, pick where it goes. Mother Claude asks that computer first and shows what it found: nothing is written anywhere yet.',
          'Check **What goes**, **Where it goes**, **Code travels**, **Code lands** and the **Checks**.',
          'Press **Continue on …**.',
        ],
        tips: [
          "On another computer's session, the menu has **Bring back to this Mac** (or **Bring back to this PC**), or **Continue on this Mac…** for one that never lived here. A move always starts on the computer the session lives on: from here, Mother Claude asks that computer to do it.",
        ],
      },
      {
        heading: 'The choices',
        terms: [
          {
            term: 'Computer',
            text: 'The paired computers that are online and let this one move sessions to them. An offline one says since when.',
          },
          {
            term: 'What goes',
            text: "The conversation's size, with its subagents, and the code: its branch, how many files changed and how many are new.",
          },
          {
            term: 'Not in git',
            text: 'The files git ignores that the project lists (**Computers › Options › Each project**), such as `.env.local`. They usually hold secrets, so they go only with the dangerous right here and the **Dangerous** permission of the computer they go to; untick **Carry them** to leave them. A file of the same name there is kept for **Undo move**.',
          },
          {
            term: 'Where it goes',
            text: "The project's folder there, found through your shared folders, a folder pair or the same path. **Change…** picks another; when none is found, **Choose its folder on …** lists that computer's projects.",
          },
          {
            term: 'Code travels',
            text: '**Computer to computer** (the default: straight between the two, nothing pushed anywhere), **Through your git remote** (hidden refs on your remote, removed afterwards unless kept) or **Only the conversation**. Through the remote, it must answer on both computers without a password prompt: that is checked before the move. Computer to computer, code of more than 1 GB goes through your remote on its own when it answers on both computers, and the move says so.',
          },
          {
            term: 'Code lands',
            text: "**In the project folder** (the default, when it has no changes of its own there) or **In a separate folder (worktree)**: a worktree of it in Mother Claude's data folder there; the project folder is then never touched, and nothing is merged into it.",
          },
          {
            term: 'After the move',
            text: "When the project has a recipe (set under **Computers › Options › Each project**, or a `.mother-claude/recipe.json` committed in the project): ask Claude to run its commands there, such as `npm ci`. They are in Claude's first message there and go through its own approvals: Mother Claude never runs a command on the other computer.",
          },
          {
            term: 'When',
            text: 'While a turn runs: **After this turn** (the default: it finishes first) or **Now** (it interrupts the turn; what you had queued goes along).',
          },
          {
            term: 'Keep driving it from here',
            text: 'On by default: after the move, this page becomes the session where it runs now.',
          },
          {
            term: "Carry this folder's trust to …",
            text: 'Shown when Claude Code there never opened that folder. A trusted folder runs its project hooks and MCP servers without asking, so this is a dangerous action: it needs the desktop app or a device allowed dangerous actions, and the **Dangerous** permission the computer it goes to gives the one it leaves.',
          },
        ],
      },
      {
        heading: 'Checks',
        points: [
          '**Checks** lists what is fine, what blocks the move with its fix, and what only makes it worse (Claude Code older there, line endings, Git LFS, submodules). Both computers must have Computers on.',
          'While something blocks it, the button reads **Fix the checks first**. When the project folder there has changes of its own, or its branch went on there, Mother Claude offers **Use a separate folder (worktree)**.',
          "When its branch went on there, Mother Claude also offers to replace it with this computer's: the branch there's own commits are kept, and **Undo move** puts them back. If the branch there moves on before the move lands, the move stops.",
          'A session another app runs (VS Code, a terminal) cannot be stopped by Mother Claude: a copy goes on there as a new session while this one goes on here. The button reads **Continue as a copy on …**; or end it in that app first.',
        ],
      },
      {
        heading: 'While it moves',
        points: [
          'Each step shows with its time: checked, stopped here, packed, sent (how much, and about how long is left), placed there, started there.',
          "**Cancel the move** works until it is being placed there. **Close (it goes on)** leaves it running; the session's page says what it does meanwhile.",
          'A connection that drops for a moment while it sends picks up where it stopped.',
          "The first message the session gets there tells Claude it moved: from which computer and folder to which, that paths in earlier messages are the old computer's, and which shell it has now. The conversation itself is never rewritten.",
          "What is worth knowing is listed under the steps and in **Recent moves**: a file of its own the other computer had, kept for **Undo move**, the checks' warnings and the code's (Git LFS, submodules, executable bits Windows drops…).",
        ],
      },
      {
        heading: 'If something fails',
        terms: [
          {
            term: 'Before it is placed there',
            text: 'Nothing is lost: the session goes on here as it was (and starts again if it ran), and the other computer drops what it received. Mother Claude says why; **Try again** goes back to the choices.',
          },
          {
            term: "The code can't land in the project folder",
            text: 'Mother Claude offers a separate folder (worktree) and asks again.',
          },
          {
            term: "Placed, but didn't start there",
            text: 'Its account is not signed in there, for instance. It lives there now: **Try again** starts it there without sending anything twice; **Undo move** takes it back.',
          },
        ],
      },
      {
        heading: 'Lives on …',
        intro:
          'The computer a session left keeps its copy, greyed in the lists with a chip **Lives on …**. Its page says where the session lives and since when, with:',
        terms: [
          { term: 'Open there', text: 'The session where it runs now.' },
          {
            term: 'Bring it back here',
            text: "A move back to this computer, started on the one it lives on, while that one is online. Only what happened there is added: this computer's copy is the start of the same conversation.",
          },
          {
            term: 'Take over…',
            text: "Only while the computer it lives on is offline: the session goes on here from this computer's copy, which has the conversation only up to when it moved, with this computer's project folder as it is. If the other computer went on with it meanwhile, both versions are kept side by side when it next moves there.",
          },
        ],
        points: ["Messages can't be sent to the copy here; its page says why."],
      },
      {
        heading: 'Undo a move',
        steps: [
          "Find the move: in the sheet once it is done, under **Recent moves** on **Computers › Activity**, or under **Moves between computers** on the session's **Info** tab.",
          'Press **Undo move**.',
          'Press **Tap again to undo**.',
        ],
        points: [
          "Undo is offered for seven days. It puts the other computer's project folder and branch back as they were, takes the conversation's files there back out, and the session lives here again (it starts again here if it ran).",
          'An undo is refused once the session went on there: bring it back instead, so nothing it did there is lost. A copy is never undone: stop or delete it there.',
        ],
        links: [{ label: 'Open Activity', path: '/computers/activity' }],
      },
      {
        heading: 'What never moves',
        points: [
          'Files git ignores, such as `.env` files, `node_modules` and build output, stay where they are, except the few the project lists to carry (**Not in git**). Set the project up there with a recipe.',
          'Sign-ins: tokens, keys and `.credentials.json` stay on each computer. The session runs under the account of the same name there, signed in there.',
          "The worktree a move made on the other computer, in Mother Claude's data folder there, stays when the session leaves it; its work went with the session. Once the session left it or ended there, **Remove the worktree** on the move (**Recent moves**, the session's **Info** tab) removes it, from either computer. It is refused while anything in it is in no snapshot of the session: move the session first.",
        ],
      },
      {
        heading: 'From a phone',
        points: [
          'A phone paired with any of your computers moves sessions the same way, in one column.',
          "Carrying a folder's trust or the files git ignores needs the phone's dangerous permission, set in the desktop app; without it the trust option does not show, and those files stay where they are.",
        ],
      },
    ],
  },

  {
    id: 'machines-copies',
    title: 'Keep a copy on another computer',
    icon: 'copy',
    group: 'machines',
    summary:
      'A session copied to another computer after each turn: moving it is instant, and it can go on there while this computer sleeps.',
    intro:
      'A session you will likely continue elsewhere can keep a copy there: after each of its turns, what grew is copied to the other computer. Moving it there is then instant, and if this computer is asleep or away, the other one can continue from the copy. It is off until you turn it on.',
    keywords: [
      'copy',
      'keep a copy',
      'copies',
      'continue here from the copy',
      'asleep',
      'offline',
      'instant move',
      'cap',
    ],
    sections: [
      {
        heading: 'Turn it on',
        steps: [
          "Open the session's **⋮** menu and choose **Keep a copy on…**.",
          'Tick the computers that keep a copy; each says how its copy stands.',
          'Press **Save**.',
        ],
        tips: [
          "For every session of a project: **Computers › Options › Each project**, the project's options, **Keep a copy of its sessions on**. A session's own choice in its menu wins; **As its project says** goes back to the project's.",
        ],
      },
      {
        heading: 'What it needs',
        points: [
          'The other computer’s **Move** permission for this one: a copy is the first half of a move.',
          'Both computers have Computers on. While it is off on either, the other computer is offline or the permission is missing, the copy is paused and says why. Nothing is queued: once that clears, the next copy sends what grew meanwhile.',
        ],
      },
      {
        heading: 'When, and what travels',
        points: [
          'After a turn, never in the middle of one: once the session is idle and has stayed quiet for five seconds.',
          "Only what grew: the conversation's new lines, its subagents' and workflows' new lines, new file-history snapshots, its todo list. A conversation file that was cut short or rewritten goes again whole.",
          "Never its code (that moves with a move), sign-ins or settings. The copy is kept in Mother Claude's data folder there, never in Claude Code's folders.",
        ],
      },
      {
        heading: 'How it stands',
        terms: [
          {
            term: 'Copied at 14:32',
            text: 'The copy there is as the session was after its last turn.',
          },
          { term: 'Copies once its turn ends', text: 'A turn runs; it goes when it ends.' },
          {
            term: 'Paused',
            text: 'With the reason: the other computer is offline, Computers is off on one of the two, the **Move** permission is missing, Mother Claude there is older, it made room for newer copies, or the session lives on another computer now.',
          },
        ],
      },
      {
        heading: 'Move it, instantly',
        points: [
          'A move to a computer that keeps a copy brings the copy up to date, then sends only the list of the session’s files with their fingerprints: the other computer checks its copy against it and lands from it. **Recent moves** shows it came from its copy.',
          'If the copy can’t be used, the move sends the conversation as usual.',
        ],
      },
      {
        heading: 'Continue here from the copy',
        steps: [
          "On the computer that keeps the copy, while the session's own computer is offline: open the session (its computer's sessions are greyed), or the **Copies** card on **Computers**.",
          'Press **Continue here from the copy of …** (on the card: **Continue here**), and confirm.',
        ],
        points: [
          "The session lives here from now on: its copy lands in this computer's Claude Code folder, under the account of the same name and in the folder your shared folders map it to, and it starts here with the model, effort and mode it had. The code is this computer's project folder as it is.",
          'If the first computer went on with it while it was away, nothing is lost: when the session next moves there, that computer’s own turns are kept beside it.',
        ],
      },
      {
        heading: 'The Copies card',
        points: [
          'The **Copies** card, at the foot of **Computers**, lists the copies held on this computer (with **Continue here** while their computer is offline, and **Remove**) and this computer’s sessions kept on others (with **Stop keeping it on …**, which removes the copy there too).',
          'Each computer keeps at most 2 GB of another computer’s copies (**Copies of other computers’ sessions**, under **Computers › Options › General**); the copy refreshed longest ago goes first, never one of a session that lives there.',
          'A phone paired with the session’s computer can choose where it keeps copies and remove them; the cap is set in the desktop app.',
        ],
      },
    ],
  },

  {
    id: 'machines-sync',
    title: 'Keep a project in sync between two computers',
    icon: 'refresh',
    group: 'machines',
    summary:
      'A project’s code kept the same on two computers, both ways: what changes on one goes to the other.',
    intro:
      'Working on one project from two computers? Code sync keeps its code the same on both: an edit, a new file, a commit or a branch switch on one shows up on the other a few seconds later. It is off until you turn it on, for one project at a time, with one other computer.',
    keywords: [
      'code sync',
      'sync',
      'keep in sync',
      'two computers',
      'same code',
      'conflict',
      'kept',
      'mirror',
    ],
    sections: [
      {
        heading: 'Turn it on',
        where: 'desktop',
        steps: [
          'Open **Computers › Code sync** and press **Keep a project in sync…**.',
          'Pick the **Project**, and the other computer under **With**.',
          'Check the files git ignores that travel with it (**Change** opens **Options › Each project**), then press **Keep it in sync**.',
          'On the other computer, the request shows in its **Inbox** and as a notice: someone there presses **Keep it in sync** (or **Not now**).',
        ],
        tips: [
          'It is on only once both computers said yes. The first sync then runs at once: the computer with changes, or newer commits, sends them to the one that is clean and behind. When both have changes of their own, you choose which to keep (below).',
          'A project’s own options have the same choice, **Keep this project in sync with …**: in **Computers › Options › Each project**, or under **When it moves** in its settings (**Project settings…**).',
        ],
        links: [{ label: 'Open Code sync', path: '/computers/sync' }],
      },
      {
        heading: 'What it needs',
        points: [
          'A shared folder that maps the project to its folder on the other computer (**Computers › Options › Accounts and folders**). The folder there must be the same project: the same `origin`, or a commit in common. **Clone it on …** first when it is not there.',
          'The **Move** permission both ways: code sync writes into each computer’s project folder.',
          'Both computers have Computers on.',
        ],
      },
      {
        heading: 'What travels',
        points: [
          'The branch’s commits and the staged, unstaged and untracked changes, exactly as they are: what a move carries. Nothing is merged, and nothing is pushed anywhere: code goes straight between the two computers.',
          'Files git ignores, such as `.env` files, `node_modules` and build output, stay on each computer, except the ones the project lists under **Files git ignores that travel with it**, and only when the other computer gave this one its **Dangerous** permission. The copy such a file replaces there is kept in Mother Claude’s data folder there (the last ten).',
          'A few quiet seconds after a change, the computer that changed sends it; a check every minute catches anything missed. **Sync now** runs one at once.',
        ],
      },
      {
        id: 'the-code-sync-card',
        heading: 'The Code sync tab',
        intro:
          '**Computers › Code sync** lists each project kept in sync, under **Projects kept in sync**, and how it stands:',
        terms: [
          { term: 'In sync', text: 'When it last synced, and which way.' },
          { term: 'Syncing…', text: 'Its changes are on their way.' },
          {
            term: 'Waiting for …',
            text: 'The other computer was asked; nothing syncs until someone there confirms.',
          },
          {
            term: 'Paused',
            text: 'With the reason: the other computer is offline, Computers is off on one of the two, a **Move** permission is missing, or a session working in the project is moving between them. It goes on by itself once that ends, from the project as it is then: nothing is queued.',
          },
          { term: 'Changed on both', text: 'Both computers changed it: you choose (below).' },
          {
            term: 'Off',
            text: 'Turned off on the other computer, or it said not now. **Turn on again** asks again; **Remove** drops it here.',
          },
        ],
        points: ['**Turn off** stops it at once on this computer and tells the other one.'],
      },
      {
        heading: 'When both computers changed it',
        intro:
          'Code sync never overwrites: when both computers changed the project since it was last synced, it stops on both, and the card shows how many files each side changed and whether it committed or switched branch.',
        steps: [
          'Press **Keep this Mac’s** (or **Keep this PC’s**) or **Keep …’s** for the other computer.',
          'Tap it again to confirm.',
        ],
        points: [
          'The side you don’t keep is first saved in its own repository, under `refs/mother-claude/sync/<id>/kept-<time>`: its working tree with the untracked files, what was staged and the commits it made. Its project folder then goes back to the last synced state, and the kept side’s changes arrive there.',
          'The card lists each saved state. To look at one, in that computer’s project folder: `git show --stat refs/mother-claude/sync/<id>/kept-<time>`.',
          'The same change made on both computers is not a conflict. When setting a side aside could lose something (a file git ignores in the way, a changed submodule, a merge under way), nothing changes and the card says why.',
        ],
      },
      {
        heading: 'From a phone',
        points: [
          'A phone sees **Computers › Code sync** and how each project stands, read only: turning it on or off, **Sync now** and choosing a side happen in the desktop app.',
        ],
      },
    ],
  },

  {
    id: 'machines-run',
    title: 'Run commands on another computer',
    icon: 'terminal',
    group: 'machines',
    summary:
      'Let a session build and test on another of your computers, at its own code, without moving it.',
    intro:
      "A Claude Code session on one computer can run commands on another: a session on your Mac runs the tests on your Windows PC, at the code it has right now, and reads what they printed. Nothing moves, and you don't switch computers. It is off until the computer that runs the commands allows it, and you approve each run.",
    keywords: [
      'run',
      'run commands',
      'build',
      'test',
      'machine_run',
      'work folder',
      'always allow',
      'output',
      'artifacts',
      'powershell',
      'zsh',
      'cancel',
    ],
    sections: [
      {
        heading: 'Turn it on',
        where: 'desktop',
        steps: [
          'On the computer that will run the commands, open **Computers**.',
          'On the card of the computer whose sessions will ask, next to **On this PC, … may** (or **On this Mac, … may**), press **Change**.',
          'Tick **Run**, for **Same network**, **Internet** or both, and press **Save**.',
          "On the computer whose sessions ask, keep **Give sessions Mother Claude's tools** on, in **Settings › Claude Code tools**: sessions reach the other computer through those tools.",
        ],
        tips: [
          '**Run** needs **Drive** and **See**: ticking it ticks them. It stays off for every computer until you tick it.',
          "A team's checks on another computer use the same permission: see **Checks on your other computers** under Teams.",
          'The setup checks **Claude Code tools**, and **Turn on** switches them on. Its test then runs a fixed `echo` each way the permission is given: **Run there** and **Run here**.',
        ],
        links: [
          { label: 'Open Computers', path: '/computers' },
          { label: 'See Claude Code tools', path: '/help/claude-code-tools' },
        ],
      },
      {
        heading: 'Ask a session to use it',
        intro:
          "Ask in your own words, such as “run the tests on DESKTOP-PC”. Claude finds your computers, writes the command for that computer's shell (zsh on a Mac, PowerShell on Windows) and runs it. It has six tools for it:",
        terms: [
          {
            term: '`machine_list`',
            text: 'Your other computers: their system and shell, whether they are online, and whether this computer may run commands there.',
          },
          {
            term: '`machine_run`',
            text: 'Runs one command on one of them, in the folder the session works in or another folder of the project, and waits up to 10 minutes for it.',
          },
          { term: '`machine_wait`', text: 'Waits again for a run that is still running.' },
          {
            term: '`machine_output`',
            text: 'Reads all a run printed, page by page, or brings files it made into the project.',
          },
          { term: '`machine_cancel`', text: 'Stops a run, with everything it started.' },
          {
            term: '`machine_hold`',
            text: 'Takes a turn on what only one session can use at a time there, such as a test server or a phone. The others hear who has it and until when, and can wait. A run can take it, too, for as long as it lasts.',
          },
        ],
        points: [
          "The session must work in a git repository: its code goes to the other computer as a git snapshot. A session in a worktree of the project, such as a team's role, sends that worktree's code.",
          "In Claude Code's default permission mode the session first asks to use the tool, as for any of Mother Claude's tools. That only lets it ask: each run still waits for your approval, in every mode. What you allowed with **Allow for…** answers both.",
          "What a session uses alone shows under **What it has** on that computer's card. **Free it** there gives it to the next one that waits; without that it is free at its time, or a minute after its session has ended.",
        ],
      },
      {
        heading: 'Approve each run',
        intro:
          "Each run waits for your approval on the computer whose session asks: in **Inbox**, on the session's page and on your phone. The card shows:",
        terms: [
          { term: 'Computer', text: 'Where it runs.' },
          {
            term: 'Folder',
            text: "That computer's copy of the project, and the folder in it. The command runs in a work folder there, at the session's code: the copy itself is not touched.",
          },
          { term: 'Command', text: 'The command line, exactly as it will run.' },
          { term: 'Shell', text: 'zsh on a Mac, PowerShell on Windows.' },
          {
            term: 'Time limit',
            text: '30 minutes unless the session asks for another; 2 hours at most.',
          },
          {
            term: 'Files to list',
            text: 'Files the run makes that Claude wants to see, such as `target/release/*.exe`.',
          },
        ],
        points: [
          '**Allow once** runs it. **Deny** tells Claude not to try again; **Deny with feedback…** also tells it what to do instead.',
          'Nobody answers within 10 minutes: it does not run.',
        ],
      },
      {
        heading: 'Always allow a command',
        steps: [
          "On a run's card, press **Allow for…**.",
          'Choose **Commands from this session**, **Commands from …** (its project) or **Every command on …**; or **Only matching…** to allow only commands that start with some words, such as `cargo test`.',
        ],
        points: [
          'From then on, a command that matches runs on that computer without asking. Whole words only: `cargo test` covers `cargo test --lib`, never `cargo test-foo`.',
          'A command holding `;`, `&`, `|`, `$`, `(`, `)`, `{`, `}`, `<`, `>`, a backtick or a line break always asks, whatever it starts with: nothing can ride along after an allowed command.',
          'A dangerous command is never allowed this way. A shell or an interpreter alone, such as `bash`, `pwsh` or `python`, is no pattern: name the program and what it runs, such as `npm run build` or `python -m pytest`.',
          'Anyone who may answer can allow commands from this session; a project, or every command, needs the dangerous right: the desktop app, or a phone allowed dangerous actions.',
          "They are kept in Mother Claude, not in Claude Code's settings, with your other **Permissions**: **Edit** changes one, **Remove** takes it back, and that command asks again.",
        ],
      },
      {
        heading: 'Dangerous commands',
        points: [
          "A command that touches Claude Code's configuration (`.claude/`, `.mcp.json`), Mother Claude's data, `~/.ssh`, a shell startup file or git hooks is dangerous: only the desktop app, or a phone allowed dangerous actions, can allow it, and never always.",
          'It also needs the **Dangerous** permission the computer that runs it gives this one. That computer checks the command too, before you are asked: a command only its own rules find dangerous is a dangerous run all the same.',
        ],
      },
      {
        heading: 'Where it runs',
        points: [
          "In a work folder of its own on the other computer: one per project and per computer that asks, in Mother Claude's data folder there. It is a git worktree of that computer's copy of the project, the folder your shared folders point to.",
          "Before each run, the work folder is set to the session's code as it is now: committed or not, new files included. Files git ignores, such as `target/` and `node_modules/`, stay between runs, so the next build picks up where the last one stopped.",
          'Your own copy of the project on that computer is never changed: its files, branch and staged changes stay as they are.',
          "The project must be on that computer. If it isn't, the run is refused: clone it there first, with **Clone it on …** under **Computers › Options › Accounts and folders**.",
        ],
      },
      {
        heading: 'How it runs',
        points: [
          'On a Mac in zsh, as a login shell: what your `.zprofile` puts on the `PATH` is there, but `.zshrc` is not read. On Windows in PowerShell 7 when it is installed, else in Windows PowerShell, without your PowerShell profile.',
          'Without your tokens or API keys, and with nothing to type into: a command that asks a question fails instead of waiting.',
          'One run at a time per work folder: the next one waits its turn, and its time limit counts meanwhile.',
          'When the time limit runs out, or you cancel, the command stops with everything it started. Whatever it leaves running in the background stops when it ends.',
        ],
      },
      {
        heading: 'What comes back',
        points: [
          'Claude gets the exit code, how long it took and the last 64 KiB of what it printed. A run longer than 10 minutes answers that it is still running, and Claude waits again.',
          'All it printed stays a day on the computer that ran it, and Claude can read it page by page.',
          'Files it made are listed with their sizes. For a day after the run Claude can bring them into the project, up to 64 MiB each: under `.mother-claude/artifacts/`, which git ignores, or straight into a folder of the project. There a file you have already stays, unless Claude says to replace it.',
        ],
      },
      {
        heading: 'Follow and stop runs',
        points: [
          "On the session's page, a run is a background task: open **Agents**, where it is on top while it runs. **Output** shows what it printed; **Cancel** stops it.",
          '**Computers › Activity** lists the recent runs both ways under **Runs**: the computer, the project, the command, how it stands, its exit code and time. **Output** shows the end of what it printed; **Cancel** stops a run, from either computer.',
          'Each computer keeps its runs a day after they end.',
          'Turning Computers off, revoking a computer or taking back its **Run** permission stops what it runs here at once.',
        ],
        links: [{ label: 'Open Activity', path: '/computers/activity' }],
      },
      {
        heading: 'From a phone',
        points: [
          "A phone answers a run's approval like any other, follows runs on the session's page and under **Runs**, and cancels them.",
          "A phone may allow **Commands from this session**; a project, every command and dangerous runs need the phone's dangerous permission, set in the desktop app. **Permissions** shows them on a phone too.",
        ],
      },
      {
        heading: "If it doesn't run",
        terms: [
          {
            term: '… has not given this computer the Run permission',
            text: 'Tick **Run** for this computer in **Computers** on that computer, in the column of the network you use now.',
          },
          {
            term: "… isn't on …",
            text: 'That computer has no copy of the project, or no shared folder points to it. Clone it there (**Clone it on …**, under **Computers › Options › Accounts and folders**), then try again.',
          },
          {
            term: 'Update Mother Claude on …',
            text: "That computer's Mother Claude is older and doesn't run commands for other computers yet: update it.",
          },
          {
            term: 'running scripts is disabled on this system',
            text: 'Windows PowerShell follows your execution policy, which blocks `npm.ps1` and other scripts. Install PowerShell 7 and restart Mother Claude there, write `npm.cmd`, or allow your own scripts there: `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.',
          },
          {
            term: 'A program is not found',
            text: 'On a Mac, put what adds it to the `PATH` in `.zprofile`, not only `.zshrc`. On Windows, restart Mother Claude after installing it: a run gets the `PATH` Mother Claude started with.',
          },
        ],
      },
    ],
  },

  {
    id: 'machines-task',
    title: 'Hand a task to another computer',
    icon: 'send',
    group: 'machines',
    summary:
      'Let a session hand a task to a Claude Code session on another of your computers, and get its work back as a branch.',
    intro:
      "A Claude Code session on one computer can hand a whole task to a session on another: your Mac's session asks your Windows PC to make the installer build on Windows. A session there does it in its own copy of the project, at the Mac session's code, and its work comes back to the Mac as a branch, with its last message as the summary. You approve each task.",
    keywords: [
      'task',
      'hand over',
      'machine_task',
      'branch',
      'worktree',
      'summary',
      'another session',
      'delegate',
    ],
    sections: [
      {
        heading: 'Turn it on',
        points: [
          'Handing tasks over uses the **Run** permission: a session that works on the other computer runs code there. Turn it on as for running commands.',
          'Both computers need this version of Mother Claude.',
        ],
        links: [{ label: 'See Run commands on another computer', path: '/help/machines-run' }],
      },
      {
        heading: 'Ask a session to use it',
        intro:
          'Ask in your own words, such as “have DESKTOP-PC make the installer build on Windows”. Claude writes the task as a full prompt, since the session there knows nothing of your conversation, and hands it over:',
        terms: [
          {
            term: '`machine_task`',
            text: "Hands the task over and waits up to 10 minutes for that session to finish its turn. It can choose the session's permission mode, model and effort.",
          },
          {
            term: '`machine_wait`',
            text: 'Waits again for a task that is still running, or for its next end once it runs again.',
          },
          {
            term: '`machine_cancel`',
            text: "Stops the task's session. What it did so far still comes back.",
          },
        ],
      },
      {
        heading: 'Approve each task',
        intro:
          "Each task waits for your approval on the computer whose session asks: in **Inbox**, on the session's page and on your phone. The card shows:",
        terms: [
          { term: 'Computer', text: 'Where the task goes.' },
          {
            term: 'Folder',
            text: "That computer's copy of the project. The task gets its own worktree of it, at the session's code: the copy itself is not touched.",
          },
          { term: 'Task', text: 'The whole prompt the session there gets.' },
          {
            term: 'Permission mode',
            text: 'How the session there asks before it acts: **default** unless Claude asked for another.',
          },
          {
            term: 'Account',
            text: "The Claude account it runs under there: the one with the same name as this session's account, else the Default.",
          },
        ],
        points: [
          '**Allow for…** remembers your answer: **Tasks from this session**, **Tasks from …** (its project) or **Every task handed to …**. A dangerous task is never remembered.',
          'A task whose session runs without approvals (`bypassPermissions` or `dontAsk`) is dangerous: only the desktop app, or a phone allowed dangerous actions, can allow it, and the other computer must have given this one its **Dangerous** permission.',
        ],
      },
      {
        heading: 'Where it works',
        points: [
          "In a worktree of its own on the other computer, in Mother Claude's data folder there: a git worktree of that computer's copy of the project, set to the session's code, committed or not.",
          'Your own copy of the project there is never changed.',
          "The session there is an ordinary Claude Code session that Mother Claude runs. Both computers list it, named after where it came from and the task's first line; you drive it and answer its approvals from either one.",
        ],
      },
      {
        heading: 'What comes back',
        points: [
          'When its turn ends with nothing waiting, what it did, its commits and the changes it left uncommitted, comes back as the branch `mother-claude/<computer>/<task>` in this project.',
          'The branch is never checked out or merged: look at it with `git log` and `git diff`, then merge what you want, or delete it.',
          "Claude also gets the session's last message as the task's summary. A task that changed nothing makes no branch.",
          'Send the session another message, from either computer, and the task runs again: when that turn ends, the branch moves forward with what it did since. It never rewrites what the branch already holds, and never moves a branch you committed onto or have checked out.',
          'A done task whose session sits idle for 30 minutes with nothing to do has its session stopped there, as team roles do; its worktree stays. A message to it from either computer resumes it in its worktree, and the task runs again.',
        ],
      },
      {
        heading: 'Follow and remove tasks',
        points: [
          '**Computers › Activity** lists the tasks both ways under **Tasks**: where, the project, the task, how it stands and the branch. **Open its session** opens it on the computer it runs on; **Summary** shows its last message; **Cancel** stops a task that still works.',
          '**Remove** takes away a task that ended, with its worktree and session on the other computer. Its branch stays.',
          'Each computer keeps a task 7 days after it last ended, then removes it with its worktree.',
          "On the asking session's page, a task is a background task too: open **Agents**, where it is on top while it runs.",
          'Turning Computers off, revoking a computer or taking back its **Run** permission cancels the tasks it still works on here.',
        ],
        links: [{ label: 'Open Activity', path: '/computers/activity' }],
      },
      {
        heading: "If it doesn't go",
        terms: [
          {
            term: '… has not given this computer the Run permission',
            text: 'Tick **Run** for this computer in **Computers** on that computer.',
          },
          {
            term: '… needs its Dangerous permission',
            text: 'Tick **Dangerous** for this computer on the other computer, or let the task run in the default mode and answer its approvals.',
          },
          {
            term: "… isn't signed in on …",
            text: 'Sign that account in on the other computer, under **Accounts** there.',
          },
          {
            term: 'The branch did not move',
            text: 'You committed onto it, or a worktree has it checked out: Mother Claude never moves it under you. The task names the newer commit, and `git branch` makes a branch of it.',
          },
        ],
      },
    ],
  },

  // ────────────────────────────────────────────────── Accounts and data
  {
    id: 'accounts',
    title: 'Claude accounts',
    icon: 'user',
    group: 'data',
    summary:
      'Run sessions under several Claude accounts, see how much of each plan is left, and switch when one hits its limit.',
    intro:
      'Mother Claude can run sessions under several Claude accounts at once. When one reaches its limit, carry on under another. **Accounts** has three tabs: **Accounts**, **Usage** and **Recent changes**; their backups are on **Backups**. While only the Default exists, the app shows no account chips or pickers.',
    keywords: [
      'subscription',
      'limit',
      'token',
      'setup-token',
      'directory',
      'sign in',
      'login',
      'switch',
      'consent',
      'plan usage',
      'quota',
      'rate limit',
      'hooks plugin',
    ],
    sections: [
      {
        heading: 'Three kinds of account',
        terms: [
          {
            term: 'Default',
            text: 'The account Claude Code on this computer already uses. You can rename it, but not remove it.',
          },
          {
            term: 'Token account',
            text: 'Another subscription working on the same projects and conversations (**Shared data, another account**, recommended). Mother Claude gets its token with `claude setup-token`.',
          },
          {
            term: 'Directory account',
            text: 'A separate Claude Code setup (**Separate directory**) with its own settings, plugins, MCP servers, conversations and sign-in, such as `~/.claude-work`.',
          },
        ],
        tips: [
          'Pick a token account to share everything, and a directory account to keep work and personal fully apart.',
        ],
        links: [{ label: 'Open Accounts', path: '/accounts' }],
      },
      {
        heading: 'Accounts, tab by tab',
        terms: [
          {
            term: 'Accounts',
            text: 'Each account with its kind, its sign-in, its sessions, its plan usage and its **Sessions started elsewhere** line; then **Defaults**, **Per project**, **Copy for Continue on** and the newest **Moves and copies** (**See all** opens **Recent changes**).',
          },
          {
            term: 'Usage',
            text: "How much of each account's plan is left, how often it is read, and the rate limits teams hit.",
          },
          {
            term: 'Backups',
            text: "Encrypted backups of each account's conversations, pulls from your other computers, storages and folder pairs.",
          },
          {
            term: 'Recent changes',
            text: 'Every move, copy, backup, restore, pull and delete, newest first, with **Undo** while it is possible.',
          },
        ],
        links: [
          { label: 'See Backups', path: '/help/backup' },
          { label: 'See Move, copy and delete', path: '/help/move-data' },
        ],
      },
      {
        heading: 'Add a token account',
        where: 'desktop',
        steps: [
          'Open **Accounts** and press **Add account**.',
          'Choose **Shared data, another account** and press **Next**.',
          'Fill in **Name** and pick a **Colour**, then press **Add account**.',
          'Press **Sign in to get a token**.',
          'Choose where the sign-in page opens: a private Chrome window (recommended), **Open in browser**, **Open in Chrome**, or **Copy link**.',
          'Sign in with the Claude account you want, and approve.',
          'Paste the code the page shows into **Code from the browser** and press **Send the code**.',
          'When it says the token is saved, press **Done**.',
        ],
        tips: [
          "A private window keeps a browser that's already signed in to another Claude account from approving the wrong one.",
          'Already have a token? Press **I already have a token — paste it**.',
        ],
      },
      {
        heading: 'Add a directory account',
        where: 'desktop',
        steps: [
          'Press **Add account**.',
          'Choose **Separate directory** and press **Next**.',
          "Fill in **Name**. **Directory** suggests a folder; a new one is created if it doesn't exist yet.",
          'Press **Add account**.',
          'Press **Sign in now**. Your default browser opens the sign-in page.',
          'Sign in, then paste the code into **Code from the browser** and press **Send the code**.',
          'Press **Done**.',
        ],
        tips: [
          'If the browser opens the wrong Claude account, use a private Chrome window or **Copy link** instead.',
        ],
      },
      {
        heading: 'Sign in again',
        where: 'desktop',
        points: [
          "Press **Sign in** on the account's row, or **Get token** / **New token** for a token account. **Manage** has **Sign in again** and **Check the sign-in again** too.",
          "Each account's row says when its sign-in ends: Claude Code ends a browser sign-in 30 days after it, and a token lasts a year from when it was made. From a week before, the line turns amber and the **Inbox** says so too.",
          'Only one sign-in runs at a time. **Cancel** stops it.',
          'If it signed in as a different Claude account than before, or as the same one as another account, a warning says so. Press **Keep** if that is right, or **Sign in again**.',
        ],
        notes: [
          'Tokens and sign-ins stay on the computer that made them. On another computer the account needs its own sign-in.',
        ],
      },
      {
        heading: 'Sessions started elsewhere, by account',
        points: [
          "Each account's row on **Accounts** says whether Mother Claude can answer and message the sessions you start under it in a terminal, VS Code or JetBrains: **Sessions started elsewhere: on** or **Sessions started elsewhere: off**.",
          'In the desktop app, that line opens **Sessions started elsewhere**, where the plugin of every account is installed and uninstalled.',
          'A directory account keeps the plugin in its own folder, so it has a row of its own there.',
          "A token account has no line: its sessions use the Default's plugin.",
        ],
        links: [
          { label: 'Open Sessions started elsewhere', path: '/elsewhere' },
          { label: 'See Sessions started elsewhere', path: '/help/foreign-sessions' },
        ],
      },
      {
        heading: 'Choose which account runs what',
        steps: [
          'Open **Accounts**.',
          'Under **Defaults**, set **New sessions run under** and **The API runs under**.',
          'For one project, under **Per project**, type its folder in **Project folder**, pick the **Account** and press **Add**.',
        ],
        points: [
          'Folders inside the project count too; the longest matching folder wins.',
          '**New session** starts on that account, and you can change it there under **Runs under**.',
        ],
      },
      {
        heading: 'Switch a session to another account',
        intro: 'For a session Mother Claude runs, the same conversation goes on, on the same page.',
        steps: [
          "Open the session's **⋮** menu.",
          'Choose **Switch account…**.',
          'Pick the account.',
          'If Claude is working, choose **After this turn** or **Now** under **When**.',
          'Press the **Switch to …** button, which names the account.',
        ],
        points: [
          'A switch that waits for the turn shows a line with **Cancel**.',
          'Its background tasks stop. If the other account keeps its own folder, the conversation moves there first (the first time, it asks: **Allow and go on**).',
          "A session started elsewhere can't change account while it runs there: the button continues it on the other account instead.",
        ],
      },
      {
        heading: 'Continue on another account',
        intro: 'You get a copy to drive under the other account; the original stays as it was.',
        steps: [
          "Open the session's **⋮** menu.",
          'Choose **Continue on another account…**.',
          'Pick the **Account**.',
          'Press the **Continue on …** button, which names the account.',
        ],
        points: [
          'The first copy into an account with its own folder asks first: **Copy and continue**, or **Not now**.',
        ],
      },
      {
        heading: 'Allow copies between two accounts',
        steps: [
          'Open **Accounts** and find **Copy for Continue on**.',
          'Under **Allow copies**, pick a pair (from → to).',
          'Press **Allow**.',
        ],
        points: [
          'Each pair works in one direction. **Revoke** takes it back.',
          'It covers the copies **Continue on** makes and the moves **Switch account** makes.',
        ],
      },
      {
        heading: 'When an account reaches its limit',
        points: [
          'The Sessions list and the session pages say so, and offer another account that has room: **Switch to** it, **Continue on** it, or **Choose an account**.',
          '**Not now** hides the offer until the limit resets.',
          "Each account's plan usage shows on its row on **Accounts**, and in full on **Usage**. A token account's usage shows once a session has run under it.",
        ],
      },
      {
        heading: 'Pause before a limit cuts work off',
        intro:
          'Mother Claude can stop an account’s work just before it runs out, and start it again after the limit resets.',
        steps: [
          'Open **Settings › Usage limits**.',
          'Keep **Pause sessions near a usage limit** on, and set **Pause at** (90 % unless you change it).',
        ],
        points: [
          'When the 5-hour or weekly limit of an account reaches it, that account’s working sessions stop at a safe point: Mother Claude’s own at once (their background agents too), sessions started elsewhere at their next tool call. A per-model weekly limit stops only the sessions on that model. Conversations of the HTTP API are left alone: their apps send each request themselves.',
          'A session **Scheduled to resume** (a `/loop` wakeup or a scheduled job) is held: if its run comes while the account is paused, the turn it starts is stopped at once and goes on with the others.',
          'What each was doing is saved. A minute after the limit resets, each one is told to go on exactly where it left off, also after Mother Claude was closed in between.',
          'If Mother Claude can’t reach a session then (its folder is gone, say), that session stays paused on its own, with what stopped and the messages it held, and its page says why: press **Resume**, or send it a message, once it can be reached. The same goes for a held message **Dismiss pause** can’t hand over. **Settings › Usage limits** lists such a session as **kept paused**; its **Dismiss pause** hands what it holds to the session, and when nothing reaches it, asks first: only **Drop and dismiss** lets those messages go.',
          'Messages you sent one of Mother Claude’s own sessions while it worked, still waiting behind its turn, are held as well and go to it with the resume. If one of them has images, or came from a device not allowed dangerous actions, they all stay in its queue instead.',
          "A banner above every page names the paused sessions (⏸ work stopped, 🕑 a scheduled run waiting) and says when they resume. Its **Resume now** (**Resume all** when it paused several) starts them all again at once; **Don't resume** keeps them stopped until you do.",
          'In the list each one shows **Paused until …**, and its page says why: **Resume this session** there starts that one alone, and the others stay paused.',
          'A message you send a paused session goes through: it is left alone after that, as is a session you start or continue meanwhile. Teams start no role session on that account meanwhile.',
          'Turn off **Resume by itself after the reset** to resume by hand, or **Also sessions started elsewhere** to pause only Mother Claude’s own sessions.',
        ],
        links: [{ label: 'Open Settings', path: '/settings' }],
      },
      {
        heading: 'How much of each plan is left',
        points: [
          "**Accounts › Usage** shows, under **How much is left**, each account's windows (the 5-hour window and the weekly ones) with their reset times, any extra usage, when they were read and how many of its sessions run.",
          "**Refresh** reads an account's usage again now.",
          'A token account cannot read its plan on its own: its usage shows once a session runs under it.',
          "The plan meter at the top of **Sessions** opens this page, and a session's **Info** tab shows the plan of its account.",
          '**Rate limits teams hit** lists the last rate limits Claude reported to team sessions; **Teams › Capacity** says which role sessions wait for a window.',
        ],
        links: [{ label: 'Open Usage', path: '/accounts/usage' }],
      },
      {
        heading: 'How often usage is read',
        steps: [
          'Open **Accounts › Usage** in the desktop app.',
          'Under **Reading it**, pick how often in **Read usage every**: **Every 3 min**, **Every 5 min (recommended)**, **Every 10 min** or **Manually only**.',
        ],
        points: [
          'It is read at that pace while a dashboard is open and a session is active, and every 30 minutes while nothing is.',
          'With **Pause sessions near a usage limit** on, it is also read while sessions work and no dashboard is open, and every minute once a limit is within 10 points of where it pauses.',
          'With **Manually only**, it is read when you press **Refresh**, or by a session Mother Claude runs when a dashboard connects or a limit is hit.',
          'A phone shows the setting; it is changed in the desktop app.',
        ],
      },
      {
        heading: 'Rename or remove an account',
        steps: [
          "Press **Manage** on the account's row.",
          'To rename it, change **Name** and press **Save**.',
          'To remove it, press the **Remove …** button with its name, then **Remove** (or **Keep it**).',
        ],
        points: [
          'Removing forgets the account. Its folder and its Claude sign-in stay; a token is deleted.',
          'An account cannot be removed while sessions Mother Claude started, or the API, still use it.',
          'Removing is done in the desktop app; a phone can rename.',
        ],
      },
      {
        heading: 'On a phone',
        points: [
          'A phone can rename accounts, set the defaults, allow or revoke copies, move data, see how much of each plan is left, pick the account of a new session and continue or switch a session.',
          'Adding, signing in, tokens, removing, the plugin and how often usage is read are done in the desktop app.',
        ],
      },
    ],
  },
  {
    id: 'move-data',
    title: 'Move, copy and delete',
    icon: 'move',
    group: 'data',
    summary: 'Move or copy conversations, projects and customizations; delete them; undo.',
    intro:
      'Move or copy any number of conversations, whole projects or everything an account has: between accounts, and to or from a storage. Each move is checked first and can be undone for seven days.',
    keywords: [
      'transfer',
      'copy',
      'move',
      'delete',
      'undo',
      'history',
      'customizations',
      'skills',
      'claude.md',
      'finder',
      'explorer',
    ],
    sections: [
      {
        heading: 'Move or copy',
        intro:
          "Start from **Move or copy data…** on an account's row on **Accounts**, from **Move or copy…** in a session's **⋮** menu, or from **Select** on the Sessions list.",
        steps: [
          'Choose **From** and **To**.',
          'Under **What**, choose **Everything**, **Projects**, **Conversations** or **Customizations**, and tick what to take.',
          'Under **How**, choose **Copy** or **Move**.',
          'Press **Check what it does**.',
          'Read **What goes** and **Skipped**.',
          'Press the button that names the move, such as **Move 3 conversations**.',
        ],
        tips: [
          "**Also trust their folders for** the target account carries Claude Code's folder trust across too.",
        ],
      },
      {
        heading: 'Copy customizations',
        points: [
          'Under **What › Customizations**, tick any of **Memory** (CLAUDE.md), **Settings**, **Skills**, **Agents**, **Commands**, **Output styles**, **Keybindings**, **MCP servers** and **Prompt history**.',
          'Customizations are copied, never moved, and only between accounts with different folders. Plugins are never copied.',
          '**Settings**, **MCP servers** and folder trust need the desktop app, or a device allowed dangerous actions.',
        ],
      },
      {
        heading: 'Delete conversations or projects',
        steps: [
          "Choose **Delete…** in a session's **⋮** menu, on a project's menu, or press **Select** and then **Delete N…**.",
          'Check **What goes** and **Skipped**.',
          'Leave **Keep a copy for 7 days so this can be undone** ticked.',
          'Press the button that names the delete, such as **Delete 2 conversations**.',
        ],
        notes: [
          'Deleting always needs the desktop app, or a device allowed dangerous actions. A conversation that is running is skipped.',
          "With a conversation go Claude Code's temporary files of it, such as its copies of the pictures you sent. Undo brings them back too.",
        ],
      },
      {
        heading: 'Recent changes',
        intro:
          '**Accounts › Recent changes** lists every change to your data, newest first: moves and copies between accounts, backups, restores, pulls and deletes, each with how it ended.',
        points: [
          'The chips show one kind: **All**, **Moves and copies**, **Backups** or **Deleted**.',
          'It updates by itself when a job starts or ends, from any device, and a running job shows how far it got.',
          '**Moves and copies** on **Accounts**, **Recent** on **Backups** and **Recently deleted** on **Sessions › Projects** list the newest three; their **See all** opens this list at their kind.',
          'Sessions moved between your computers are under **Computers › Activity**.',
        ],
        links: [{ label: 'Open Recent changes', path: '/accounts/changes' }],
      },
      {
        heading: 'Undo',
        steps: [
          'Find the job on **Accounts › Recent changes**, or in the short list where you started it.',
          'Press **Undo**.',
          'Press **Tap again to undo**.',
        ],
        points: [
          'Undo is possible for seven days; the job says until when.',
          'It is refused if a copy was continued since: that conversation has moved on.',
        ],
      },
      {
        heading: "Find a conversation's files",
        steps: [
          'Open the session and choose the **Info** tab.',
          'Next to **Transcript**, press **Show in Finder** or **Show in File Explorer** (desktop app), or **Copy path**.',
        ],
      },
      {
        heading: 'What is refused, and why',
        points: [
          'A conversation that is running is skipped: stop it first.',
          "While Claude Code runs in the target account's folder, files it shares are not changed. Quit those sessions and try again; copies that only add new files go ahead.",
          'Between the Default and a token account there is nothing to copy: they share the same folder, so **Move** only changes the account it belongs to.',
          'One move, copy, backup or restore runs at a time.',
        ],
      },
    ],
  },
  {
    id: 'backup',
    title: 'Backups',
    icon: 'cloud',
    group: 'data',
    summary:
      'Encrypted backups in a folder you choose, and your conversations on a second computer.',
    intro:
      "Mother Claude keeps an encrypted copy of each account's conversations in a folder you choose (iCloud Drive, Google Drive, OneDrive, a disk), on **Backups**. Only your passphrase opens it. The same folder carries conversations to another computer: back up on one, pull on the other. Nothing happens on its own: you back up and pull, or set a schedule. Keeping a project's code the same on two computers is **Computers › Code sync**.",
    keywords: [
      'backup',
      'backup & sync',
      'restore',
      'pull',
      'sync',
      'passphrase',
      'storage',
      'archive',
      'folder pairs',
      'windows',
      'mac',
      'second computer',
      'pc',
      'drag and drop',
      'conversations',
    ],
    sections: [
      {
        heading: 'Set it up',
        intro:
          'Until your first backup exists, the page opens with **Set up backups in three steps**.',
        steps: [
          'Open **Backups**.',
          'Step 1: press one of the suggested folders (iCloud Drive, Google Drive…), or **Type a folder…**, type its full path in **Backup folder** and press **Save**.',
          'Step 2: press **Set a passphrase…** and follow the dialog (below).',
          'Step 3: press **Back up now**.',
        ],
        tips: [
          'iCloud Drive: right-click the folder and choose **Keep Downloaded**, so pulls and restores never wait. OneDrive: **Always keep on this device**. Google Drive: use a folder inside My Drive.',
          'Later, the folder, the passphrase and the schedule are under **Settings** on the same page. To stop backing up, empty the folder and save.',
        ],
        links: [{ label: 'Open Backups', path: '/backups' }],
      },
      {
        heading: 'Your backups at a glance',
        intro: '**Your backups** shows one lane per account, from left to right:',
        terms: [
          {
            term: 'This Mac (or This PC)',
            text: 'The account on this computer, what kind it is and how many of its sessions run.',
          },
          {
            term: 'The line between',
            text: 'How its backup stands: **Backed up 2h ago** in green; **Not backed up yet**, or a backup older than twice the schedule, in amber; a failed backup or a missing key in red; **Working…** while a backup, pull or restore runs.',
          },
          {
            term: 'Backups',
            text: "The account's backup, with **Back up**, **Pull…**, **Restore…**, **Force backup…**, **Restore settings** and **Conversations**.",
          },
          {
            term: 'Other computers',
            text: 'The computers that back up to it too, and when they last did.',
          },
        ],
        tips: [
          'On the desktop you can drag instead of pressing buttons: an account onto the backups, a backup onto an account, conversations onto an account. Every drag has a button that does the same.',
        ],
      },
      {
        heading: 'Set the passphrase',
        where: 'desktop',
        steps: [
          'Under **Passphrase**, press **Set a passphrase…**.',
          'Press **Generate a passphrase**.',
          'Write it down: it is shown only once.',
          'Tick **I have written it down**.',
          'Press **Done**.',
        ],
        tips: [
          '**Use my own…** takes one of at least 12 characters: type it in **Passphrase** and **Type it again**, then press **Save in the Keychain**.',
          '**Change…** sets a new one later.',
        ],
        notes: [
          "Without the passphrase no backup can be read — by you or anyone. Mother Claude can't recover it.",
        ],
      },
      {
        heading: 'Back up',
        steps: [
          'Under **Settings › Schedule**, pick how often in **Back up**: from **By hand only** to **Every 24 hours**.',
          "To back up now, press **Back up now** beside **Your backups** (every account), or **Back up** on one account's backup.",
          'Or, on the desktop, drag an account from **This Mac** (or **This PC**) onto the backups: it is backed up at once.',
          'Check the result under **Recent** (**See all** lists every backup, restore and pull).',
        ],
        points: [
          'A scheduled backup waits until no session of that account has been active for ten minutes. A session Claude is working in is skipped until it is idle; an idle one is backed up even while it stays open.',
          'When a backup ends, a notice says how it went, and why when something was left out.',
          '**Pull on launch** pulls when the app starts, when no session runs.',
          'Sign-ins and tokens are never backed up: each computer signs in by itself.',
        ],
      },
      {
        heading: 'Bring conversations back by dragging',
        where: 'desktop',
        steps: [
          "On an account's backup, press **Conversations**. The list shows what the backup holds, by project.",
          'Read how each compares with the account here: **Not on this computer**, **Newer in the backup**, **Changed on both** or **Up to date**. **Can come here** shows the ones that would change something; **All** shows everything.',
          'Tick the ones you want, or none to drag a single one.',
          'Drag them onto their own account (its lane, or its chip above the list): they come here at once.',
          'Or drag them onto another account: **Restore…** opens for that account with them ticked.',
        ],
        points: [
          'Bringing them is a pull of just those: newer copies replace the ones here (kept for undo) and both sides of a conflict are kept.',
          'One that Claude Code would delete again at its next cleanup opens **Pull…** first, which says so.',
          'Without dragging: tick them and press the account chip above the list.',
        ],
      },
      {
        heading: 'Restore a backup',
        steps: [
          "On an account's backup, press **Restore…** (or drag the backup onto another account to restore into that one).",
          'Choose **Backup of** and **Restore into**.',
          'Tick the sessions to restore. New ones start ticked; each says how it compares with the copy here.',
          'Press **Restore N sessions**.',
        ],
        points: [
          'Old sessions get a warning first: Claude Code deletes conversations older than its cleanup period. Press **Restore anyway** to go on.',
          'To make the backup win over the copies the account has, tick **Force: replace the copies … has**. It needs the desktop app, or a device allowed dangerous actions.',
        ],
      },
      {
        heading: "Pull another computer's conversations",
        steps: [
          "Press **Pull…** (beside **Your backups** for every account, or on one account's backup), or drag a backup onto its own account.",
          'Check what each session will do, for example **Newer in the backup — replaces the copy here, kept for undo**, **Changed on both — kept side by side** or **Running here — skipped**.',
          'Press **Pull N sessions**.',
        ],
        points: [
          'A session changed on both computers is kept twice, never merged.',
          "To make the backup win, tick **Force: the backup's copy replaces …**. **Force backup…** on an account does the opposite. Both need the desktop app, or a device allowed dangerous actions.",
        ],
      },
      {
        heading: 'Undo a pull or a restore',
        steps: [
          'Under **Recent**, find the job: **See all** opens older ones on **Accounts › Recent changes**.',
          'Press **Undo**.',
          'Press **Tap again to undo**.',
        ],
        points: ['Undo is possible for seven days. A backup itself has nothing to undo.'],
        links: [{ label: 'Open Recent changes', path: '/accounts/changes' }],
      },
      {
        heading: 'Storages and archives',
        intro:
          'Besides the backup folder you can add storages: folders for archives and for sets of conversations you share.',
        steps: [
          'Under **Storage**, press **Add storage…**.',
          'Pick a **Suggested:** folder or type one in **Folder**, add a **Label** if you like, and press **Add storage**.',
          'On a set, press **Move here…** (or **New set…** on the storage).',
          'Under **What**, choose **Conversations** and tick them.',
          'Under **How**, choose **Copy** to keep them here too, or **Move** to archive them.',
          'Press **Check what it does**, then the button that names it, such as **Archive 3 conversations**.',
        ],
        points: [
          '**Bring back…** on a set restores its conversations the same way.',
          "When the account already has a conversation and the set's copy is different (you continued it on another computer, say), press **Replace with the set's copies**: the account's copy is kept for undo. One that is open here is never replaced.",
          "On the desktop, drag an account onto a storage's set to open **Move here…** from it, or drag a set onto an account to open **Bring back…** into it.",
          'Removing a storage leaves its files where they are.',
        ],
      },
      {
        heading: 'Folder pairs',
        intro:
          'A pair links a folder here to the folder with the same projects on another computer, so a pulled session lands in the matching project here (and back again).',
        steps: [
          'Under **Folder pairs**, type the folder on this computer in **Folder on …**.',
          'Pick the **Other computer**.',
          'Fill in **Its folder**.',
          'Press **Add pair**.',
        ],
        tips: [
          "Another computer shows here once it has backed up to or pulled from these backups; **Look again** checks. A pull's report offers **Pair a folder…** with the fields filled in.",
        ],
      },
      {
        heading: 'Continue a conversation from another computer',
        intro:
          'When you continue a conversation that another computer started and no pair says where its folder is here, Mother Claude asks: **Choose its folder on this PC** (or **on this Mac**).',
        steps: [
          'Read where the conversation worked on the other computer.',
          'Pick one of the folders here that look like it (the likeliest is picked), or choose **Another folder** and type its full path.',
          'Leave the **Pair** box ticked to remember the match, or untick it for this conversation only.',
          'Press **Continue here**.',
        ],
        points: [
          'The conversation runs in the folder you chose; it is not moved.',
          "With **Pair** ticked, the folders are paired (the ones above both projects when they share a name), so that computer's other conversations there continue here without asking.",
          '**Cancel** does nothing. A message you were sending stays unsent, with **Retry**.',
          'It appears for **Continue here**, a message to an ended conversation and **Continue on another account…**, and also when the folder is gone from this computer.',
          'From a phone you can only pick a folder Claude Code already trusts on your computer.',
        ],
      },
      {
        heading: 'Mac and Windows, step by step',
        steps: [
          'On the first computer: choose the backup folder, generate the passphrase and press **Back up now**.',
          'On the second computer: choose the same folder, the way that computer reaches it.',
          'On the second computer: press **Set a passphrase…**, then **Use my own…**, type the same passphrase and press **Save in the Keychain**.',
          "Optional: under **Folder pairs**, pair your projects folder with the other computer's.",
          'Press **Pull…**, then **Pull N sessions**.',
          'Open a conversation and press **Continue here**. Choose its folder if asked.',
          'To go back: **Back up now** on this computer, then **Pull…** on the other.',
        ],
        tips: [
          'Give each account the same name on both computers: backups are matched by account name.',
        ],
      },
      {
        heading: 'From a phone',
        points: [
          'A paired phone can do everything here except set or change the passphrase. It uses the buttons: dragging is for the desktop.',
          'Force actions and folder trust need a device allowed dangerous actions (**Phone & devices** in the desktop app).',
        ],
      },
    ],
  },

  // ─────────────────── The browser (Settings and connections), then Teams
  {
    id: 'browser',
    title: 'The browser extension',
    icon: 'globe',
    group: 'settings',
    summary: 'Let sessions read and act in your own Chrome, Edge or Brave, with your approval.',
    intro:
      'The Mother Claude extension lets your Claude Code sessions read and act in your own browser, signed in as you. Each session works only in its own coloured tab group, every site starts **Off**, and risky steps wait for your answer. ChatGPT conversations use it by the same rules. The extension talks only to Mother Claude on this computer; what a session reads goes to Claude, or to ChatGPT in its conversations.',
    keywords: [
      'chrome',
      'edge',
      'brave',
      'extension',
      'tab',
      'tabs',
      'site',
      'side panel',
      'lease',
      'incognito',
      'inprivate',
      'private window',
      'window',
      'public page',
      'web page',
    ],
    sections: [
      {
        heading: 'Install the extension',
        steps: [
          "On the project's **Releases** page, under **Assets**, download `mother-claude-chrome-<version>.zip`.",
          'Unzip it into a folder you will keep: the browser loads it from there each time it starts.',
          'Open `chrome://extensions` (`edge://extensions` in Edge, `brave://extensions` in Brave).',
          'Turn on **Developer mode**.',
          'Press **Load unpacked** and choose the unzipped folder (the one that holds `manifest.json`).',
          'Pin **Mother Claude** from the puzzle-piece menu.',
        ],
        points: [
          'It works in Chrome, Edge, Brave and Chromium 116 or later, not in Firefox or Safari. Each browser pairs on its own.',
          'Phones cannot run it.',
        ],
      },
      {
        heading: 'Pair the browser',
        steps: [
          'In Mother Claude, open **Browser**.',
          'Press **Pair a browser**. A code appears; it works once, for 5 minutes.',
          'In the browser, click the Mother Claude button: the side panel opens on **Pair this browser**.',
          'Type the code in **Pairing code** and check **Name of this browser**.',
          'Press **Pair**.',
          'When the panel says **Connected**, press **Done** in Mother Claude.',
        ],
        notes: ['Pairing is done in the desktop app, or on a phone allowed dangerous actions.'],
        links: [{ label: 'Open Browser', path: '/browser' }],
      },
      {
        heading: 'Choose what sessions may do on a site',
        intro: 'Every site has a mode: **Off** (the default), **Read** or **Act**.',
        steps: [
          "Under **Site modes**, press **Off**, **Read** or **Act** on **Every other site** or on a site's row.",
          'To add a site, type its address (such as `https://github.com` or `https://*.example.com`), pick a mode and press **Add**.',
        ],
        points: [
          'In the side panel, **This tab** sets the mode of the site you are on. **Use the default for this site** clears it.',
          "A site's own entry beats a wildcard, and `https://*.example.com` covers the subdomains but not `example.com` itself.",
          'Sensitive sites (a built-in list of payment, banking and sign-in sites) stay **Off** until you give one its own mode, and always ask before a session opens or acts on one.',
          'On social sites such as Facebook, Instagram, X, LinkedIn and YouTube, a session asks you before it publishes, comments or sends anything. The card shows what is written, and only that goes out.',
          '**Act** on **Every other site**, on a wildcard or on a sensitive site needs the desktop app, or a device allowed dangerous actions.',
        ],
      },
      {
        heading: 'Give sessions the browser tools',
        points: [
          "Sessions use the browser through Mother Claude's tools, which are on by default (**Settings › Claude Code tools**).",
          'Sessions started outside Mother Claude also need the Mother Claude plugin (**Sessions started elsewhere**).',
          'A session that was already running needs `/reload-plugins` or a restart. In the side panel it shows **No browser tools** until then.',
        ],
        links: [{ label: 'See Claude Code tools', path: '/help/claude-code-tools' }],
      },
      {
        heading: 'Tab groups',
        points: [
          "A session's first browser action opens a coloured tab group named after the session and its project. It works only in its own groups' tabs: one group in each window it uses.",
          'Drag a tab into the group to give it to the session, or out to take it back.',
          "The side panel's **Sessions in this browser** shows what each one is doing.",
          "In Mother Claude, a session's page shows a chip with its group's colour and how many tabs it has in every browser. Tap it for the tabs by browser: each one's title and address (never its query string), **private window** where it is one, the one it acts in marked, and **Stop**.",
          'A session stays connected to its tab group until you press **Stop**, close the group, close the browser or quit Mother Claude — however long it goes without a browser action, and even after it ends.',
        ],
      },
      {
        heading: 'Several browsers and private windows',
        points: [
          'Pair the extension in each browser you use, Chrome and Edge for example: a session can then work in all of them at once, with a tab group in each. It names the browser when it opens a tab there.',
          'Actions that name no tab go to the browser the session worked in last. Its tab numbers never repeat across browsers.',
          'A session can open a private window (Incognito in Chrome, InPrivate in Edge) when it needs a clean, signed-out browser. Its tabs there show **private window**, and so do approval cards.',
          'Closing a window, or a whole browser, ends only the tabs that were there: the session keeps its others, and it is not a Stop.',
          'On the **Browser** page each session is one row listing its browsers, and its **Stop** stops it in all of them.',
        ],
      },
      {
        heading: 'Let the extension into private windows',
        steps: [
          'Open `chrome://extensions` (`edge://extensions` in Edge).',
          'On **Mother Claude**, press **Details**.',
          'Turn on **Allow in Incognito** (in Edge, **Allow in InPrivate**).',
        ],
        points: [
          "The browser restarts the extension. The browser's row on the **Browser** page then says **private windows allowed**.",
          'Until then, a session that asks for a private window is told how to turn it on, and nothing opens. It needs extension 0.1.6 or later.',
        ],
      },
      {
        heading: 'Several sites, network, cookies and storage',
        intro:
          'Sessions can work on many sites at once and look at what you would see in the developer tools.',
        points: [
          'A session can keep several tabs in its group, one site in each, and work in them side by side. Each site keeps its own mode.',
          "**Network**: the requests a tab made (address, status, size, time), one in full with its headers and bodies, and WebSocket messages. Recording starts with the session's first action in the tab: reload a page to see its requests from the start.",
          '**Cookies**: names, expiry and flags of the cookies sent to the page. Their values, and setting or deleting one, wait for your approval.',
          "**Cookies for another program**: a session can save a site's cookies to a private file for a program on this computer, such as a downloader. It gets the file's path, never the values. It asks you first, and the file is deleted after 10 minutes.",
          "**Storage**: the site's local and session storage, and its IndexedDB databases (read only). Values, and every change, wait for your approval.",
          'Sign-in headers (such as `Authorization` and `Cookie`) always show as `«redacted»`.',
          "Network requests, cookies, screenshots and the console need the extension's **debugger** permission. Chrome shows a bar while it is in use.",
        ],
      },
      {
        heading: 'Approvals',
        points: [
          "Requests appear in the Inbox, on the session's page, under **Waiting for you** on the **Browser** page, and in the side panel. The first answer wins; no answer within 5 minutes counts as no.",
          'Always asked: a sensitive site, forms with password, card or one-time-code fields, running a script, uploading files, reading or changing cookie and storage values, publishing or sending on a social site, going over the per-minute limit, and any action in the minute after a Stop.',
          '**Always…** on a card saves a standing grant. Grants are listed under **Always allowed**, where **Remove** takes one back.',
        ],
      },
      {
        heading: 'Stop and Resume',
        steps: ['In the side panel, press **Stop** on the session.'],
        points: [
          'Its running command fails, its approvals are withdrawn, and its browser actions are refused for 60 seconds, in every browser it works in. Ungrouping its last tab group does the same; closing a window does not.',
          '**Resume** lifts it early, from the side panel or under **Sessions using the browser** on the **Browser** page (which has **Stop** too).',
          'During that minute, other sessions acting in those browsers need approval.',
        ],
      },
      {
        heading: 'Work on the tab you are on',
        intro: 'Bring a session you already have to the page in front of you.',
        steps: [
          'Open the page and click the Mother Claude button.',
          'Under **This tab**, press **Read** or **Act**.',
          "Under **Work here with a session**, choose the session (**Refresh** if it isn't listed).",
          'Write in **What should it do here?**.',
          'Press **Connect and send**.',
        ],
        points: [
          "The tab joins the session's tab group in its own window, a private one too. Later, **Tell it what to do** on its card sends more.",
          "The session gets your words and the site, never the page's title or path.",
          'A session that runs without permission prompts is told what to do from the desktop app only.',
        ],
      },
      {
        heading: 'Public pages, without your browser',
        points: [
          "A page anybody may read needs no paired browser: Chrome, Edge, Brave or Chromium on this computer opens it out of sight, in an empty profile that is signed in nowhere and deleted right after. The session gets the page's text once its scripts have run, and a picture of it when it wants to see it.",
          'It only reads. For anything behind a sign-in, or to click and type, sessions use your own browser as above.',
          'Only public addresses are opened, never anything on your computer or your home network.',
          'A page that sends its visitors on to another site is not followed by itself: the session asks for that address too. So what you allow for one site stays with that site.',
          'Claude Code asks you first, as the session’s permission mode says. **Allow for…** on that card allows web pages: this site or any, for the session, its project or everything on this computer. ChatGPT conversations ask the same way.',
          '**Activity** lists each page read this way by its address, never what it said.',
        ],
      },
      {
        heading: 'What is never done',
        points: [
          'Sessions never type into password, card, one-time-code or other secret fields: they ask you to type them yourself.',
          "Uploads come only from the session's project folder or a folder you added under **Folders sessions may upload files from**, in **Options** on the **Browser** page, never from Claude Code's folders, `~/.ssh` or files that usually hold secrets.",
          'Up to 5 MB in all, files go straight to the page. Larger files, such as videos (up to 4 GB each), are read by Chrome itself: turn on **Allow access to file URLs** for the Mother Claude extension (`chrome://extensions` → Mother Claude → Details).',
          '**Activity** records the tool, site, path, outcome and time, never what was typed or read.',
        ],
      },
      {
        heading: 'Remove a browser, or update the extension',
        points: [
          'To unpair, press **Remove this browser** (the bin) next to it under **Browsers**, then **Remove**. This needs the desktop app, or a device allowed dangerous actions.',
          "To update, unzip the new release into the same folder and press the reload arrow on the extension's card in `chrome://extensions`. The pairing stays.",
        ],
      },
    ],
  },
  {
    id: 'teams',
    title: 'Teams of sessions',
    icon: 'layers',
    group: 'teams',
    summary:
      'A lead and role sessions working through a task board, across folders and computers, and how you manage them.',
    intro:
      "A team applies a template to a project and the other folders the template names, on this computer or your others: a lead session plans each goal and writes its tasks on the project's board, role sessions do them, each in its folder and its own files, another role reviews the work, and they write to each other in the team's thread. Mother Claude starts, wakes and stops the sessions it runs, as capacity allows. You change a team while it runs, see what waits for you, pause it, give it tasks on a schedule and see what happened and what it cost. **Teams** has three tabs: your teams, the **Templates** they start from, and **Capacity**.",
    keywords: [
      'team',
      'role',
      'lead',
      'board',
      'task',
      'template',
      'worktree',
      'workflow',
      'flow',
      'handoff',
      'diagram',
      'folder',
      'thread',
      'message',
      'account',
      'new project',
      'goal',
      'plan',
      'approve',
      'dependency',
      'proposal',
      'ruling',
      'kind',
      'evidence',
      'review',
      'verdict',
      'finding',
      'diff',
      'gate',
      'merge',
      'pull request',
      'finish',
      'playbook',
      'needs you',
      'pause',
      'routine',
      'schedule',
      'activity',
      'cost',
      'export',
      'import',
      'change a team',
      'several teams',
      'module',
      'mini-app',
      'super app',
      'copy',
    ],
    sections: [
      {
        heading: 'Start a team',
        steps: [
          'Open **Teams** and press **Start a team** (on every tab of Teams).',
          'Choose the **Project**. On the desktop you can instead type any folder of this computer, press **Choose…** to pick one, or make one with **New project…** (below).',
          'Choose a **Template**: they are grouped by what they are for. Open **How this team works** to watch a task go through the team, step by step, as you set it up here.',
          'If the template names **Folders** besides the project, say where each one is: its **Computer** (this one or a paired one) and its **Folder**. An **optional** one may stay empty.',
          'With several accounts, choose the **Account**.',
          "Optional: write a **Brief for the lead (optional)**, or press one of the template's examples under **Start from an example:** to fill it in; **Before you start:** says what to have ready, **What comes out:** what the team delivers. The brief becomes the board's first goal.",
          'Under **How careful**, choose **Its usual care**, or **A first version soon** for something you want to try first (below).',
          "Under **Each goal's plan**, choose **Ask me** to approve each goal's plan before its tasks start, or **Go ahead** to let the lead start them. The template decides which is chosen first; the built-in ones ask you.",
          "Under **Each goal's final review**, choose **Ask me** to give each goal's final verdict yourself once its tasks are done, before the lead finishes it, or **Go ahead** to leave it to the team. The built-in ones ask you.",
          'Under **Roles**, **All roles** sets the **Model**, **Effort** and **Permission mode** of every role Claude runs at once; each can still be changed below. The line under each name says what the role really runs with, and why. Change its **Model** (picked from what Claude Code or ChatGPT offers you), **Effort**, **Permission mode**, **Computer** or **Start with the team** if you like: what you choose holds in this team. With several accounts, **Advanced** gives a role an account of its own.',
          'To change anything else of the template for this team alone, press **Change more for this team…** (below).',
          'If the template comes with **Routines**, tick the ones the team should file on its board at their times; none is ticked at first.',
          'Press **Start the team**.',
        ],
        points: [
          'Built-in templates. **Software**: Software delivery, Spec-driven delivery, End-to-end delivery, Bug fixing, Several projects, Across your computers, Mac and Windows delivery, Several teams, one application, Module team, Maintenance crew, Migration & modernisation, and Security review & hardening. **Products, apps & games**: Product discovery & delivery, Game studio, Mobile app and Website. **Marketing & media**: Campaign studio, Marketing campaign and Content production. **Writing & content**: Documentation, Long-form writing, Translation & localization, and Course & training material. **Research & data**: Research & analysis, and Data analysis & report. **Business & operations**: Browser operations, Support knowledge base, Proposal & RFP response, Policy & contract review, Hiring kit and Event planning.',
          'Some teams take a whole job: **Campaign studio** goes from the research to the words, pictures and films for each page a campaign runs on; **Game studio** and **Product discovery & delivery** find out first, then ask you whether to build at all. Each step is a goal of its own, whose plan you approve.',
          'Outside **Software** and **Products, apps & games**, a template works in any folder: make one with **New project…** for the plan and the work. Its roles keep to their own files, and a role that checks the work changes nothing.',
          'When the template has Mother Claude run its gate, **Start the team** first shows the command, which then runs unasked on code a role just wrote: press **Run it and start the team** only if you trust it. It takes the desktop or a device allowed dangerous actions, and **Resume** asks the same.',
          'A folder is in one team at a time. Roles with their own worktree need their folder to be a git repository.',
          "Another computer's folders are offered from the projects it knows. A typed folder, **Choose…** and **New project…** are on the desktop only; a phone offers the known projects.",
        ],
        tips: [
          "Claude Code's own agent teams, in your interactive sessions, are not Mother Claude's teams: what they report is under **Sessions › Agents › Teammates**.",
        ],
        links: [{ label: 'Open Teams', path: '/teams' }],
      },
      {
        heading: 'Change the template for one team',
        intro:
          'A template holds your usual settings. Each team you start from it can have others, and the template stays as it is.',
        steps: [
          'In **Start a team**, press **Change more for this team…**. The template opens as a diagram, as this team would have it.',
          'Select a role to change its instructions, files, budget, kinds of tasks and the rest, add and delete roles, or take some from another template (**Add from a template…**). Select **Review**, **Merge** or nothing for the reviews, the checks and the settings of the team.',
          'Press **Use for this team**. The sheet says **Changed for this team**; **Undo the changes** goes back to the template.',
          'Press **Start the team**.',
        ],
        points: [
          "A **Model** or an **Effort** you choose for a role holds for every task of that role in this team, the lead's too.",
          'Where you choose nothing, the field says **By your rules**: the rules under **Teams › Capacity › Models** choose by the kind of each task. The model and effort a template names are used only where those rules say nothing.',
          'While the team runs, **Change the team** changes the same settings (below).',
        ],
      },
      {
        heading: 'A first version soon, or with care',
        intro:
          'A team reads every finished task before the next one builds on it. That finds mistakes early, and it takes time: most of a large goal is one task waiting for another.',
        points: [
          '**A first version soon** leaves that out: the lead plans the smallest version that works from end to end, a finished task counts at once, and the whole is reviewed once, at the end. Everyone works at high effort at most, unless you choose more for a role, and small flaws are named instead of fixed. Checks Mother Claude runs go on as ever.',
          "Choose it when you start the team, or press **Aim for a first version soon** on the page of a team that runs: its roles hear so at once. **Its usual care again** brings the reviews back for every task finished from then on. It is not remembered for the template's next team.",
          "What makes a team slow is mostly not its number of roles: **max** effort (**Teams › Capacity › Models**), many tasks in a row for one role, and a reviewer who reads everything at that effort. A goal's sheet shows which it was, under **Where the time went**.",
          'A job of a few hours is often done sooner by one session. A team pays off when several parts can be built side by side, or when the work must be checked by somebody who did not write it.',
        ],
      },
      {
        heading: 'Start on a new project',
        steps: [
          'In **Start a team**, press **New project…**.',
          'Under **In the folder**, give the folder it goes in (or press **Choose…**), then its **Name**.',
          'Press **Make the folder**. Mother Claude makes it, a git repository with a first, empty commit, and takes it as the project.',
          'Choose the rest and press **Start the team**.',
        ],
        points: [
          "A name is one folder's name that Mac and Windows both keep as it is. The folder is never made inside a Claude Code configuration folder or Mother Claude's data folder.",
        ],
      },
      {
        heading: 'What needs you',
        intro:
          "What your running teams wait for from you is one list, **Needs you**: first on the **Teams** tab (every team's, each with its team) and on a team's page (its own, above the roles). The menu's **Teams** item and the phone's **Teams** tab show how many.",
        points: [
          'Each line says what it is, how long it has waited and what it is about, with one button: **Plan to approve** (**Read the plan**), **Review** (**Review it**), **Final review** (**Review the change**), **Role asked for** (**Grant or decline**), **Team asked for** (**Start or decline**), **Waits for a team** (**Open that team**), **Question** (**Answer it**), **Role waits** and **Budget** (**Capacity**), **Role could not start** (**Start it again**), **Stalled** (**See the role**), **To do elsewhere** (**Done**), **Waits for a computer** (**See the checks**) and **Gate** (**Confirm the command**, or **Give the gate to the lead**).',
          "On a team's page the button answers it there; on the **Teams** tab it opens the team's page at that goal, task or request. Each team's card says how many of them are its own, such as **2 need you**.",
          'Your phone gets a notification when each one begins, and one reminder if it still waits after the time you chose under **What still needs you** in **Teams › Capacity › Settings** (an hour unless you change it).',
          'The list is worked out from the board and the team each time it is read: it survives a restart and is the same on every device. A stopped team needs nothing.',
          'Claude Code asks about some commands even when a role runs without permission prompts, such as deleting a folder named by a variable. When nobody answers for 10 minutes, the role hears no and goes on another way, so the team does not wait all night. Change the time under **A question nobody answers** in **Teams › Capacity › Settings**, or press **Never ask me…** on the team’s page to have such roles hear yes at once (see **Permissions**).',
        ],
      },
      {
        heading: 'A team across several folders',
        intro:
          'A template can name folders besides the project, such as an app, its API and its documentation, each with a folder of its own, maybe on another computer.',
        points: [
          "Each role works in one of them, or in the project when it names none: its session, its worktree and the files it may change are that folder's. It can be given others to use as well.",
          'When you start the team you say where each folder is. A role whose optional folder you left out never starts and gets no task; its card says why.',
          "The team page lists the folders under **Folders**, and each role's card the folder it works in.",
        ],
      },
      {
        heading: 'The board',
        points: [
          'Tasks move through **To do**, **Claimed**, **In progress**, **Review**, **Done**, **Failed** and **Cancelled**. On a phone, a **Status** picker shows one column at a time.',
          'Once the board has goals, it has a lane for each: its status, how many of its tasks are done, and its tasks. A goal that ended starts folded; the button before its title folds or unfolds it. **Tasks of no goal** come last.',
          'The lead writes the tasks, and the role sessions report on theirs. You can add goals and tasks too.',
          'A card says what holds its task: **waits for the plan**, **waits for #3** (a task it builds on), **waits for the merge of #3** (that task is done, its work not merged yet), **waits for goal #2** (a goal its goal comes after), **cannot start** (a task it builds on ended without being done, or a goal its goal comes after was cancelled), **proposed**, **needs a decision** (or **needs you**), **looks again at 14:30** (its role set it aside until then, for something outside), **waits for you elsewhere**, **blocked**, and, once it is done, **to be merged** and **concerns** when it finished with some.',
          "A goal's lane says **after goal #2** while its tasks wait for that goal, and **a question for you** when the lead asks you about it.",
          'A task in **Review** says where its review stands: **stage 2**, **needs your review**, **ruling due** or **gate runs**. One a review sent back says **sent back**, and one whose gate failed **gate failed**. A review task shows under the task it reviews (**its review**), a goal’s final review at the head of its lane, and neither counts among the board’s tasks.',
        ],
      },
      {
        heading: 'Goals and their plans',
        intro:
          'A goal is what the team works toward, and what done looks like. The brief you start a team with is its first goal; every task can belong to one.',
        steps: [
          'To add a goal, press **New goal**, fill in its **Title** and **Brief**, optionally tick under **Comes after** the goals it builds on, and press **Add the goal**.',
          "The lead plans it: it writes the plan, in a file of the project when it may (**Plan file**), and the goal's tasks. Those tasks wait until the plan is approved.",
          "When the team asks you, the goal shows **Waits for your approval** and your phone gets a notification (**Plans**). Tap the goal's title to open it.",
          'Read the plan and its tasks, then press **Approve the plan**: its tasks start as capacity allows. Or write **What to change (to send it back)** and press **Send back**: the lead changes the plan and asks again.',
        ],
        points: [
          'With **Go ahead**, the lead sets each goal going itself once its tasks are written. You may approve a plan before anyone asks.',
          "A goal's sheet also lists its tasks with how many are done, the report the lead writes when it closes the goal, and the rulings given on it.",
          '**Cancel the goal** also cancels its tasks that have not ended.',
          'If the plan changes while you read it, its sheet says so, and **Approve the plan** waits until you read it again and press **I read it again**.',
          'While it plans, the lead may ask you what only you can decide about the goal. Its sheet says so, and under **The lead asks you** each question shows what its answer changes, its options (the one the lead **recommended** marked) and a field for your own words where it takes them. Pick, write, and press **Answer**, here or on your phone (**Questions**). Your answers stay under **What was agreed**.',
          'The lead asks for the approval of a plan once its questions are answered. You may approve it before.',
          'A goal can come after others: its plan can be approved at once, and its tasks start once each of those goals is done. Its sheet lists them under **Comes after**; to change them, open **Change what it comes after**, tick the goals and press **Save the order**.',
        ],
      },
      {
        heading: 'Add a task',
        steps: [
          'On the team, press **New task**.',
          'Fill in **Title** and **What to do**: what and why, and what done looks like.',
          'Optional: under **For the goal**, choose the goal it is for, and under **Builds on (task numbers)** the tasks it builds on, such as `3, 4`: it starts once each of them is done (accepted) and the lead merged its work.',
          'Optional: write its **Acceptance criteria (one per line)**.',
          'Pick the **Role** and the **Priority**. When roles share a kind, a choice such as **Any implementer** gives the task to the first of them that is free. When other teams work for this one, the list has them too.',
          'Optional: pick a **Class** and fill in **Files (one per line)** and **Constraints (one per line)**.',
          "Optional: under **Deliverables (one per line)**, name the files the task must leave in its role's folder, such as `docs/report.md`. Mother Claude checks each one when the task is finished.",
          'Press **Add the task**.',
        ],
      },
      {
        heading: 'Tasks on a schedule: routines',
        intro:
          'A routine puts a task on the board at the times you choose, such as every Monday at 09:00, "Update the dependencies". It uses no model and no tokens until its task is handed out.',
        steps: [
          "On the team's page, under **Routines**, press **New routine**.",
          'Fill in the task as for **New task**: **Title**, **What to do**, **For** (a role, any role of a kind, or **The lead gives it**), **Priority** and the rest.',
          'Under **When**, choose **Once**, **Every day**, **Every week** (with its days) or **Cron**, as for a scheduled prompt, and check the next times shown.',
          'Optional: tick **Skip it while the last task it filed is still open**.',
          'Press **Add the routine**.',
        ],
        points: [
          "Its task is Mother Claude's, waits and is reviewed like any task, and the lead hears of it. A routine never names a goal or the tasks it builds on.",
          '**Routines** lists each one with what it files and for whom, when next, and how its last run went (**Filed task 12**, **Skipped**, **Missed**, **Not filed**), with **File now**, **Turn off** or **Turn on**, **Change** and **Remove**.',
          'A stopped or paused team files nothing. A time missed while nothing ran is filed within 15 minutes (a one-time routine within a day); later it is marked **Missed**.',
          'A team keeps 20 routines at most. When one of its roles runs without permission prompts, adding, changing and filing its routines take the desktop or a device allowed dangerous actions.',
          '**History**, once a routine has run, lists its last 20 runs, newest first: how each went, the task a filed one put on the board and what that task cost, with the total.',
          'A template can come with up to five routines: **Start a team** offers them under **Routines**, none ticked, and **Import…** shows the task each one would file, every word.',
        ],
      },
      {
        heading: 'Work on a task',
        intro: 'Tap a task to open it.',
        points: [
          'Its sheet shows the goal it is for, the tasks it builds on and how far each is, and what it waits for.',
          'Change its **Priority**, its **Role** or what it **Builds on (task numbers)** until it ends.',
          'Type a **Note to the session** and press **Add note**.',
          "Press **Unblock** on a blocked task, or **Answer** when its holder needs something (below). One that waits for its goal's plan or for the tasks it builds on starts by itself, once the plan is approved and those tasks are done and merged.",
          "In Review, press **Accept** or **Send back**. Tick **Sending it back: give it a stronger model or more effort** first to escalate it; it is not offered for a role whose model and effort you chose. With review stages, **Accept outright** ends its review at every stage, and at a stage that is yours or the lead's you give your verdict instead (below).",
          "Under **Result**, a finished task shows its holder's **Concerns** and **Evidence, as the role reported it**: each command it ran, with its exit code and what it printed. Mother Claude ran none of it. A gate Mother Claude ran itself shows apart, under **Evidence, run by Mother Claude**.",
          "Under **Acceptance**, each criterion shows the answer its role gave when it finished: **Passed**, **Failed**, **Blocked** or **Not run**, with what showed it. Like its evidence, the answers are the role's claim.",
          '**What it changed, read by Mother Claude** gives the files and lines its work changed, as Mother Claude read them itself when it finished, and names the files its task does not.',
          'Under **Deliverables**, a task lists the files it must leave and, once finished, what Mother Claude found of each: **Delivered**, **Missing**, **Empty**, **Unchanged**, **Not a file** or **Not checked**. Its role cannot finish it as done while one is missing, empty or unchanged. Press **Read** to read one it delivered, here or on your phone: a Markdown document, plain text or an image, with whether it changed since.',
          "A goal's sheet has all of them in one place, under **Results**. **Copy text** or **Copy picture** puts one on the clipboard, **Save as…** saves it as a file, and on the desktop **Show in Finder** (or File Explorer) selects it in its folder.",
          '**Cancel task** stops it; **Reopen** brings an ended one back.',
          "Under **Messages**, a task's sheet shows what the team wrote about it.",
        ],
      },
      {
        heading: 'The code a task starts from, and merges',
        intro:
          "A role in a worktree of its own starts each task from the team's newest code, and what builds on a finished task waits until the lead merged its work.",
        points: [
          "A task opens with the git commands that bring its role's worktree to that code. The role runs them first, and exactly those need no permission. The task's sheet shows the commit and the commands under **The code it starts from**.",
          'Nothing of the role is lost: finished work that is not merged yet stays under the new code, and work that was turned down is kept on a branch, `mother-claude/kept/<role>-<task>`.',
          "On another computer, Mother Claude sends the code and sets the role's worktree there itself, before each task. The role's card says so meanwhile: **The code of task #4 is on its way to DESKTOP-PC**.",
          "A finished task whose work the lead has not merged says **to be merged**. Until it is, the tasks that build on it wait, and so do the checks on the goal's whole change, its final review and its close.",
          "Mother Claude finds the merge by itself. It can't tell a squash or a rebase: then the lead says so, or you do with **It is merged** on the task's sheet, also for work nobody is to merge.",
        ],
      },
      {
        heading: 'When a role proposes a task or needs you',
        points: [
          'A role that finds more work than its task proposes it on the board rather than doing it on the side. Its card says **proposed**; its sheet says who proposed it and from which task.',
          'Open a proposal and press **Accept the proposal** (change it first if you like), or **Decline**, with a note on why if you like. The lead may answer it too.',
          'A role that cannot go on says what it needs: more context, a decision, or access. The lead answers it or passes it on to you; a need for access comes to you at once.',
          'A question for you shows **needs you** on its card and a notice here, and your phone gets a notification (**Questions**). Open the task, write **Your answer** and press **Answer**: the role goes on, and the lead hears what you said.',
        ],
      },
      {
        heading: 'Rulings',
        intro:
          'The lead decides rather than let the work stall, and records each ruling: what it decided, why, and what it costs if it is wrong.',
        points: [
          "A goal's sheet lists under **Rulings** the ones given on the goal and its tasks.",
          'To record one yourself, open the goal and then **Record a ruling**: fill in **Decided**, **Why** and **What it costs if it is wrong**, and press **Record the ruling**.',
        ],
      },
      {
        heading: 'Reviews',
        intro:
          "A template can name review stages: who reads a finished task's work, in turn, before it is accepted — a role, any role of a kind, the lead, or you. Mother Claude holds every task to them, and the role that did the work never reviews it.",
        points: [
          "A finished task goes to **Review**, at its first stage. At a role's stage Mother Claude opens a review task for that role, under the task on the board (**its review**): the role reads the change and approves it, or asks for changes with what it found.",
          'Approved at the last stage, the task is done. Changes send it back to its role with the findings; done again, it comes back to the stage that sent it.',
          "A stage with **Only when these files change** takes only a task whose change touches one of those files, such as `server/auth/`, and lets the others go on to the next stage; a task whose change Mother Claude could not read goes through it, to be safe. A goal's final review goes through every stage.",
          'A stage marked **Only a goal’s final review** takes no task: a tester on Windows, for instance, tries the finished goal once instead of every task. Tick kinds of work under **Goals it is for**, and it is left out of a goal without any: after research alone there is nothing to try.',
          "After the template's rounds (three unless it says otherwise), a new session of its role takes the task over, on a stronger model unless you chose the role's, for two more rounds. Sent back after those, it waits for the lead's ruling.",
          "A task's sheet says the stage and round it is at and who reviews it there, and lists the **Verdicts** with their findings.",
          "Under **What it changed**, press **Show what it changed** for the files the task's work changed, the lines added and removed and its commits, then a file to read its changes. Once a verdict was given, **Since the last verdict** shows only what changed after it.",
          'Without stages, the lead reviews each finished task as before, unless the template says the team reviews nothing.',
          'A role with a worktree of its own does not stand still meanwhile: it goes on with a task that does not build on the one being read, up to two at a time. What a review sends back comes to it after the task at hand. In a team started before v0.25.0, this holds for the tasks its lead writes or changes from then on.',
        ],
      },
      {
        heading: 'Give your verdict on a task',
        intro:
          "At a stage that is yours, the task's card says **needs your review**, and your phone gets a notification (**Finished**), as it does for a task at the lead's stage, where you may answer in the lead's place.",
        steps: [
          'Open the task and read **What it changed**.',
          'Under **Your verdict**, say whether it does what its task asks.',
          'For each problem, press **Add a finding**: **How much it matters** (**Critical**, **Important** or **Minor**), the file and line if you like, and **What is wrong**. Add what you could not check, if anything.',
          'Press **Approve** to send it on to its next stage (or done), or **Ask for changes** to send it back to its role with your findings.',
        ],
        points: [
          'Asking for changes needs a critical or important finding, or work that misses or exceeds its task. You cannot approve work with a critical finding, or work that misses or exceeds its task.',
          "At another's stage, **Accept outright** ends the task's review at every stage, and **Send back** returns it to its role.",
          'Your verdict is on the work as you saw it. If its role finishes it again while you look, the sheet says so and keeps your verdict as you typed it, until you read what changed and press **I read it again**.',
        ],
      },
      {
        heading: 'The gate',
        intro:
          "A template's gate is the command a task's work must pass, such as `npm test`. The lead runs it before it merges, unless the template says **Mother Claude, after each finished task**.",
        points: [
          "Then Mother Claude runs it in the role's own worktree, on this computer, each time the role finishes a task, one gate at a time. The task's card says **gate runs**, and its review waits for it.",
          'A pass is added to the task under **Evidence, run by Mother Claude**, and its review opens. A failure, or a run past its time limit, sends the task back to its role with the end of what the command printed.',
          "The task's sheet shows **The gate, run by Mother Claude**: its last run, the end of its output and **Show the whole log**. **Stop the gate** lets its review go on without it; **Run the gate again** takes the desktop or a device allowed dangerous actions.",
          "Besides the gate, a template can have **Checks** (**Add a check**, on **Merge**), six at most, each a command with **What it checks**, a **Folder** (**Every folder**, as the gate, or one of the team's), **Tasks it checks** and **Only when these files change**: `cargo test` only when `src-tauri/` changed, for instance. A check runs when Mother Claude cannot tell what a task changed.",
          "Mother Claude runs the gate, then each check that fits the task, in turn, in the same worktree, and stops at the first that does not pass. The task's sheet then shows **The checks, run by Mother Claude**: each part with its command and result, and **Not run** for one after a failure. **Stop the checks** and **Run the checks again** work as the gate's buttons do.",
          "A check marked **On a goal’s whole change, before its final review** runs once all of a goal's tasks are done and merged, on the team's branch, in a folder of Mother Claude's own: your checkout is never touched, and the files git ignores stay there between runs, so dependencies install once. The goal says **Mother Claude runs its checks**, and its sheet shows **The checks on its whole change, run by Mother Claude**.",
          "A pass opens the goal's final review. A failure goes to the lead with the end of the output, to write the fix tasks, and the checks run again once those are done. **Stop the checks** lets the final review go on without them.",
          "It is code a role just wrote, run with nobody's approval each time: starting or resuming such a team shows its commands first, the gate's and every check's, and you confirm them only if you trust them.",
        ],
      },
      {
        heading: 'Checks on your other computers',
        intro:
          'A check can run on another of your computers, so a team built on a Mac also proves its work on Windows. Every computer checks the same code at the same time, and a task or a goal passes only when all of them do.',
        steps: [
          'Pair the computers and give this one the **Run** permission on the other (**Computers**, **Change**, tick **Run**). The project needs a copy there.',
          'In the template, on **Merge**, choose **Mother Claude, after each finished task** and **Add a check**. Under **Computer**, pick one of your computers, or **any Windows computer**.',
          'Start the team. **Where its checks run** names the computer; where several fit, you choose one.',
          'Confirm the commands. Each is shown beside the computer it runs on, and nobody is asked again, here or there.',
        ],
        points: [
          "It runs in a folder of Mother Claude's own there, at the code under test: the project's folder on that computer is never touched.",
          'That folder starts without what git ignores, so the command installs what it needs first: `npm install-test`, for instance, which then runs the tests.',
          "A failure sends the task back to its role with that computer's output. The task's sheet, and the goal's, shows each computer with its checks, and **Its log**.",
          'A computer that is off never fails a check. Its checks wait, say why, and go on by themselves once it is back. After ten minutes they are under **Needs you**, and your phone gets a notification (**Failures**).',
          '**Go on without** that computer when you do not want to wait. That is no pass: the goal keeps for good that it was not checked there and who decided so, and its final review reads it. No session can decide it.',
          'That computer lists them under **Computers › Activity › Runs**, with the team they are for.',
        ],
      },
      {
        heading: 'Packages: what a goal makes',
        intro:
          'A check on a goal’s whole change can bring back what it makes, such as the Windows installer and the Mac one, so you can try the app before you give your verdict.',
        points: [
          'On such a check, name them under **Files to bring back**, one glob per line, such as `dist/*.msi`.',
          "Once the check passes, the goal's sheet has them under **Packages**, above your verdict: each file with its size, the computer and the version it was made of, and its SHA-256, to compare when you pass it on.",
          '**Show in Finder** (or **Show in File Explorer**) opens their folder on the desktop; a phone or a browser has **Save**.',
          'Only what that run made is taken, up to 10 files and 1 GB, and never a file whose name usually holds a secret. What did not come is said there.',
          '**Made of an earlier version** means the change was fixed since: new ones take their place once the checks pass again. They are kept until 30 days after the goal has ended.',
          'Mother Claude never opens or runs one.',
        ],
      },
      {
        heading: "A goal's final review and finish",
        intro:
          "Once a goal's tasks are done and their work is merged, the team reviews its whole change, from where the team's branch was when its plan was approved. Then the lead finishes the goal as the template says.",
        points: [
          "The final review goes through the template's review stages, then to you when the team asks you (**Each goal's final review**: **Ask me**). The goal says **In its final review**, then **Waits for your final verdict**, and your phone gets a notification (**Plans**).",
          "Open the goal: under **Final review**, read **What it changed** and give **Your verdict** as on a task, here or on your phone. If the team's branch moves on meanwhile, your verdict waits until you read the change again, as on a task.",
          'Changes go to the lead, which writes the fix tasks; once they are done, the stage that asked reads the change again. Once changes were asked for, **Approve it as it is** takes the change without the fixes.',
          "Approved, the goal says **Approved: the lead finishes it**, and the lead does the **Finish step**: the work stays on the team's branch, or the lead merges it into another branch, or pushes it and opens a pull request. The lead runs each git or gh command itself: in a permission mode that asks, each is a card, which **Allow for…** can remember.",
          'A merge closes the goal only once Mother Claude finds it in the target branch. The closed goal keeps how it ended: the commit, the branch it was merged into, or the pull request.',
          "With a pull request, the closed goal also says where the lead's push left the team's branch, as this computer last saw it (its remote-tracking branch: Mother Claude asks no server): at the commit the review approved, at another one, or not there at all.",
        ],
      },
      {
        heading: 'How a goal went, and what the lead suggests',
        intro:
          "A goal's sheet says how it went, or how it goes so far, and what the lead would change in the team once it closed the goal.",
        points: [
          '**How it went** counts its **Tasks**, the ones accepted at their **First review**, the times they were **Sent back** at each stage, **Failed checks**, **New sessions**, **Rulings**, how often it **Needed you**, its **Time** and its **Est. cost**, then gives each role’s part, with how long it **Worked** and how long its tasks **Waited**.',
          '**Where the time went** shows what its tasks were in, the longest first: **Doing the work**, **Doing it again** after a review, **Being reviewed**, **Waiting for a reviewer**, for the lead, for you, or for its role. Below it is the longest row of tasks that run one after the other: that row decides how soon the goal can be done, with an estimate of what is left.',
          'A role is flagged only when its record is clearly worse than the rest of the team’s: five reviewed tasks or more, sent back more often than chance explains.',
          'Closing a goal, the lead may suggest up to five changes, under **The lead suggests**: a line for a role’s instructions, the rounds of review, a review stage or a check, each with why.',
          '**Apply** changes the team as your own change would, with the same checks: a check’s command is shown first (**Apply and let it run**). Tick **Also in the template “…”** to save it in the template the team was made from too, as a new version. **Dismiss** leaves the team as it is.',
          'A suggestion never changes a permission mode, a computer, an account, a budget, or the files and tools a role may use. Applying one takes the desktop or a paired device.',
        ],
      },
      {
        heading: "Write to the team's roles",
        intro:
          "Roles write to each other through Mother Claude (`team_send`), on this computer and on your others, without asking you. The team page's **Thread** shows what they wrote, newest first, and you write in it too.",
        steps: [
          'Under **Thread**, choose **To**: the lead, another role, or **Every role**.',
          'Optional: choose **About a task**.',
          'Write the message and press **Send**. With a keyboard Enter sends and Shift+Enter starts a new line.',
        ],
        points: [
          "A role whose session runs gets it at once; one that is not running gets it when it starts. Your messages and the lead's start a stopped role, as capacity allows. The answer under the box says who got it and who gets it later.",
          'A message to a paused session waits until it goes on; it never ends the pause.',
          'A role that runs without permission prompts takes a message only from the desktop app or a device you allowed dangerous actions; the box says so before you send.',
          "Tap a message's task number to open that task.",
        ],
      },
      {
        heading: 'Role sessions',
        points: [
          "A role with work starts for its most urgent task, as capacity allows; an idle one gets the next task. With nothing to do, it stops after the template's idle minutes, never mid-turn. Its conversation is kept.",
          "A role card's **Stop**, **Start** and **Resume** act on one role.",
          "Tap the role's session to open it and message it like any other session.",
          'A role that has to wait shows **Waiting** with the reasons; **Teams › Capacity** lists every role that waits, and why.',
          'A role that stops between turns holding a task, without its result, is asked for it once; if it stops again without one, the task goes to the lead to decide. Its card says **Asked for its result**. The lead is reminded once of each thing that waits for it.',
          'A role that sits quiet for 20 minutes with work of its own after that reminder, or gives no sign of life in its turn for 30, stalls its team: **Needs you** shows **Stalled**, and **See the role** shows its card, which says how long it has been quiet or silent.',
          'A role that asked another session something and waits for the answer says so on its card: whose answer, on which computer, since when, and what it asked. Tap the name to open that session.',
          'For each step of its work (planning a goal, doing a task, reviewing, finishing) a role reads a checklist that comes with Mother Claude, the same on every computer.',
        ],
        links: [{ label: 'See Capacity, routing and budgets', path: '/help/capacity' }],
      },
      {
        heading: "Each role's files",
        points: [
          'A role may change only the files its template gives it (its **owns …** list); read-only roles change nothing. A denied write shows a notice, and the role card counts **guard denials**.',
          "It is a fence, not a sandbox: writes through scripts, build tools or git aren't caught.",
          'Worktree roles work in `<project>/.claude/worktrees/<role>` on their own branch, which Mother Claude keeps. The lead merges.',
          "The other roles share the folder they work in. **What it changed** shows each task's own files there, committed or not, and the lead commits what it accepts.",
        ],
        tips: ['Add `.claude/worktrees/` to your `.gitignore`.'],
      },
      {
        heading: 'ChatGPT in a team',
        intro:
          'Claude runs every role unless you say otherwise. ChatGPT can run any but the lead: it suits roles that write, draw or give a second look.',
        steps: [
          'In **Start a team**, set **Run by** on a role to **ChatGPT**. To keep it that way, set it in the template instead (select the role, then **Run by**).',
          'Read the line that names the roles ChatGPT runs and whose ChatGPT plan they use. What they read goes to OpenAI: their tasks, what the other roles write to them and the project’s files.',
          'Press **Start the team**.',
        ],
        points: [
          'It takes tasks from the same board, hands in results, reviews and writes to the other roles like any role. Its card says **ChatGPT**, and you can open its conversation and write to it.',
          'It changes only its role’s own files, without asking you. Anything else it wants to change is refused, and it is told why. A command that needs more than reading is a card for you.',
          'It builds nothing and commits nothing: the lead commits what it left. What each task changed is shown on the task all the same.',
          'A template can leave it open: **ChatGPT where a computer has it, else Claude**. **Start a team** shows whom each role goes to, and you can still change it. In **Marketing campaign** the two writers are like that, and the designer is ChatGPT’s.',
          'It runs on the computer that has ChatGPT. When that is another one, it works there on a copy of the project, which must be in git, and its work comes back as a branch. That computer needs to give this one **Run** and **Drive**.',
          'When its plan is used up, Claude has the role until there is room again, and goes on with the task it was at. The card says until when. **Keep Claude** makes it stay Claude’s. The lead is told, as pictures have to wait.',
          'A role that must be ChatGPT’s can wait instead: in its settings, choose **It waits for ChatGPT**. It also waits while ChatGPT is off or signed out. It goes on by itself, in the same conversation, and after ten minutes your phone is told.',
          'Its tasks count as on the ChatGPT plan: they have no price in **Activity** or the reports.',
        ],
        links: [{ label: 'See Talk to ChatGPT', path: '/help/chatgpt' }],
      },
      {
        heading: 'Sessions a team may ask',
        intro:
          'A session you already have often knows what a team needs: the product, the project, a customer. Name it, and the team’s roles ask it by themselves.',
        steps: [
          'In **Start a team**, open **Sessions it may ask**.',
          'Find the session by its name or project and add it, up to 8, here or on a paired computer.',
          'Start the team. To change them later, press **Change…** beside **May ask** on the team’s page.',
        ],
        points: [
          'The session stays as it is and goes on working for you. The team only reads what it said and asks it questions: it never gives it a task, stops it or restarts it. While it is paused, the team does not ask it.',
          'Naming it is your yes: you are not asked for each question. A message to it, what its tools did, or a question to any other session is still a card.',
          'When ChatGPT runs a role, what the session answers can reach it, and so goes to OpenAI. So does what a role asks a ChatGPT conversation. The start says so.',
          'A session that runs without permission prompts is marked where you add it: it does what a role asks of it without asking you.',
          'While you pause what is allowed without asking, its questions are cards too.',
        ],
      },
      {
        heading: 'Tools of other apps',
        intro:
          'A role can work with an app of yours that Claude Code reaches as an MCP server: a film studio, an issue tracker, a shop. A template names the tools its roles use, and you say which of them run without asking.',
        steps: [
          'In **Start a team**, look at **Tools of other apps**. It is there when the template names some.',
          'Tick the ones the team may use without asking you each time, or press **All** for an app.',
          'Start the team. To change them later, press **Change…** beside **Tools of other apps** on the team’s page: it holds at once.',
        ],
        points: [
          'A tool you do not tick asks you at each call. So does a call that names a place Mother Claude guards, such as Claude Code’s settings, and every call while you pause what is allowed without asking.',
          'A role with **Bypass permissions** asks about nothing: it uses every tool, ticked or not.',
          'Saving or importing a template allows nothing: only you do, as you start a team or on its page. That needs the desktop app, or a device you let take dangerous actions.',
          'When an account has no MCP server of that name, the start says so. Add the server to Claude Code first, or every call fails.',
          'You name the tools in the template’s editor, by their exact names (`mcp__studio__film_status`), each with what it is for and who uses it.',
          'They are for the roles Claude runs. ChatGPT has servers of its own.',
        ],
      },
      {
        heading: 'Work that waits for something outside',
        intro:
          'Some work waits for something the team cannot do itself: a render, a deployment, a sign-off in another app. Its role sets the task aside until a time, and looks at it again then.',
        points: [
          'Meanwhile nothing runs for it and nobody is reminded. Its card says **looks again at 14:30**, and the task says what it waits for.',
          'Press **Look now** on the task to have its role go on at once, with a note if you like.',
          'When it waits for you, **Needs you** says what you do elsewhere, with a link to the place, and your phone is told once. Do it there, then press **Done**: the work goes on at once. Without that it goes on by itself when the role looks again. It stays on the list until one of you says it is done.',
          'The role keeps the task. It does another one meanwhile when it says that it can: up to five wait so at a time, and each comes back to it at its time. A role that works in a worktree of its own takes no other, as the next task would land on top of this one. For two such pieces of work at a time, give the template two roles of one kind.',
        ],
      },
      {
        heading: 'Films and other files among the results',
        intro:
          'Under **Results** on a goal, and on each task, a film or a recording a team delivered plays in place, on your phone too.',
        points: [
          'MP4 and WebM films and M4A, MP3 and WAV recordings play, and you can jump in them, whatever their size.',
          '**Save as…** saves any file a task delivered, also one Mother Claude does not show, such as a web page or a PDF.',
          'A film on another computer comes here once you press **Bring it here** or **Save as…**: the page says how much of it has come.',
          'If your browser cannot play one, save it and open it in a player.',
        ],
      },
      {
        heading: 'Example: a campaign from a session you already have',
        intro:
          'One of your sessions works on a product. You want posts about it, with pictures, and you publish them yourself.',
        steps: [
          'Press **Start a team** and choose **Marketing campaign**. Make a folder for the campaign with **New project…**.',
          'Under **Start from an example:**, press **Posts about a product one of your sessions knows**, then say in the brief which product and which channels.',
          'Under **Sessions it may ask**, add the product’s session.',
          'Look at **Roles**: Claude leads, researches and checks; ChatGPT writes and draws, on the computer of yours that has it. Press **Start the team**.',
          'The team asks the session for the facts and writes a plan. Approve it when it asks you.',
          'Open the goal: the posts and pictures are under **Results**, each checked by the brand reviewer. Copy or save them, and publish them where you like.',
        ],
        points: [
          'The team posts nothing.',
          'Without ChatGPT on any of your computers, give the designer to Claude as you start: it then describes each picture instead of making it.',
          'A picture costs about as much of the ChatGPT plan as three to five answers. When the plan is used up, Claude goes on with the words, and the pictures wait.',
        ],
      },
      {
        heading: 'A role on another computer',
        intro:
          'A role can run on another of your computers: the lead plans on your Mac while a Windows role works on your PC, on the same board.',
        steps: [
          'On the computer that will run it, give this one the **Run** permission in **Computers**.',
          'In the template, give the role `"machine": "DESKTOP-PC"` (a paired computer’s name, or `os:windows` for any Windows one), or choose its **Computer** when you start the team.',
          'Start the team. The role starts on that computer when it has work.',
        ],
        points: [
          "It works there in a worktree of its own, at this project's code. Your copy there is not touched.",
          'Its tasks are on this board. When it finishes one, its work comes back here as a branch of that task, `mother-claude/<computer>/<team>/<role>-<task>`, which the task names; the lead reviews and merges it. The next task starts from your newer code either way.',
          "Its card says **on DESKTOP-PC**, and why it waits or could not start. That computer's **Teams › Capacity** counts it, not this one's; this one's lists it apart, under **On your other computers**, with that computer's last decision.",
          "It writes to the lead and the other roles in the team's thread, and reads what they write, when both computers run this version of Mother Claude; until then it writes on its task.",
          'A role whose folder is on that computer works in that folder itself (in a worktree of its own there when it uses one): nothing is copied either way, and its work stays there. That computer needs to give this one **Run** and **Drive**, and Claude Code there must trust the folder. Mother Claude never resets or removes that folder.',
          "When its session is stopped, a message you send it from either computer starts it again with its role's settings, then reaches it. If that computer can't run it now, the message is refused with why.",
          'That computer lists it under **Computers › Activity › Team roles**, where **Stop** and **Remove** act on it there.',
        ],
        links: [{ label: 'See Hand a task to another computer', path: '/help/machines-task' }],
      },
      {
        heading: 'Spread a team over your computers',
        intro:
          'With other computers paired, a team’s workers can run where there is most room, so that no single computer carries them all.',
        steps: [
          'On each computer that may take work, give this one the **Run** permission in **Computers**.',
          'In **Start a team**, tick **Spread its workers over your computers**. It is remembered for the template.',
          'Start the team. Each worker gets its computer as it first starts, and its card says which and why.',
        ],
        points: [
          'Room is free memory, idle processors and that computer’s limit on role sessions. When this computer has as much, the worker stays here.',
          'A worker stays on the computer it started on: its conversation is there. The lead always stays with the team. To keep a worker here too, choose **This Mac** (or **This PC**) as its **Computer** at the start.',
          'When the chosen computer cannot take it after all, the next one is tried at once.',
          'To send one role to a computer that has something, choose **One with Docker** (or another program) as its **Computer**, in the start sheet or in the template.',
          'A computer that does not have the project gets its code with the work, in a folder of Mother Claude’s own. The work comes back here as a branch the lead merges. A folder that is not in git, or is only a part of a repository, stays here with its roles.',
          'When no computer can take a role, it waits and its card says what each one lacks.',
          '**Its workers run** on the team’s page changes it for the workers that have not started yet. **Teams › Capacity › Settings** sets what new teams do, and **Capacity** shows the room on each computer.',
        ],
        links: [{ label: 'See What each computer has', path: '/help/machines-setup' }],
      },
      {
        heading: 'Give a role to a session that runs already',
        steps: ['On a role that is not running, open **Take role…**.', 'Pick the session.'],
        points: [
          "**Started elsewhere** lists sessions from a terminal or an editor that work in the role's folder. One needs the Mother Claude plugin (**Sessions started elsewhere**). Mother Claude tells it about its tasks but never starts or stops it. **Release role** gives the role back; its tasks return to the board.",
          "**Run by Mother Claude** lists the sessions Mother Claude runs in the role's folder itself. Confirm, and the session restarts between turns as the role's session: the same conversation, with the role's model, permission mode and instructions. From then on the team starts and stops it, like any role session.",
          "A role that works in a worktree of its own takes only a session started elsewhere: Claude Code makes the worktree when the role's own session starts, so press **Start** on that role instead.",
          "If the session can't take the role now (Claude is working in it, it is paused, capacity is used up), nothing is stopped and you see why. If it could not start as the role, it runs again as before.",
        ],
      },
      {
        heading: 'Change a running team',
        intro:
          'A team that runs can take new roles, lose roles and have its roles and settings changed, without stopping it.',
        steps: [
          "On the team's page, press **Change the team**, or the pencil on a role's card.",
          'The team opens as a template diagram: add a role, change one (its model, effort, permission mode, files, instructions, budget, computer or account) or delete one, and change the team’s settings on **Merge**, **Review** or with nothing selected (who approves, the review stages, the gate and its checks, the finish step).',
          "Press **Save changes**. When the change has Mother Claude run a new command, the gate's or a check's, **Run it and save** shows every command first.",
        ],
        points: [
          'A role whose session runs takes another model or effort at once, and it holds from then on; **By your rules** gives the choice back to your model rules. It takes any other change at its next start, told its whole new instructions. A role moves to another folder, computer or account, or goes, only once its session stopped and nothing of it runs or waits.',
          'It takes the desktop or a paired device; a role without permission prompts, a role moved to another computer or a gate or checks Mother Claude runs also takes the dangerous right.',
          "Each save keeps the team's settings as they were, the last 20: **Earlier versions**, in the team's diagram, lists them with the change that replaced each, and **Go back to this** loads one, to save as any change.",
        ],
      },
      {
        heading: 'A role the lead asks for',
        intro:
          'When the team misses a role, the lead can ask for one: what it is for, why, its instructions and the files it may change.',
        steps: [
          'Its line under **Needs you** says **Role asked for**; press **Grant or decline**.',
          'Read the role as the lead asked for it, and **Its instructions**.',
          'Optional: write **What you tell the lead (optional)**.',
          'Press **Add the role** to add it to the team, or **Decline**.',
        ],
        points: [
          'The lead hears your answer at once, or at its next start. It may have three requests open at a time.',
          "A team can let its lead add the roles it asks for itself: **Who grants a role the lead asks for** in the template's settings.",
          'The lead never asks for a role without permission prompts, on another computer, under another account or with a budget: those stay yours to set, with **Change the team**.',
        ],
      },
      {
        heading: 'Several teams, one application',
        intro:
          'An application too large for one team is shared by several. One team leads it, and others each do a part: a module of the same repository, or a mini-app with a repository of its own.',
        points: [
          "The leading team's lead writes a task for a team instead of a role. It becomes a goal on that team's board, from the application's newest code: that team's lead plans it, and its roles do it.",
          'Its plans and questions go to the leading lead, who passes on to you what only you can decide. You may answer any of them yourself at any time.',
          "What the team finishes comes back to the leading team as a branch. That team's checks and reviews read it, its lead merges it, and what builds on it starts then. What they ask for opens the goal again. A team with a repository of its own is reviewed there instead.",
          'A team keeps to the files it owns: Mother Claude refuses a change elsewhere by any of its roles, its lead too.',
          'One team leads at most eight, and a team that works for another leads none.',
        ],
        tips: [
          'One team is cheaper while a role can own a module, up to about three of them: every team adds a lead and a final review. Several pay off once each module has features of its own to plan, build and test at the same time.',
        ],
        links: [{ label: 'See Build an app with one team or several', path: '/help/teams-apps' }],
      },
      {
        heading: 'See and steer the whole application',
        intro:
          "On the leading team's page, **The application** lists every team of it: its goals, how far each is, who is at work and what it cost.",
        points: [
          'Each goal says whose move it is: yours first, then what a lead has to decide, then the work under way. Below are the tasks that wait to go to that team, and what they wait for.',
          "**Needs you** on that page has what any of the teams waits for, each with its team. What another team waits for opens on that team's page.",
          '**Pause all**, **Continue all** and **Stop all** act on every team at once. A team you paused by itself stays paused when the others go on.',
          "The leads write to each other, and nobody else writes across teams. A message is in both teams' threads.",
          'Name the files the teams agree on, such as `contracts/**`, under **Files they share (one per line)**: in the template, or with **Change the team** while it runs. When the leading team changes one, each team at work hears of it, and work handed over without the change says so.',
        ],
      },
      {
        heading: 'Check mini-apps with repositories of their own together',
        intro:
          'Each mini-app can pass its own checks and still not fit the others. The checks on a whole goal of the leading team therefore run on the application put together.',
        points: [
          "Mother Claude puts the version of each mini-app that the leading lead accepted at its folder, in a folder of Mother Claude's own. None of your repositories changes.",
          'A mini-app nothing was accepted of yet goes in as it was before its work. One nobody started, or whose place nobody said, is left out.',
          'On the checks of a goal, **It ran on the application put together** lists which version of each part it had.',
          "On another computer it runs the same way. Only the leading team's project has to be there.",
        ],
      },
      {
        heading: 'Start a team that works for another',
        steps: [
          "On the leading team's page, under **The application**, press **Start it** beside a part its template names. Or press **Start a team** on any tab, and choose the team that leads it under **Works for another team**.",
          "Under **Where it works**, choose a copy of the leading team's project (made on the desktop only), or a folder of yours for a team with a repository of its own.",
          'For a copy, check **Name of the copy** and its folder. The lines below say how much room it takes, and what stays behind.',
          'Under **What it owns there (one per line)**, list the files its roles may change, such as `src/pay/**`.',
          'For a repository of its own, say under **Where it belongs in the whole application** at which folder, such as `apps/pay`.',
          'Under **Its plans and questions**, choose who answers: the leading lead, or **Ask me**.',
          'Choose the rest and press **Start the team**. Mother Claude makes the copy first.',
        ],
        points: [
          'A copy is a git clone on this computer without a remote, so nothing is pushed from it by mistake. What git ignores, such as dependencies, is not copied, except the files `.worktreeinclude` names. The permissions and the daily budget you gave the project hold in its copies.',
          "On the team's page, the card that says whom it works for shows what it owns, where its own repository belongs and who answers it. **Change** changes them while it runs.",
          'Stopping or removing a team, or cancelling a task or a goal, first shows what another team waits for. While the leading team is stopped, its answers are yours to give. Removed, it leaves each of the others a team of its own.',
          'Removing a team leaves its copy where it is.',
        ],
      },
      {
        heading: 'A team the lead asks for',
        intro:
          'A lead that finds a part of the work too large for a role can ask you for a team to do it. Asking starts nothing.',
        steps: [
          'Its line under **Needs you** says **Team asked for**; press **Start or decline**.',
          'Read which part it would do, what it would own, and why.',
          'Press **Start this team…** to open **Start a team** with that filled in, or write why and press **Decline**.',
        ],
        points: [
          'The lead never asks for a folder, a computer, an account, a budget or a mode without permission prompts: you choose them as you start the team. It may have three requests open at a time.',
        ],
      },
      {
        heading: 'Pause a team',
        steps: [
          "On the team's page, press **Pause the team**.",
          'If roles are working, **Pause the team?** lists each one and what it is doing. Choose **Pause after each step**, or **Pause now** to cut their steps off.',
          'To go on, press **Continue** on the **Paused by …** banner.',
        ],
        points: [
          'Each session Mother Claude runs pauses at a safe moment, between two steps; the banner says which are still finishing theirs, and **Pause them now** cuts them off. Nothing of the team starts or is handed out meanwhile, and messages to its roles wait.',
          'A session started elsewhere, or a role on another computer, is told to stop after its step.',
          '**Continue** resumes the sessions the pause holds, each told what stopped, and what waited reaches them. **Stop the team** ends the pause too.',
        ],
      },
      {
        heading: 'Activity and cost',
        intro:
          "**Activity and cost**, on a team's page under **Routines**, shows what happened in the team and what each goal cost. Press **Show** to open it; each device keeps whether it is open.",
        points: [
          "**Cost by goal** lists each goal with its tasks completed out of those that ended, their estimated cost and how often it needed you (**Needed you**), then the work of no goal; a wide screen adds the tokens and the cost per completed task. A goal's reviews count to it. The dollars are estimates: they never stop anything.",
          '**What happened** lists, newest first, the board’s changes, the notes roles wrote on their tasks, the thread’s messages and what happened to the team itself: starts and stops, pauses, role changes, refused writes, the gate’s and the routines’ runs. Each says who: you (from the desktop or a device), a role, or Mother Claude.',
          'Choose **Everything**, **Tasks**, **Goals**, **Messages** or **The team**, and press **Show earlier** for more. A task or a goal is a tap away.',
        ],
      },
      {
        heading: 'Stop, resume or remove a team',
        steps: [
          'Press **Stop the team** and confirm. Every role session stops; their conversations are kept.',
          'Press **Resume** to run it again.',
          'To delete a stopped team, press **Remove** and confirm. Its board stays with the project.',
        ],
      },
      {
        heading: 'Templates',
        points: [
          'The **Templates** tab lists the built-in templates by what they are for (**Software**, **Products, apps & games**, **Marketing & media**, **Writing & content**, **Research & data**, **Business & operations**), then **Your templates**, each with its roles, their models and its flow: where a role’s finished work goes next. **Start…** opens **Start a team** on one.',
          '**View** opens a built-in template on **How it works**: a goal’s way through its team, step by step — who acts, which roles have the work, what sends it back. It plays by itself; **Pause**, the arrows and a step’s dot let you go through it at your pace. Under **Examples** are briefs to start from, each with what to have ready and what comes out: **Copy** takes the brief, **Start a team with it** opens **Start a team** with it.',
          '**New template** writes your own; built-in ones are fixed, so press **View** and then **Duplicate to edit** to change one.',
          'Your own templates have **Edit**, **Duplicate** and delete. **Edit** opens the template as a diagram (**Visual**): drag a role to move it, and drag from the dot on its right edge to another role to send its finished work there next, to **Review** to add a stage that role reviews, or to **Merge** to choose who merges. **Add role** and **Auto-arrange** are above it.',
          'To make one team of two templates, press **Add from a template…** beside **Add role**, choose the other template and tick its roles. They come with their instructions, files and models, the handoffs between them, and the folders, tools of other apps and routines they need; the sheet names what comes and what has no room. Your lead, reviews, checks and approvals stay. The other lead, if you tick it, joins as a worker.',
          'Select a role, an arrow, **Review** or **Merge** to change it in the panel beside the diagram (below it on a phone), which also does all a drag does. **JSON** shows the same template as text; **Check** puts each problem on its role or arrow and lists it, and **Save** keeps the template.',
          "With nothing selected, the panel's **Folders** names the folders besides the project (**Add a folder**); a role's **Works in** and **It also uses** choose its own. **What it is for** chooses the heading it is listed under.",
          "For an application of several teams, **Teams that work for it** (**Add a team**) names each one: its part of the work, the template it is started from, and what it owns or where its own repository belongs. Each is started from the team's page.",
          "A worker's **Kind** lets roles share tasks: the first free role of the kind takes each task written for it, and keeps it. With nothing selected, **Who approves a goal’s plan** and **Who gives a goal’s final verdict** say whether the team decides or asks you.",
          "**Merge** also says **Who runs the gate** (with a **Time limit (minutes)** when Mother Claude does), lists the **Checks** besides it and, under **Once a goal is approved**, whether the work stays on the team's branch, the lead merges it, or the lead opens a pull request (**Target branch**).",
          '**Review in stages**, on **Merge**, adds review stages: a **Review** node between the roles and **Merge**, whose panel lists the stages in order (**Add a stage**), each with who reviews it (**Reviewed by**), **What it looks at**, whether it is for **Only a goal’s final review**, **Tasks it reviews** and **Only when these files change**, and the **Rounds before a new session**.',
          '**Export** saves a template, built-in ones too, to a file: the desktop asks where, a browser downloads it.',
          "**Import…** reads such a file and shows it whole before anything is saved: each role's instructions, what it may change, how it runs, which roles start with the team, the gate, its checks and who runs them, and any problem. The computers and accounts in it are left out and listed. Press **Import**: it becomes one of your templates and opens to edit. Nothing starts until you start a team from it.",
          '**Earlier versions**, on a template of yours, lists the versions its saves replaced, the last 20; open one to read it whole, and **Bring back** saves it as the newest.',
          'A session can propose a template: describe the team you need to any session. What it drafts appears under **Proposed by your sessions**, with why; **Read it whole** shows it as **Import…** does, its computers and accounts left out, and **Save** makes it one of your templates. **Dismiss** removes it. Nothing starts until you start a team from it.',
        ],
        links: [{ label: 'Open Templates', path: '/teams/templates' }],
      },
    ],
  },
  {
    id: 'teams-apps',
    title: 'Build an app with one team or several',
    icon: 'monitor',
    group: 'teams',
    summary:
      'Which setup fits an app for Mac and Windows, one with large modules or a super app, each step by step.',
    intro:
      'Three built-in templates take an application from a brief to a checked and merged result: **Mac and Windows delivery**, **Several teams, one application** and **Module team**. Choose the setup that fits yours, then follow its steps.',
    keywords: [
      'mac',
      'macos',
      'windows',
      'both systems',
      'cross-platform',
      'module',
      'mini-app',
      'super app',
      'several teams',
      'monorepo',
      'installer',
      'tester',
      'contracts',
      'delivery',
      'end to end',
    ],
    sections: [
      {
        heading: 'Which setup fits',
        terms: [
          {
            term: 'One team, on a Mac and a Windows computer',
            text: 'The app must work on both systems, and one team can hold it: up to about three modules, or modules that share most of their code. Start **Mac and Windows delivery**.',
          },
          {
            term: 'A team for each module',
            text: 'One repository, with modules that each have features of their own to plan, build and test at the same time. **Several teams, one application** leads, and each module gets a **Module team**.',
          },
          {
            term: 'A team for each mini-app',
            text: 'A super app whose mini-apps have repositories of their own. The same two templates, each team in its own repository.',
          },
        ],
        tips: [
          'Not sure? Start with one team. Its lead can ask you for another when a part turns out too large.',
        ],
        notes: [
          "Every team adds a lead and a final review, so several teams cost more and reach your plan's limits sooner.",
        ],
      },
      {
        heading: 'One team, on Mac and Windows',
        intro:
          'Two developers and a tester work on the Mac, a developer and a tester on the Windows computer. Mother Claude checks every finished task on both. At the end a tester on each tries the whole, before you give your verdict.',
        steps: [
          'Put the project on both computers, with what it needs to build: Node.js for the examples.',
          'Pair the two in **Computers**. On the Windows computer, give the Mac the **Run** permission.',
          'On the Mac, open **Teams › Templates** and press **Start…** on **Mac and Windows delivery**.',
          'Choose the project. Write the brief or start from an example, and list what a user should see working on each system: the testers go through that list.',
          'Press **Start the team**. Read the commands, each beside the computer it runs on, and press **Run it and start the team**.',
          'Approve the plan when the lead asks.',
          "At the goal's final review, read what was checked and tried on each system, and give your verdict.",
        ],
        points: [
          "What fails on one system goes back to its role with that system's output.",
          'While the Windows computer is off, its checks and its roles wait. You may go on without its checks, and the goal then says so for good.',
          'To get installers back, press **Change the team**, open **Merge**, and on the two checks of the whole change name them under **Files to bring back**, such as `dist/*.dmg` and `dist/*.exe`.',
          'The checks run `npm install-test`, which installs what the project needs and then runs its tests. For a project without npm, change the command under **Change more for this team…** as you start it.',
        ],
        links: [
          { label: 'See Pair your computers', path: '/help/machines-pair' },
          {
            label: 'See Checks on your other computers',
            path: '/help/teams',
            fragment: 'checks-on-your-other-computers',
          },
        ],
      },
      {
        heading: 'A team for each module',
        steps: [
          'Start **Several teams, one application** on the project. For a new one, press **New project…** first.',
          'In the brief, say what the app does, its parts if you know them, and what done looks like. The first example shows one.',
          'Approve the plan. The lead has what the modules share written and merged first.',
          'When the lead asks for a team, press **Start or decline** on its line under **Needs you**. Read which files it would own, then press **Start this team…**.',
          'The sheet is filled in: a **Module team** in a copy of the project. Press **Start the team**. Do the same for each module.',
          "Follow them under **The application** on the leading team's page, and give your verdict on the whole at the end.",
        ],
        points: [
          'You approve the plan of the application. The leading lead approves the plans of the module teams, reviews what they hand over and merges it.',
          'To check the whole on Windows too, press **Change the team** on the leading team, open **Merge**, and add a check on **any Windows computer** that runs **On a goal’s whole change, before its final review**.',
          "All teams share this computer's places: three role sessions at a time, unless you raise **Your limit** in **Teams › Capacity › Settings**.",
        ],
        links: [
          {
            label: 'See Several teams, one application',
            path: '/help/teams',
            fragment: 'several-teams-one-application',
          },
          { label: 'See Capacity, routing and budgets', path: '/help/capacity' },
        ],
      },
      {
        heading: 'A team for each mini-app',
        steps: [
          'Have a repository for the shell, the app that opens the mini-apps, and one for each mini-app. **New project…** makes an empty one.',
          'Start **Several teams, one application** on the shell. The second example shows a brief.',
          'Approve the plan. The lead has the contract written first: what every mini-app offers, and how the shell opens it.',
          'When the lead asks for a team, press **Start or decline**, then **Start this team…**. Choose **In a folder I choose: a repository of its own**, then the folder of that mini-app.',
          'Under **Where it belongs in the whole application**, write its place in the shell, such as `apps/pay`.',
          'Press **Start the team**, and do the same for each mini-app.',
        ],
        points: [
          'To check the whole, Mother Claude puts the accepted version of every mini-app in its place, in a folder of its own. Your repositories stay as they are.',
          'Each mini-app is finished in its own repository, once the leading lead approved its work there.',
        ],
        links: [
          {
            label: 'See Check mini-apps with repositories of their own together',
            path: '/help/teams',
            fragment: 'check-mini-apps-with-repositories-of-their-own-together',
          },
        ],
      },
      {
        heading: 'What it takes',
        points: [
          "**Your part**: you start each team, confirm the commands each computer may run, approve the application's plan and give its final verdict. **Needs you** says when something else waits for you.",
          "**Room on the disk**: a copy of the project, and every role's worktree, installs its own dependencies. **Start a team** says how much a copy takes.",
          "**Cost**: **Activity and cost** on a team's page shows what each goal cost, and **The application** what all its teams did.",
          '**Publishing**: Mother Claude never signs, publishes or uploads anything of yours. The lead is told to ask you first.',
        ],
      },
    ],
  },
  {
    id: 'capacity',
    title: 'Capacity, routing and budgets',
    icon: 'gauge',
    group: 'teams',
    summary: 'Why a role session waits, your limits, budgets, model choice and costs.',
    intro:
      "**Capacity**, a tab of **Teams**, shows how many role sessions run and why others wait, with memory and each account's plan usage, in five sections: **Now**, **Budgets**, **Models**, **Costs** and **Settings**. Money figures are estimates.",
    keywords: [
      'limit',
      'budget',
      'cost',
      'costs',
      'routing',
      'model',
      'models',
      'haiku',
      'classifier',
      'report',
      'waiting',
    ],
    sections: [
      {
        heading: 'Why a role session waits',
        intro:
          '**Now** shows the role sessions that run and the ones that wait, each with its reasons in plain words. A role waits when:',
        points: [
          "Your limit of role sessions is reached (the lead does not count), or the project's.",
          'Not enough memory is free.',
          "The account's 5-hour window is nearly used up: only the lead starts at 85 %, nothing at 95 %.",
          'Claude refused a request on a rate limit: starts wait until the reset.',
          "The project's daily budget is spent.",
          'Another team goes first: teams share the places here, and the one that runs the fewest role sessions starts next.',
        ],
        tips: [
          'A role session with nothing to do gives its place to a team that waits, and a lead that waits for others rests until its next move. Both keep their conversation.',
          'A role waiting longer than 10 minutes sends a push notification.',
          "The rate limits Claude reported, and how much of each account's plan is left, are also on **Accounts › Usage**.",
        ],
        links: [
          { label: 'Open Capacity', path: '/teams/capacity' },
          { label: 'Open Usage', path: '/accounts/usage' },
        ],
      },
      {
        heading: 'Set your limits',
        steps: [
          'Open **Teams › Capacity › Settings** and press **Edit**.',
          "Set **Your limit** and **A project's limit** (1 to 16).",
          "For one folder, press **Add a project** under **A project's own limit**.",
          'Press **Save**.',
        ],
        points: [
          'The defaults are 3 role sessions in all and 4 per project, with 2 GB of memory kept free. The memory and plan-usage thresholds are there too.',
          'Under **What still needs you**, **Remind me once** says when something a team waits for from you is pushed once more: **After an hour** unless you change it, or **Never**. It is saved at once.',
        ],
      },
      {
        heading: 'Budgets',
        steps: [
          'Open **Teams › Capacity › Budgets** and press **Edit budgets**.',
          'Set **Every project, per day (USD)**, **A role session (USD)** and **A task (USD)**. An empty field means no budget.',
          'Set **Alert at (%)** and how to be alerted.',
          'Press **Save budgets**.',
        ],
        points: [
          "When a project's daily budget is spent, no new workers start there until tomorrow (the lead still can). From the alert level, Opus work there runs on Sonnet.",
          'A role session budget is enforced only on accounts that pay per token; on a plan it is shown, not applied.',
        ],
      },
      {
        heading: 'How a model is chosen',
        where: 'desktop',
        intro:
          'Each task class has a model and effort: planning, architecture and review on Opus, implementing, testing and fixing on Sonnet, search and summaries on Haiku. A task that keeps failing its checks moves up a step.',
        steps: [
          'Open **Teams › Capacity › Models** and press **Edit the policy**.',
          'Change **Task classes**, **Escalation ladder**, **Budget gate** or **Fallback models**.',
          'Press **Save the policy**.',
        ],
        points: [
          'What you choose for a role comes first, as you start a team or change it. This policy chooses the rest, and the model and effort a template names are used only for a class it says nothing about.',
          'Each model is picked from the ones Claude Code lists. **Always the newest** follows new releases; a model chosen by its id stays that one.',
          '**Reset to defaults** puts the policy back.',
          'A phone shows the policy; it is edited in the desktop app.',
        ],
      },
      {
        heading: 'The task classifier',
        where: 'desktop',
        points: [
          'Under **Task classifier**, **Classify with Claude Haiku (spends tokens)** sorts tasks with a model instead of by keywords. It is off by default and needs an Anthropic API key.',
          '**How accounts pay** says whether each account is on a plan or pays per token.',
        ],
      },
      {
        id: 'reports',
        heading: 'Costs',
        points: [
          '**Costs** shows what tasks cost and how they ended, for **7 days**, **30 days** or **90 days**. **CSV** and **Every task** download them.',
          'On a plan, the cost is what the API would have charged.',
          '**Accepted at first review** says how much of the reviewed work passed its first review, and the **First review** column says it for each class, model and effort.',
        ],
      },
      {
        heading: 'On a phone',
        points: [
          'A phone sees everything here and can change limits and budgets.',
          'The routing policy, how accounts pay and the classifier are changed in the desktop app.',
        ],
      },
    ],
  },

  // ───────────── Claude Code tools and the HTTP API (Settings and connections)
  {
    id: 'claude-code-tools',
    title: 'Claude Code tools',
    icon: 'zap',
    group: 'settings',
    summary: "Mother Claude's own tools for your sessions: the browser, the task board and more.",
    intro:
      'Mother Claude gives every Claude Code session on your computer its own tools: the browser, public web pages without it (`page_read`), the team task board, teams, your other computers (`machine_run` and the rest), your other sessions (`session_ask` and the rest), and Mother Claude itself. Sessions see them as `mcp__plugin_mother-claude_mc__<tool>`.',
    keywords: ['mcp', 'tools', 'server', 'services', 'plugin', 'reload-plugins'],
    sections: [
      {
        heading: 'Turn them on or off',
        where: 'desktop',
        steps: [
          'Open **Settings** and, under **Claude Code**, choose **Claude Code tools**.',
          "Under **Claude Code tools (MCP)**, switch **Give sessions Mother Claude's tools**.",
        ],
        points: [
          'They are on by default. Sessions started from then on get them; running ones after `/reload-plugins` or a restart.',
          'Off: sessions get no tools, and calls from running ones are refused.',
        ],
        links: [{ label: 'Open Claude Code tools', path: '/settings/tools' }],
      },
      {
        heading: 'Which sessions have them',
        points: [
          'Sessions Mother Claude starts get them by themselves.',
          'Terminal, VS Code and JetBrains sessions get them through the Mother Claude plugin: install it under **Sessions started elsewhere**.',
          'Conversations started through the HTTP API do not get them yet.',
          'The page shows how many **Tools** there are, **Sessions connected (last 15 min)**, whether **Sessions Mother Claude starts** get the tools, the plugin, and **Last calls**.',
          'When the plugin is not installed, or is older than this app, a line says so, with a link to **Sessions started elsewhere**.',
        ],
        links: [{ label: 'Open Sessions started elsewhere', path: '/elsewhere' }],
      },
      {
        heading: 'Approvals',
        points: [
          'In the default permission mode Claude Code asks before using one of these tools. A session Mother Claude runs asks with a card; a session started elsewhere asks in its own window.',
          'Anything dangerous a tool would do becomes an approval card first.',
        ],
      },
      {
        id: 'the-services-page',
        heading: 'What Claude Code runs besides its sessions',
        intro:
          'Besides its sessions, Claude Code runs a background service, MCP servers and background jobs. **Computers › This Mac › Details** (**This PC** on Windows) shows them, and the link at the bottom of **Settings › Claude Code tools** leads there.',
        terms: [
          {
            term: 'Claude Code’s background service',
            text: 'Its daemon: reachable or not, and its status.',
          },
          { term: 'MCP servers', text: 'The MCP servers configured for Claude Code, by name.' },
          { term: 'Background jobs', text: 'Jobs started with `claude --bg`.' },
        ],
        points: ['**Check again** reads it all again.'],
      },
    ],
  },
  {
    id: 'skills',
    title: 'Skills',
    icon: 'book',
    group: 'settings',
    summary:
      'Teach Claude to do something your way: in one session, in a project or in every session.',
    intro:
      'A skill is a short instruction Claude reads when it fits, or when you call it by its name: how you write release notes, how a PDF form is filled in. **Skills** shows the ones on this computer and adds new ones: to one session to try them, to a project, or everywhere.',
    keywords: [
      'skill',
      'skills',
      'SKILL.md',
      'add a skill',
      'global skill',
      'session skill',
      'project skill',
      'promote',
      'npx skills add',
      'reload-skills',
    ],
    sections: [
      {
        heading: 'Add a skill',
        steps: [
          'Open **Skills** (in the sidebar on the desktop app, under **More** on a phone) and press **Add a skill**. For one session, open that session and press **Add a skill…** on its **Info** tab.',
          'Say where it comes from: **Folder or file** (a folder with a `SKILL.md` in it, a `.zip` or a `.skill` file), **GitHub** (the address of a public repository or of a folder in one), or **Write it**.',
          'Look at it. Mother Claude shows the whole text and every file, and says when a skill runs commands by itself, uses tools without asking you, or brings programs.',
          'Choose where it should work and press **Add it**.',
        ],
        points: [
          'A repository or a folder with several skills offers each of them.',
          'A skill tells Claude what to do and can bring programs: add only skills you trust. Adding and changing skills works on the computer itself, or from a device allowed to take dangerous actions.',
        ],
        links: [{ label: 'Open Skills', path: '/skills' }],
      },
      {
        heading: 'Where a skill works',
        points: [
          '**Only this session**: the session keeps it when you continue it, restart it, switch its account or fork it here. You call it with `/session:` and its name. While the session works, it gets its first skill once it has finished.',
          '**This project**: every session in the project’s folder. It is saved in the project, in `.claude/skills`, so whoever works on the project gets it too once you commit it.',
          '**Everywhere**: every session on this computer, also the ones in a terminal or an editor. With several Claude accounts, each account keeps its own skills.',
          'A session that runs in a terminal or an editor can’t get a skill for itself alone. Add it to its project, or continue the session here first.',
        ],
      },
      {
        heading: 'From one session to everywhere, and back',
        steps: [
          'Open the skill, on the session’s **Info** tab or on **Skills**.',
          'Press **Use it elsewhere…** and choose the project or everywhere.',
          'Press **Move it there**. Tick **Keep it where it is too** to copy it instead.',
        ],
        points: [
          'The same way back takes a skill from everywhere to one project or one session.',
          '**Copy to another computer…** puts it on a paired computer, for every session there. That computer must allow dangerous actions from this one.',
        ],
      },
      {
        heading: 'Change, remove and undo',
        points: [
          '**Edit** changes the text of a skill, **Remove…** takes it away.',
          'Each change can be undone for a week, under **Recent changes** on **Skills**. Undoing never writes over something you changed since.',
          'A skill marked **Link** lives in another folder: change it there. Here you can copy it or remove the link.',
          'Skills from claude.ai are added and removed on claude.ai; skills of a plugin come and go with the plugin.',
        ],
      },
      {
        heading: 'A session doesn’t use a new skill',
        points: [
          'The sessions Mother Claude runs read their skills again after each change. In a terminal, Claude Code notices by itself; if it doesn’t, type `/reload-skills` there.',
          'Claude decides by the skill’s description when it fits. Say there what the skill is for and when to use it, or call it by its name.',
        ],
      },
    ],
  },
  {
    id: 'plugins',
    title: 'Plugins',
    icon: 'puzzle',
    group: 'settings',
    summary:
      'Add plugins, connectors and desktop extensions to Claude Code, for every session or one project, and reload them without restarting.',
    intro:
      'A **plugin** adds skills, slash commands, agents, hooks or MCP servers to Claude Code. A **connector** is a service on the internet, such as Notion or Slack. A **desktop extension** is a program made for the Claude app, such as Blender’s. **Plugins** finds all three in one search and adds or removes them, through Claude Code itself; plugins and extensions can also be turned off and updated.',
    keywords: [
      'plugins',
      'marketplace',
      'install plugin',
      'uninstall plugin',
      'reload plugins',
      'reload-plugins',
      'connector',
      'connectors',
      'desktop extension',
      'mcpb',
      'dxt',
      'claude directory',
      'blender',
      'notion',
      'mcp reconnect',
      'mcp failed',
      'figma',
    ],
    sections: [
      {
        heading: 'Install a plugin',
        where: 'desktop',
        steps: [
          'Open **Plugins** in the sidebar.',
          'Under **Find a plugin**, search by name or by what it does.',
          'Press **Install…** and choose where it should be on: **Everywhere**, **One project, for everyone** or **One project, only you**, and the project.',
          'Press **Install**.',
        ],
        points: [
          '**Everywhere** is every session you start. **One project, for everyone** is saved in the project’s `.claude/settings.json`, so whoever works on it gets it too; **One project, only you** in its `.claude/settings.local.json`.',
          'Some marketplaces install a plugin by running a command. Mother Claude shows that command first and runs it only when you press **Run it and install**.',
          'A plugin can run commands on your computer (its hooks and MCP servers): install plugins only from marketplaces you trust.',
        ],
        links: [{ label: 'Open Plugins', path: '/plugins' }],
      },
      {
        heading: 'Add a connector',
        where: 'desktop',
        intro:
          'A connector lets Claude Code use a service on the internet with your account there.',
        steps: [
          'Under **Find a plugin**, search for the service. **Connectors** shows only those.',
          'Press **Add…**. Some services ask which address is yours, or for an OAuth client; the window links to where you find it.',
          'Choose where it should be on and press **Add it**.',
          'Press **Sign in**. The service’s page opens in your browser; sign in there and come back.',
        ],
        points: [
          'What Claude sends a connector leaves this computer: add only services you trust.',
          'Under **Installed**, **Check** asks whether a connector answers, **Sign in…** signs in again and **Remove…** takes it away, its sign-in too.',
          'A few are only for the Claude apps. **Open it on claude.ai** and connect it there: Claude Code uses the connectors of your Claude account by itself.',
        ],
      },
      {
        heading: 'Add a desktop extension',
        where: 'desktop',
        intro:
          'Desktop extensions are made for the Claude app, which alone gets their files from Anthropic. Mother Claude lets Claude Code use them too, once it has the files.',
        steps: [
          'Under **Find a plugin**, search for it (**Desktop extensions** shows only those) and press **Add…**.',
          'Choose where its files come from: **Through the Claude app** (install it there; the window then finds it), **From its developers, on GitHub**, or **From a file** that ends in `.mcpb`.',
          'Read what it runs, what it needs and which tools it has, and fill in its settings.',
          'Choose where it should be on and press **Add it**.',
        ],
        points: [
          'An extension is a program that can do on your computer what you can do. Add only ones whose developers you trust.',
          'When it needs a program this computer does not have, such as Node.js or uv, the window says so and links to it. Install it, then press **Check again**.',
          'Some also need something in the other app: Blender’s, for example, needs its add-on in Blender. The description says so.',
          'Keys and passwords are kept by Claude Code. **Settings…** under **Installed** changes them; an empty field keeps what is saved. To delete one, remove the extension and add it again.',
          '**Update…** shows when Anthropic’s directory has a newer version.',
        ],
      },
      {
        heading: 'Change or remove one',
        where: 'desktop',
        points: [
          '**Installed** lists each plugin with where it is on, its version and the MCP servers it brings. **Show a project** adds that project’s own plugins.',
          '**Turn off** keeps it installed but unused; **Update** gets its latest version; **Remove…** uninstalls it.',
          'Plugins from claude.ai or set by your organization are changed where they come from.',
          "Mother Claude's own plugin is turned on and off in **Sessions started elsewhere**.",
        ],
      },
      {
        heading: 'Marketplaces',
        where: 'desktop',
        points: [
          'A marketplace is where plugins come from. Add one under **Marketplaces** with a GitHub repository (`owner/repo`), a git address (`https://…`) or the full path of a folder on this computer.',
          'Its plugins then show under **Find a plugin**. **Remove…** takes a marketplace away.',
        ],
      },
      {
        heading: 'Load a change in running sessions',
        points: [
          'Claude Code loads plugins when a session starts. After a change, **Reload in running sessions** makes the sessions Mother Claude runs read them again; a session that works is left until it finishes.',
          'A session started elsewhere loads them when you type `/reload-plugins` in it.',
          'When a reload would change a session’s tools, its next message re-reads the whole conversation, which costs more: Mother Claude leaves such a session as it is until you press **Reload them anyway**.',
          'A connector you removed stays in a running session until that session starts again.',
        ],
      },
      {
        heading: 'An MCP server that failed',
        intro:
          'An MCP server that talks to another app, such as a Figma plugin, fails when that app was not running yet as the session started.',
        steps: [
          'Start the other app (for example, open the plugin in Figma).',
          'Open the session and its **Info** tab.',
          'Under **MCP servers**, press **Reconnect** beside the server.',
        ],
        points: [
          'It connects without restarting the session. **Turn off** and **Turn on** switch a server for this session only.',
          '**Reload plugins** on the same tab reads its plugins again, and **Add a plugin folder to this session…** loads a plugin of yours for this session alone.',
          'In a session started elsewhere, type `/mcp` in it to reconnect a server.',
        ],
      },
    ],
  },
  {
    id: 'api',
    title: 'The HTTP API',
    icon: 'code',
    group: 'settings',
    summary: 'Drive Claude on this computer from scripts and tools, over HTTP.',
    intro:
      'Mother Claude can run a local HTTP API that drives Claude on this computer with your account: conversations, turns, live events and tool approvals. A conversation started through it is a normal session in the dashboard, and its approvals appear as cards.',
    keywords: ['bridge', 'http', 'rest', 'curl', 'script', 'token', 'swagger', 'port', 'server'],
    sections: [
      {
        heading: 'Start the API',
        steps: [
          'Open **HTTP API**.',
          'Under **Defaults**, fill in the **Working directory** (empty means your home folder).',
          'Pick **Model**, **Effort**, **Thinking** and **Permissions**, or leave them on **Default** to use your own Claude settings.',
          'Under **Conversation**, choose which conversation **Messages join**.',
          'Press **Start the API**.',
        ],
        points: [
          'Nothing listens until you start the API, unless you tick **Start when Mother Claude opens**.',
          'What you pick here are only defaults: every request can override them.',
          'To apply a change later, press **Restart with these settings**. **Switch conversation** changes only the conversation.',
          '**Stop** closes the port; conversations already running carry on.',
        ],
        links: [{ label: 'Open HTTP API', path: '/http-api' }],
      },
      {
        heading: 'Try it',
        points: [
          'While the API runs, **API reference** opens its interactive reference and **Console** opens a page where you can chat, watch the stream and approve tool calls.',
          'The screen shows a ready-made `curl` command for your settings.',
          'These links work on the computer itself.',
        ],
      },
      {
        heading: 'Tokens',
        points: [
          'Programs on this computer need no token.',
          'A request that comes through a tunnel needs a token, and while a tunnel points at the API port every request does.',
          'A server with a key needs that key on every request, from this computer too.',
          'The **Authentication** line on **HTTP API** says what is needed right now.',
        ],
      },
      {
        heading: 'Open to tunnels',
        where: 'desktop',
        points: [
          'Under **Access**, **Open to tunnels** accepts calls without a token from anyone who can reach the port, through a tunnel too. Restart the API to apply it.',
          "Anyone with the tunnel's address can then start conversations and approve ordinary tool calls. Leave it off unless you need it; it is off again after every restart of the app.",
        ],
      },
      {
        heading: 'Several API servers',
        intro:
          'Each API server has its own port, reach, key, account and defaults: one for this computer only, say, one for your local network and one for anywhere, through ngrok.',
        steps: [
          'Press **Add API server** at the top of **HTTP API**.',
          'Fill in a **Name** and, with several accounts, pick the **Account**.',
          'Leave **Port** empty to take the next free one.',
          'Press **Add API server**.',
          'Under **Access**, choose where it is **Reachable from** and, for anything beyond this computer, give it an **API key**.',
          'Check its other defaults, then start it, or press **Save without starting**.',
        ],
        points: [
          'A new server is reachable from this computer only until you change it.',
          "The list shows each server's port, where it is reachable from and whether it has a key, and says who can use one without its key.",
          "**Only this account** makes a server run as one account: other accounts' conversations do not exist through it.",
          '**Manage** renames a server, changes its port or removes it. Removing stops it; its conversations are kept.',
        ],
      },
    ],
  },
  {
    id: 'claude-api',
    title: 'The Claude API',
    icon: 'code',
    group: 'settings',
    summary:
      'Use Postman, the Anthropic SDKs or any client of the Claude API with Mother Claude: change only the base URL.',
    intro:
      "Every HTTP API server also speaks the Claude API — `POST /v1/messages`, `count_tokens` and `models` — with the same requests, answers, streams and errors as Anthropic's. Claude Code on this computer answers, signed in as the server's account: no Anthropic API key is needed, and a key a client sends is never used.",
    keywords: [
      'claude api',
      'anthropic',
      'messages',
      'v1/messages',
      'postman',
      'sdk',
      'base url',
      'x-api-key',
      'anthropic-version',
      'conversation',
      'client',
      'key',
    ],
    sections: [
      {
        heading: 'Connect a client',
        steps: [
          'Start the API on **HTTP API**.',
          'In your client, set the base URL to the one under **Claude API** (for example `http://127.0.0.1:5612`). Keep everything else.',
          'Send requests as the Claude API documentation shows: `POST /v1/messages` with `model`, `max_tokens` and `messages`.',
        ],
        points: [
          'A server of yours that calls the Claude API can call Mother Claude instead: change its base URL; its own clients change nothing.',
          'Postman: the base URL goes in front of `/v1/messages`; the `anthropic-version` and `x-api-key` headers may stay.',
          'The Anthropic SDKs: give them the base URL (`base_url` in Python, `baseURL` in TypeScript) and any API key — or, when the server has a key, that key.',
          'Streaming (`"stream": true`), your own tools, images, PDFs, thinking and `output_config` work as in the API.',
        ],
        links: [{ label: 'Open HTTP API', path: '/http-api' }],
      },
      {
        heading: 'Conversations',
        points: [
          'A request that sends back the history of an earlier exchange goes on in that conversation, in the same Claude Code session — as clients do when they send the whole history each time.',
          "To name a conversation, send the `x-conversation-id` header (every answer carries it) or `conversation_id` in the body — or `latest`, to keep one conversation going in the client's folder: the one `latest` used last with the same settings, or a new one (a request without the header is a one-off that `latest` leaves be). Then a request may carry only its next message: the conversation keeps the rest.",
          "A history that differs from the conversation's starts a branch of its own; the same history with another system prompt or other tools starts a new conversation from it.",
          'Each conversation is a Claude Code session: it shows on the dashboard, keeps its transcript and goes on after Mother Claude restarts.',
        ],
      },
      {
        heading: 'Access and keys',
        steps: [
          'Under **Access**, choose **Reachable from**: **This computer**, **Local network**, or **Anywhere** — every address of this computer, public ones too, and tunnels such as ngrok.',
          'Choose the **Port** (for another server, under **Manage**).',
          'Type an **API key**, or press **Generate** — or leave it blank for no authentication.',
          'Press **Start the API**, or **Restart with these settings**.',
        ],
        points: [
          "With a key, every request carries it as `x-api-key` or `Authorization: Bearer` — what the Claude API's SDKs send — from this computer too. It is kept in the Keychain (Credential Manager on Windows); the page shows only its last characters.",
          'Without a key, callers from beyond this computer get the Claude API only; the rest of the HTTP API needs the key.',
          "Through ngrok: with the server reachable from **Anywhere**, run `ngrok http 5678` (your port) and give clients the tunnel's `https://` address.",
          'At a public address the server speaks plain HTTP: give it a key, and prefer a tunnel for HTTPS.',
          'Only the desktop app can open a server beyond this computer, or take the key off one that is.',
        ],
      },
      {
        heading: 'Keep clients apart',
        points: [
          "**Tell clients apart by** gives each client a folder of its own: by IP address, API key, `metadata.user_id` or an `X-Client-Id` header. With the header, the application chooses its folders: `X-Client-Id: my-app/<device>/<YYYY-MM-DD>` keeps each device's days apart inside `my-app`.",
          "**Clients' folder** says where those folders go (for example `D:\\claude-api`); empty keeps them in Mother Claude's data folder. A new folder is chosen on the desktop app.",
          'A client sees and continues only its own conversations.',
        ],
      },
      {
        heading: 'Manage clients and conversations',
        steps: [
          'On **HTTP API**, open a client under **Clients and conversations**.',
          'Read a conversation with **Messages**, or open its session.',
          "Pick conversations and press **Delete picked**, or press **Delete all of this client's data…**.",
        ],
        points: [
          'With **Their Claude Code transcripts too**, the transcripts go as well. They are kept seven days, so **Data** can undo it. This needs the desktop app.',
          'A client forgets one of its own with `DELETE /v1/conversations/{id}`; its transcript stays until it is deleted here.',
          'To have it go for good instead, its messages and its pictures, tick **Delete a conversation for good when its app deletes it** under **Claude API** and start the server again. Nothing is kept to undo it, but a backup you made before still has it. Only the desktop app can turn this on.',
        ],
      },
      {
        heading: 'Start when Mother Claude opens',
        points: [
          'Tick **Start when Mother Claude opens** to start the server at every launch, with the settings of its last start. Only the desktop app can turn it on.',
          'A server started this way is never open to tunnels.',
        ],
      },
      {
        heading: 'What differs from the Anthropic API',
        points: [
          'Claude Code adds several hundred tokens of its own to the input; `usage` counts them. Answers count against your Claude plan, like any session.',
          '`temperature`, `top_p`, `top_k` and service tiers are accepted but cannot be applied: the `x-mother-claude-ignored` header names them.',
          '`stop_sequences` cut the answer here, and `tool_choice` asks the model rather than forcing it.',
          'Server tools (web search, code execution), a last assistant message (prefill), `container`, `mcp_servers` and Files API ids are refused with a 400 that says so. Set **Answered by** to **The Anthropic API** (it needs an API key) to send requests to Anthropic itself.',
          '`count_tokens` is an estimate (`x-mother-claude-estimate: true`).',
        ],
      },
    ],
  },

  // ─────────────────────────────────────────────────── Troubleshooting
  {
    id: 'troubleshooting',
    title: 'Troubleshooting',
    icon: 'question',
    group: 'troubleshooting',
    summary: 'What the messages mean, and what to do about them.',
    intro: 'Find the message or symptom you see, then the fix.',
    keywords: ['error', 'problem', 'not working', 'fix', 'help'],
    sections: [
      {
        heading: 'Connection',
        terms: [
          { term: 'Live', text: 'Connected: updates arrive as they happen.' },
          {
            term: 'Limited',
            text: "Live updates can't connect, so the app refreshes every few seconds. Usually the phone doesn't trust your computer's certificate yet: trust it, or use your tunnel address.",
          },
          {
            term: "Can't reach Mac",
            text: "Your computer is asleep or offline, the tunnel stopped, or a quick tunnel's address changed. Keep the computer awake while you are away.",
          },
          {
            term: 'This device is no longer paired.',
            text: 'It was revoked in the desktop app, unused for too long, or its storage was cleared. Pair it again.',
          },
          {
            term: "The tunnel's browser warning page is in the way",
            text: "ngrok's free plan shows a warning page. Open the address once in the phone's browser, accept it and reload.",
          },
        ],
      },
      {
        heading: 'Pairing',
        terms: [
          {
            term: 'This code is for your home network and cannot be used through a tunnel or proxy.',
            text: 'You used a **Same Wi-Fi** code over mobile data, a tunnel or Tailscale. Create an **Internet** code.',
          },
          {
            term: 'This code was already used by another device.',
            text: 'Deny the request and create a new code.',
          },
          {
            term: 'Those digits do not match the ones on the phone.',
            text: 'Type the 4 digits the phone shows. After three wrong tries, start again on the phone.',
          },
          {
            term: 'No public URL yet',
            text: 'No tunnel was found. Start one of the commands under **Start a tunnel** on **Phone & devices**, or type its address under **Or enter it yourself**.',
          },
          {
            term: 'Mother Claude is not listening on your local network.',
            text: 'Your computer has no private network address (or the app was started for this computer only). Use a tunnel, or **Also listen on Tailscale**.',
          },
        ],
      },
      {
        heading: 'Messages and sessions',
        terms: [
          {
            term: 'A message waits "after its current step"',
            text: 'Claude reads it when its current step ends, in the same turn. **Send now** makes it read it at once.',
          },
          {
            term: 'A message stays "queued"',
            text: "The session (one started elsewhere) hasn't reached a tool call or the end of its turn, or nothing can wake it. Take it back from the queue if you change your mind. Unread after 30 minutes, it is dropped with a notice.",
          },
          {
            term: 'Started before the Mother Claude plugin was installed',
            text: 'Type `/reload-plugins` in that session, or restart it.',
          },
          {
            term: '`session_waiting` (tmux)',
            text: 'The session shows a dialog. Answer it first, or open the terminal view.',
          },
          {
            term: '`session_not_foreground` (tmux)',
            text: 'Claude is not the program in front in that pane. Bring Claude Code back to the front in its terminal.',
          },
          {
            term: '`session_ended`',
            text: 'The session ended. Continue it here instead.',
          },
          {
            term: '`untrusted_cwd`',
            text: 'Claude Code was never opened in that folder on your computer. Open it there once, or start the session from the desktop app.',
          },
          {
            term: '`dangerous_blocked`',
            text: 'That action needs the desktop app, or a device allowed dangerous actions on the network it uses now.',
          },
        ],
      },
      {
        heading: 'Notifications',
        points: [
          '"Blocked in the browser\'s site settings": allow notifications for the site.',
          'On iPhone: add Mother Claude to the Home Screen and enable push from there.',
          "On your home network: trust your computer's certificate first.",
          '**Send a test** under **Settings › Notifications** checks the whole path.',
        ],
      },
      {
        id: 'foreign-session-control',
        heading: 'Sessions started elsewhere',
        terms: [
          {
            term: 'Turn on Sessions started elsewhere on the … to approve and message this session from here.',
            text: "The session's account has no Mother Claude plugin yet. In the desktop app, press **Install** on its row in **Sessions started elsewhere**, then type `/reload-plugins` in the session.",
          },
          {
            term: '"Install" is greyed out',
            text: "The `claude` command wasn't found. Install Claude Code, or start the app from a shell where `claude` works.",
          },
          {
            term: 'No Mother Claude tools in a terminal session',
            text: "Install the Mother Claude plugin for that session's account (**Install** on its row in **Sessions started elsewhere**), then type `/reload-plugins`.",
          },
        ],
      },
      {
        heading: 'Accounts and sign-in',
        terms: [
          {
            term: 'The browser stops on a page that shows a code',
            text: 'That is expected: paste the code into **Code from the browser** and press **Send the code**.',
          },
          {
            term: "Claude Code didn't take that code",
            text: 'Paste the whole code. A code works once; for a new one, sign in again.',
          },
          {
            term: 'Signed in to the wrong Claude account',
            text: 'Sign in again in a private Chrome window, then press **Keep** on the warning when it is right.',
          },
          {
            term: 'A terminal session of a token account shows the Default',
            text: "Install the Mother Claude plugin on the Default's row (the first) in **Sessions started elsewhere**: a token account's sessions use the Default's plugin. The session's account shows after its first tool call.",
          },
          {
            term: "Can't remove an account",
            text: 'Sessions Mother Claude started or the API still use it. Stop them, or start the API with another account: **Open HTTP API** takes you there.',
          },
        ],
      },
      {
        id: 'backup-and-sync',
        heading: 'Backups',
        terms: [
          {
            term: 'Lost passphrase',
            text: "There is no recovery: backups made with it can't be read by anyone.",
          },
          {
            term: 'A passphrase change did not finish',
            text: 'Press **Set the passphrase again…** and set it (the same one or a new one).',
          },
          {
            term: 'A pull or restore from iCloud waits or fails',
            text: 'Right-click the backup folder and choose **Keep Downloaded**.',
          },
          {
            term: "A session from the other computer isn't in the right project",
            text: 'Add a folder pair, then pull again.',
          },
          {
            term: 'Both computers changed the same session',
            text: 'Both copies are kept. Use **Force backup…** or the force option in **Pull…** to choose which one wins.',
          },
        ],
      },
      {
        heading: 'Browser extension',
        terms: [
          {
            term: 'Mother Claude is not reachable',
            text: "Check that the app runs. On the extension's options page, **Address** should be `127.0.0.1` and **Port** `6725`; press **Save and reconnect**.",
          },
          {
            term: 'The code is not right, or has expired',
            text: 'Show a new code and type all 8 characters.',
          },
          { term: 'The user pressed Stop', text: 'Press **Resume**, or wait a minute.' },
          { term: 'Nobody approved …', text: 'Answer sooner, or add a standing grant.' },
          {
            term: 'Another connection took over',
            text: "Press **Reconnect now** on the extension's options page.",
          },
        ],
      },
      {
        heading: 'HTTP API and tools',
        terms: [
          {
            term: '`bridge_not_started`',
            text: 'Open **HTTP API** and press **Start the API**.',
          },
          {
            term: 'Not logged in · Please run /login',
            text: 'Sign Claude Code in again with `claude auth login` in a terminal.',
          },
          {
            term: 'Turns hang with no events',
            text: 'Claude waits for an approval: answer its card.',
          },
          {
            term: '`ECONNREFUSED` for the Mother Claude tools',
            text: 'Mother Claude was not running when the session started. Start the app, then reconnect in `/mcp` or restart the session.',
          },
          {
            term: '`mcp_disabled`',
            text: "Turn **Give sessions Mother Claude's tools** back on in **Settings › Claude Code tools**.",
          },
        ],
      },
    ],
  },
  {
    id: 'machines-troubleshooting',
    title: 'Troubleshooting your computers',
    icon: 'question',
    group: 'troubleshooting',
    summary: "When two computers don't find each other, refuse an action, or a move stops.",
    intro: 'Find the message or symptom you see, then the fix.',
    keywords: [
      'machines',
      'computers',
      'pairing',
      'nearby',
      'relay',
      'offline',
      'permission',
      'move',
      'trust',
      'account',
    ],
    sections: [
      {
        heading: 'Setup',
        terms: [
          {
            term: 'Turn on Computers is greyed out',
            text: 'A required check is left; the line above the button says how many. Fix them in the steps **This Mac** (or **This PC**) and **Every computer**.',
          },
          {
            term: 'Allow through the firewall changed nothing',
            text: "Windows asks for an administrator's OK first. When it was declined, the firewall was not changed: press it again.",
          },
          {
            term: 'Only its sessions wait for it: the rest works without it.',
            text: 'That account is not signed in on that computer. Its sessions wait for it there; everything else works.',
          },
        ],
      },
      {
        heading: 'Pairing',
        terms: [
          {
            term: 'The other computer is not in Nearby',
            text: 'Nearby only shows which computer shows a code: you always type the code, and it works across networks too. On a Mac, check Local Network access for Mother Claude.',
          },
          {
            term: 'No computer showing this code was found.',
            text: 'Check the code, and that both computers have the internet or share a network. A code lasts five minutes.',
          },
          {
            term: "That code doesn't match.",
            text: 'Check it on the other computer, or make a new one there.',
          },
          {
            term: 'This code was used by two computers, so neither can pair.',
            text: 'Make a new code.',
          },
          {
            term: "That's not the number on …",
            text: 'Nothing was paired. Start again, and type the six digits the other computer shows.',
          },
          {
            term: 'The pairing was not confirmed in time.',
            text: 'Confirm on both computers within ten minutes of making the code. Start again.',
          },
        ],
      },
      {
        heading: 'Connection',
        terms: [
          {
            term: 'Through the relay (slower), at home',
            text: 'On a Mac: Local Network access. On Windows: the network type and the firewall. The **This Mac** (or **This PC**) card on **Computers** says which.',
          },
          {
            term: '… uses another relay setting',
            text: 'Two computers on different relays may never meet. Press **Use it here too** in the **Inbox** of one of them, or **Use this setting everywhere** on the other.',
          },
          {
            term: 'A computer is offline',
            text: 'It is asleep, switched off, or Mother Claude is not running there. Its sessions stay listed, greyed, until it is back.',
          },
          {
            term: 'Older than this computer’s',
            text: "That computer's Mother Claude is older: its sessions show, but nothing moves to or from it until you update it.",
          },
          {
            term: 'Computers is off on …',
            text: 'Turn it on in **Computers** on that computer (or on this one, when it names this computer). While it is off, the others can only pair and run the setup with it.',
          },
        ],
      },
      {
        heading: 'Permissions',
        terms: [
          {
            term: '… lets this computer watch its sessions, not drive them.',
            text: 'Its **Drive** permission for this computer is off: change it in **Computers** on that computer.',
          },
          {
            term: "… doesn't let this computer take dangerous actions there.",
            text: 'Its **Dangerous** permission for this computer is off: change it on that computer. A phone also needs its own dangerous permission on the computer it is paired with.',
          },
          {
            term: "… doesn't let this computer move its sessions.",
            text: 'Its **Move** permission for this computer is off on the network you use now: change it on that computer.',
          },
          {
            term: '… refused this computer',
            text: 'Check on that computer that the two are still paired. If it revoked this one, pair them again.',
          },
        ],
      },
      {
        heading: 'Moving a session',
        terms: [
          {
            term: '… has no account named …',
            text: "Add the account there with the same name (**Accounts**) and sign it in. A session of the Default account goes on under that computer's Default.",
          },
          {
            term: "… isn't signed in on …",
            text: 'Sign it in on that computer (**Accounts** there), then try again.',
          },
          {
            term: "… doesn't trust … yet.",
            text: "Open that folder once with Claude Code there, or carry the folder's trust (it needs the dangerous permission).",
          },
          {
            term: '… has changes of its own',
            text: 'Use a separate folder (worktree), or commit or stash the changes there first.',
          },
          { term: '… runs this session right now.', text: 'Stop it on that computer first.' },
          {
            term: 'It runs without permission prompts',
            text: "A session in bypass-permissions mode needs the dangerous right here, and the other computer's **Dangerous** permission for this one.",
          },
          {
            term: "The remote … doesn't answer … without a prompt.",
            text: 'Sign in to the remote on that computer (Git Credential Manager, or `gh auth login`) and try again, or move the code computer to computer.',
          },
          {
            term: 'Carrying files git ignores needs …',
            text: 'They need the dangerous right where the session lives and the **Dangerous** permission of the computer they go to. Or untick **Carry them**: they stay where they are.',
          },
          {
            term: "Couldn't move …",
            text: 'Nothing was lost: it stays where it was, and the message says why. **Try again** goes back to the choices.',
          },
        ],
      },
    ],
  },
];

/** Every topic, in landing order (by group). */
export const HELP_TOPICS: readonly HelpTopic[] = HELP_GROUPS.flatMap((g) =>
  TOPICS.filter((t) => t.group === g.id),
).map(resolveTopic);

const BY_ID = new Map(HELP_TOPICS.map((t) => [t.id, t]));

/** The topic of `/help/:topic`, or undefined for one that does not exist. */
export function helpTopic(id: string | null | undefined): HelpTopic | undefined {
  return id ? BY_ID.get(id) : undefined;
}
