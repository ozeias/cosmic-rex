# cosmic-rex UX specification (2026-11-25)

Unofficial Rex client for COSMIC. Companion files: `backend-gaps.md`, `roadmap.md`, `mockups.html`.

Evidence tags: **[V]** read in source at the pinned revisions (libcosmic `009fb9d`, rex-rune `bd77ede`, local COSMIC defaults file, official docs text), **[I]** inferred, **[U]** unknown until tried. "Verified" means the source says so; nothing here was built or run. Native Rex was studied through its docs text only (actions, settings, hosts); no screenshots were consulted, and no branding, artwork or wording is reused.

## 1. Goals

1. From a Linux desk, know within a glance which agent on which box needs the operator, and answer it without breaking concentration elsewhere.
2. Never send input to the wrong machine, the wrong prompt, or a pane that is not live.
3. Coexist with the Mac and iOS apps on the same sessions: observing is free of side effects; anything other devices will notice is a deliberate act.
4. Feel like a COSMIC app: theme, density, radius, tiling and keyboard conventions come from the desktop.

Non-goals for now: server administration, Lua/keymap editing, floating layers, file transfer, theme editing.

## 2. Operator and contexts

One operator, expert with terminals, runs 3 to 10 agents over 2 to 4 boxes (a Mac that also runs the native app, a Linux server, this laptop). No colleagues share the client.

| Context | What is scarce | Design consequence |
| --- | --- | --- |
| A. Working in another app or workspace | Attention | Applet count and one calm notification; no approval outside the window |
| B. Triage sweep: several agents waiting | Time per item | One queue across boxes, one key to the next item, answer in place |
| C. Deep work in one session | Screen space, keystroke fidelity | Chrome recedes; every key reaches the terminal unless it has Ctrl+Shift or Ctrl+Alt |
| D. Tiled at half or third width | Width | Narrow layout that keeps identity and the inbox count |
| E. Battery, Wi-Fi, suspend/resume | Trust in what is shown | Honest connection state; never a frozen screen that looks live |

## 3. Task analysis

Frequency: H many times an hour, M daily, L rare. Criticality: consequence of an error or a miss.

| # | Task | Freq | Crit | Design response |
| --- | --- | --- | --- | --- |
| T1 | Notice that an agent is blocked | H | High (agents idle; a missed approval stalls a run) | Attention chip, sidebar shapes, applet, notification (10, 18) |
| T2 | Find out what it wants and where | H | High | Inbox row: state, box, session, tab, waited time, its own words marked as such |
| T3 | Answer it | H | **Highest** (approves commands on a real machine) | Answer sheet with stale guard (10.1) |
| T4 | Type in a terminal | H | **Highest** (wrong box) | Box identity at the locus of typing (8); input paused when not live (9) |
| T5 | Switch session, tab or box | H | Medium | Quick switcher (12), sidebar, stable order |
| T6 | Glance at progress of working agents | M | Low | Sidebar shapes; "Working (n)" line in the inbox |
| T7 | Recover from a dropped link | M | High | States in 9; nothing replayed |
| T8 | Start a tab, split or session | M | Medium (visible to other devices) | Explicit commands only; target box named |
| T9 | Use a pane at this window's size | M | Medium (re-wraps the Mac's view) | Automatic while the window has focus, as Rex (11) |
| T10 | Close a pane, tab or session | L | High (ends programs) | Destructive policy (15) |
| T11 | Add or remove a box | L | High (grants full account control; list is shared) | Add-box flow (13) |

T3 and T4 dominate risk; T1, T2 and T5 dominate frequency. The layout spends its permanent pixels on those five and puts everything else behind the switcher.

## 4. Situation awareness

| Level | The operator must know | Carried by |
| --- | --- | --- |
| Perceive | Which box, session, tab and pane has the keyboard | Header breadcrumb, pane header chip, focus ring, window title |
| Perceive | Is this pane live, and whose size is it | Pane header: link state; a pane sized elsewhere drawn whole at a smaller font; offline treatment |
| Perceive | How many agents need me, where | Attention chip, sidebar shapes, applet |
| Comprehend | What a blocked agent is asking, and that the text is the program's claim, not the app's | Inbox row and answer sheet with "the program says" framing and a screen excerpt |
| Comprehend | Why a box is not connected and whether it is retrying | Box row state word, reason, countdown |
| Comprehend | Who else is looking at this session | Session tooltip lists devices |
| Project | What happens if I type now | Input paused states say so before the keystroke, not after |
| Project | What other devices will see if I fit, close or switch | Consequence sentence in the popover or dialog |
| Project | What I will find when a box returns | "As of 14:02" on stale rows; "screen reloaded, nothing you typed was sent" on return |

## 5. Hazards

| # | Hazard | Designed out by | Residual risk |
| --- | --- | --- | --- |
| H1 | Typing into the wrong box | Identity in four places, one of them touching the pane (8). The app never moves the keyboard target by itself: notifications, inbox changes and reconnects do not navigate. Keys are addressed to the pane the operator last chose. | Another device switching tabs does not move this window (see 6.3) |
| H2 | Stale approval: the answer lands on a different prompt | Reply bound to box, pane, record id and record revision; any change disarms the sheet. 300 ms inert after open or change. Repeated Enter ignored (10.1). | Programs that change prompt without reporting status |
| H3 | Blocked agent not noticed | Persistent chip with count, sidebar shape on box and session even when collapsed, applet, one notification per transition, waited time shown. Nothing auto-dismisses a blocked item. | Agents that never report (OpenCode without hooks [V docs]) |
| H4 | Accidental close | Closes take effect immediately with Undo close where the server offers it, matching Rex. Ask before closing adds a dialog naming the box and what will end, defaulting to Keep (7.9, 15). Closing the window ends nothing and never asks. | |
| H5 | Resizing the Mac unintentionally | Rex's own rule (11): only the window with focus takes the panes on screen, and typing takes a pane once. A pane in a window without focus is never taken. | Two windows in front on two devices take turns, as Rex does |
| H6 | Disconnected pane mistaken for live | Pattern overlay plus plate plus hidden cursor plus paused input; state shown before typing; all boxes re-checked on resume from suspend (9). | Half-open links until the first unanswered request |
| H7 | Program text spoofing the app | Status text is plain, bounded, stripped [V backend `plain`], always inside a quoted frame with its source. Client words and program words never share a line. Program text never picks an icon, colour, sound or button. | |
| H8 | Believing a reply arrived when it did not | Three outcomes shown: confirmed by a status change, sent but unconfirmed, not sent. No retry button; nothing replayed. | |

## 6. Information architecture

```
Boxes (saved, ordered by the operator)            Inbox (cuts across everything)
 └ Sessions (server order, shared)                 one row per reporting pane,
    └ Tabs (Rex windows; active tab is shared)     grouped by urgency, each row
       └ Panes (Rex blocks; layout is the server's) names its box > session > tab
```

Three concepts carry the whole design:

1. **A box is a place with a face.** Each box has a label, a two-letter monogram and one of six identity tints. The monogram is on every surface that can receive input or cause an effect on that box.
2. **Attention is one queue.** Agents are not a fifth level of the tree. They are an index into it, sorted by who has waited longest.
3. **Shown means true, and effects are chosen.** A pane says whether it is live and whose size it has. Anything other devices will notice (switch tab, split, close) happens only on a direct command, while sizes follow Rex's rule (11).

The word "box" is the operator's; "host" stays an internal term.

### 6.1 Sidebar: boxes and sessions
Built as Toolbar layout on the Interface page of Settings (7.13), saved in cosmic-config (`toolbar_layout`: `above`, `left` or `hybrid`). **Above** is the default: no sidebar and no nav toggle. Boxes and sessions live in the session menu (12), whose box headings carry the link badge and a new session button (keys, addresses, and order live on the Remote Hosts page), while right-clicking the title-bar session button renames, moves, or closes the active session. **Left** shows the sidebar below and hides the session button, though Ctrl+Shift+K still opens the menu from the same spot. **Hybrid** shows the same sidebar with each session as one row and keeps the tabs in the title bar (Rex's Top tab position with the sidebar open). Right and Below are not offered since libcosmic only supports a left sidebar.
- Order is spatial memory: boxes in operator order (drag to reorder), sessions in server order. **Nothing is re-sorted by status**; urgency lives in shapes and in the inbox.
- Box row: the host's icon (chosen on its Host settings page: Desktop, Laptop, Server, Display, or Tablet, with Auto resolving to Desktop for This Computer and Server otherwise) in the text color, its label in semibold body text, and link state (shown when not online, quiet when online). Under the pointer it shows New session, Host settings (gear), and Collapse host. A collapsed box keeps the expand chevron and shows its most pressing tab word and session count. Right-click opens Host settings…, New session, Connect or Disconnect, and Remove… (not for This Computer). Collapsed hosts and sessions are saved (`sidebar_folded`, bounded, forgotten when their box or session is gone).
- Sessions and tabs, matching Rex's sidebar: with the sidebar open the title bar drops its tab pills, and each session is a small semibold gray label (New tab and Collapse session under the pointer, right-click for the session menu, drag the label to reorder) with its tabs listed under it. Host icons, session labels, and tab icons share one left edge with no guide line or indent. A subtle 1 px rule runs down the panes' leading edge while the sidebar is open, as in Rex, so Compact's edge-to-edge panes stay separated from it. A tab row is the title bar's pill drawn as a row (`ui::tab`, shared by both): stacked icons, name, activity word, and progress bar. The tab on screen sits in a capsule (COSMIC's largest corner radius), and × shows under the pointer (in the title bar, on the open tab too). Neither is a button, since libcosmic offsets tooltips inside a button by the button's position. Click opens the tab (switching session), double-click renames, middle-click or × closes (asking first only when Ask before closing is on), and right-click opens the tab menu acting on that row's tab in its own session. Sessions are expanded until collapsed. A collapsed session shows its most pressing word (needs you, then Error, then Bell or Paused, then an unseen Done) and its tab count above one. Tabs of sessions not on screen come from the core's read-only `session.view` reads (`PrefetchViews`), one at a time, requested as soon as the sidebar opens and only while it is open, never for collapsed hosts.
- Hybrid's session rows, as Rex's sidebar with the Top tab position: each session is one 32 px row with its current program's tile (Shell until the session has been opened), its name, the most pressing word of its tabs (not for the session on screen, whose pills speak), and its tab count above one. The session on screen sits in the tabs' capsule (`ui::capsule`). Click opens it (on release, since a press that travels drags the row), right-click opens the session menu, and there are no fold or New tab tools. Tabs are still read while the sidebar is open, for the counts.
- A box that is offline keeps its last sessions, dimmed, under "as of 14:02". They cannot be opened.
- First row: the local Rex server ("This Computer" until renamed). Always present, cannot be removed, and started automatically on launch if not running.
- Footer: a hairline, the session count, and icon buttons for Add Remote Host… and the Remote Hosts page.
- Build: override `Application::nav_bar()` [V `src/app/mod.rs:390`] with a `scrollable` column of `button::custom` rows. The stock `nav_bar` model has text, icon, indent, divider and closable per row [V segmented_button entity builder] and no slot for a trailing shape or second line, so it is not enough.

### 6.2 Tabs and panes
- Tabs: `widget::tab_bar::horizontal` [V], one per Rex window, each with a status shape for unfocused tabs. Tab order and the active tab are the server's.
- Program icons, matching Rex: each tab shows up to Show tab icons (0 to 5, default 3) distinct program tiles stacked as on macOS (focused pane in front, remaining tiles peeking out to the right and darkened), pane headers show their pane's glyph before the title while room remains, inbox cards show the reporting pane's glyph, and session menu and sidebar rows show a full-color tile for the focused pane of this window's active tab. Use color for tab icons supports Always (default, matching macOS), Active pane (first icon of the active tab and focused pane header), Active tab, or Never (muted tile with glyphs in chrome text ink, dimmed when inactive). Matching follows rex-rune (name, script path, executable, falling back to Shell). Marks come from Simple Icons (CC0 plus credited MIT, CC BY, and CC BY-SA marks) on custom tiles, Git Changes (`lazygit`, `gitui`, `tig`) uses a custom plus-over-minus glyph on a green tile, and programs without a usable mark show Shell.
- Panes: the existing custom `Grid` widget, with a header per pane (custom drawing inside `Grid`): monogram chip, program glyph, title, status shape, and split, zoom and close buttons. Comfortable panes show it even for a single pane, and Settings → Interface can hide it, show it on hover, or switch to Compact panes without it (7.8). A zoomed pane always indicates its state with a clickable Zoomed chip beside its title (matching rex-rune) or, when no header is shown, a top-right Restore and Close pill (matching Rex for macOS).

### 6.3 Each device keeps its own tab
The server keeps one active tab per session, and another device can change it at any time. The core does not follow it: like the official client, it keeps the tab this window shows, takes the server's choice only when a session first opens here, and changes it only on this window's own requests. So another device switching tabs never moves this window or redirects a key press, and the session's subtitle names the program in this window's tab.

## 7. Main window

### 7.1 Wide, 1100 px and up (laptop full screen)
```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ [≡]            [ST] studio › api-refactor › tests  ▾                  [⊔ 2]  [◎]  [⌘]   – □ ×  │
├────────────────┬───────────────────────────────────────────────────────┬───────────────────────┤
│ [ST] studio    │ [ tests ] [◔ server ] [  shell ]                 [+]  │ Inbox             [×] │
│ ▌◆ api-refac 2 │┌ [ST] claude-code ─────── ⊡ Sized by MacBook 142×38 ◆┐│ NEEDS YOU             │
│  ◔ billing-mig ││                                                     ││ ◆ Approval     4 min  │
│  ○ docs-site   ││   terminal, letterboxed at the owner's grid         ││  [ST] api-refactor ›  │
│ [FG] forge     ││                                                     ││       tests           │
│  ✕ infra       │└─────────────────────────────────────────────────────┘│  ▏Run cargo test?     │
│  ✓ nightly     │┌ [ST] zsh ──── ⤢ Fits here ┐┌ [ST] tail ── ⤢ Fits h. ┐│ ◆ Question     1 min  │
│ [LP] laptop    ││                           ││                        ││  [FG] infra › plan    │
│  ○ scratch     ││                           ││                        ││ FAILED                │
│ [AT] attic  ⦸  │└───────────────────────────┘└────────────────────────┘│ ✕ Error   [FG] infra  │
│  as of 14:02   │                                                       │ FINISHED              │
│  ○ backups     │                                                       │ ✓ Done    [FG] nightly│
│ [+ Add box]    │                                                       │ Working (3)         ▸ │
└────────────────┴───────────────────────────────────────────────────────┴───────────────────────┘
  sidebar 280        content (tabs 40, pane header 28, gap 8)              context drawer 344
```
The drawer sits beside content (`core.window.context_is_overlay = false` [V field, `src/core.rs:34`]) so the terminal is never covered at this width.

### 7.2 Medium, 648 to 1099 px (half of a large display)
```
┌──────────────────────────────────────────────────────────────┐
│ [≡]   [ST] studio › api-refactor › tests ▾ [⊔ 2][◎][⌘] – □ × │
├───────────────┬──────────────────────────────────────────────┤
│ [ST] studio   │ [ tests ] [◔ server ] [ shell ]         [+]  │
│ ▌◆ api-refac 2│┌ [ST] claude-code ──── ⊡ MacBook 142×38  ◆ ┐ │
│  ◔ billing-mig││                                           │ │
│ [FG] forge    │└───────────────────────────────────────────┘ │
│  ✕ infra      │┌ [ST] zsh ── ⤢ ┐┌ [ST] tail ───────── ⤢ ┐   │
│ [AT] attic ⦸  │└───────────────┘└───────────────────────┘   │
└───────────────┴──────────────────────────────────────────────┘
```
Below 1100 px the inbox drawer overlays the content from the right (`context_is_overlay`, tracked from the window's own resize events) instead of squeezing the panes. Tabs narrow together in the room the title bar leaves, down to 96 px each, then the strip scrolls. The window is at least 640 by 480, the official client's minimum.

### 7.3 Narrow, 640 to 647 px (half of the laptop)
The window cannot be narrower than 640 px. Between 640 and 647 px, libcosmic sets `is_condensed` and turns the nav bar into a toggled overlay [V `src/core.rs:243-251`], while everything else follows 7.2. Single-pane mode, scaling a pane down, and panning were dropped because the official client does none of them, and a pane sized by another device is letterboxed as on wider windows.

### 7.4 Header bar
`header_start`: nav toggle (libcosmic, Left and Hybrid layouts), View menu (text size and Settings…, 7.13), and the session button (monogram, session, box, ▾, Above layout only, since the others' sidebar lists the sessions), which opens the session menu (12) and whose right-click menu acts on the active session. `header_end`: three stroke-drawn buttons, each on a pill fill while its target is open. First our inbox tray (⊔ in the diagrams, since the inbox is unique to this app), which opens the inbox drawer (10) and carries a warning-colored count when items need attention (tooltip "Inbox: 2 need you" and its shortcut). Next is Rex's eye (◎), which opens the Activity list (7.11), and Rex's ⌘ for the command palette. New tab stays the + after the tabs. Toolbar behavior (7.9) can hide this bar.

### 7.11 Activity list
The eye popover, matching the macOS popover (the row model comes from the core's list, rex-rune `app/activity_list.rs`). It lists every tab whose program reports a status, across every connected box, from the layouts and old statuses the core reads in the background, without fetching anything extra.

- **Groups, in order**: Needs you (blocked), Error, Working, Done, Idle, as on macOS. Done lists every tab whose program reports done, seen or not, plus a tab this client saw finish whose program then cleared its report. Idle lists tabs whose program reports that it is idle (`TabActivity::reporting`), while Show Idle Processes is on. A tab whose program reports nothing, such as a quiet shell, is never listed. Within a group the most recent comes first and unknown times last (then server order). Deviation from rex-rune, whose Linux list shows only unseen Done tabs, in server order, with Done above Working.
- **Row**: focused pane's program tile, tab title, and underneath the session (plus box label when multiple boxes are connected). The time in its state sits at the right of the session line ("now", "17m", "1h", "2d"), and a Working row shows "•••" above it. Headings are gray for Working, Done and Idle, warning and danger colors for Needs you and Error. The list grows with the window and scrolls beyond it, keeping the filter in view. A chip below carries the program's message, or for a blocked tab without one, its blocking reason ("Needs approval"). Done and Idle rows omit the chip.
- **Time**: oldest report among panes in the tab's state, or omitted if any report lacks an age (matching the core). A finished tab whose program cleared its report shows no time.
- **Filter** at the bottom, matching macOS: matches any substring of title, session, box, program, message, or state ("error", "needs").
- **Filter menu**: the field's leading icon is a button (layered over the field, since libcosmic passes clicks only to a trailing icon) that lays the options over the list, as the macOS menu covers it, each with a checkmark when chosen: All Hosts, Online Hosts, a checkbox row per box (monogram, label, "Offline" when disconnected), Show Idle Processes (on by default), and Group by Session or Group by Priority (the default). Unticking a box under All or Online covers the others, ticking every box covers all again, and the last ticked box stays ticked. A box row keeps the menu open, as Rex's host checkboxes do, and every other pick closes it. Escape, a click outside, or typing in the field closes the menu without closing the list. The options are saved as `activity_list`, and boxes that are gone are forgotten on load. Online Hosts drops the footer note, and a chosen set counts only its own disconnected boxes.
- **Group by Session**: one gray heading per session (plus the box label when several boxes are connected), sessions ordered by their most urgent tab, then sidebar and server order, as rex-rune's `ActivityView::Session`. Each row's second line shows its state word in the group's color instead of the session.
- **Keys**: arrows (or Ctrl+J/K with Vim motions) move, Enter opens the tab, Escape closes. It has no dedicated shortcut (matching Rex), and the command palette includes "Show activity".
- **Empty**: "Nothing needs you." or "No matching activity." while filtering, plus a muted footer note counting disconnected boxes.

### 7.9 Toolbar behavior and closing tabs
Built from Rex's Interface settings and the core's rules (rex-rune `app/toolbar_reveal.rs`, `settings/interface.rs`). Saved as `tab_look`.

- **Toolbar behavior.** Always show (default) keeps the bar's row. Show on hover and Hidden remove the row. Hidden, like COSMIC Terminal with Show header off, keeps the tabs in a strip above the panes: the title bar's start control (the session button in Above, the sidebar toggle in Left and Hybrid), the tab pills, and New tab, without the View menu, Activity, Inbox, palette, or window buttons. Its empty space drags the window, double-click maximizes, and right-click opens the window menu. Left skips the strip while its open sidebar lists the tabs. While Hidden, a pane's right-click menu ends with Show toolbar, which switches back to Always show. Deviation from Rex, whose Hidden removes the tabs too, leaving no way to see or switch them. With Show on hover, panes fill the window with a 12 px top margin. Show on hover floats the bar over the panes after resting 80 ms in the top 8 px, keeps it visible while hovered, and hides it 320 ms after leaving. Clicking before it appears cancels the wait, and terminals are never resized. Reveal toolbar (Ctrl+Alt+Shift+T or the palette) floats it in either mode until triggered again. Deviation: the bar also stays visible while one of its menus is open (the session menu, unless Hidden's strip holds it, or after clicking the bar until clicking elsewhere or pressing Escape). Since COSMIC can only remove libcosmic's entire header bar, the floating bar is a matching `header_bar` with the same contents, window buttons, dragging, double-click to maximize, and right-click window menu.
- **Ask before closing.** Off by default, matching Rex: closing a pane, tab, or session from its menu, button, shortcut, or the palette happens immediately, and Undo close can restore it. When enabled, each close asks first in the dialog described in section 15.
- **Closing last tab.** Close session (default) ends the session along with its last tab, without asking, and Undo close can restore it. It also closes the active session when its last program exits while focused, and when this window moves its only tab to another session. Deviation: the core's default is Keep session, which leaves the session open with no tabs: the page shows "This session has no tabs" with a New tab button, and New tab works from the keyboard and palette.
- **Next session.** When the active session closes (locally or from another device), the next session on the same box opens, falling back to the previous one. When none remain, the box shows its new-session screen.
- **Move tab to another session.** The tab menu and the palette move a tab to the previous or next session on its box (`session.transfer_window`, API 22+) with its programs still running. The current session stays on screen as in Rex, except when moving a session's only tab, which switches to the destination session and closes the emptied one when Closing last tab is Close session.
- **Undo Close time limit** (Interface, Undo Close, Time limit: a slider over its four stops). Off, 1 minute (default), 5, or 10 minutes. Undo close in the palette sends `client.undo_close` for this connection's last close. Off sends closes through the core with no hold, so they are final. Servers before API 33 hold any other close for 1 minute, and before API 20 undo is unavailable so the palette omits the command.
- **Open Cosmic Rex at login** (General page, Startup, as Rex's Settings → General → Startup). Turning it on writes `io.github.ShaneBreazeale.cosmic_rex.desktop` in `$XDG_CONFIG_HOME/autostart` (or `~/.config/autostart`), and turning it off rewrites it with `Hidden=true`, so nothing is deleted. The switch reads the entry's state, and an entry larger than 64 KiB, or with no `[Desktop Entry]` group (such as an empty file), reads as off. Each write goes to a fresh temporary file named for this process, renamed over the entry, and removed if the write fails. The switch is hidden without a home directory.

### 7.10 Links
Built from the core's rules (rex-rune `src/links.rs`). Holding Ctrl over a link underlines it (1 px in its first cell's color, across every row it covers) and shows a pointer cursor. After resting 500 ms, a tooltip below the link (above it on the last rows) reads "Ctrl+click to open" with the target URL, since OSC 8 link text can display a different address. Ctrl+click opens it with `xdg-open` on release over the same link, even in mouse-tracking programs, and clears any selection. An OSC 8 link takes precedence over its text. Plain URLs are matched from `https://`, `http://`, `ftp://`, or `mailto:` across soft-wrapped rows, stopping at whitespace, quotes, angle brackets, or box drawing, and trimming trailing sentence punctuation or unmatched closing brackets. Only those four schemes open: `file:`, `ssh:`, and others are never treated as links. Not built: Rex's Links that open apps and Trusted links (Bleeding Edge, undocumented). If opening fails, the pane caption explains why. `rex://` links printed in a terminal never open (rex-rune refuses them too), so a program cannot move the window to another session.

**Session links.** Built from rex-rune's `session_link` (#420). The session menu's Copy session link and the tab menu's Copy tab link copy `rex://session?host=<address>&session=<id>[&tab=<id>]` and show a 3-second toast in the window's top-right corner (below any floating toolbar) using the theme's popup colors ("Copied session link.") so panes are never resized. Shells on this computer have no Rex sessions, so their link is refused ("This session can't be named in a link."). Opening a link (launch argument, or the desktop's `x-scheme-handler/rex`) shows that session, or tab, on the one saved box with that address (`host=local` is this computer's server), connecting it first if needed and waiting until it lists its sessions. A link to an unsaved or ambiguous address, a pairing link, anything malformed, or a session that has closed shows "That link didn't open" with why, never repeating the link. The app runs as a single instance (libcosmic `single-instance`, D-Bus): a plain launch or a link goes to the window already open. Launches with other flags run on their own, and `COSMIC_SINGLE_INSTANCE=0` turns it off.

### 7.5 Find in the terminal
Built, modeled on Rex's find bar (rex-rune `src/app/find.rs`): Ctrl+Shift+F (or Find… in the palette) opens or focuses a floating bar over the focused pane's terminal. It starts in the top-right corner at up to 320 px wide without moving or resizing the terminal, with a "Search terminal" field, match position ("3/12", or "No matches" in the destructive color), Find next (↑, Enter), Find previous (↓, Shift+Enter), and Close (Escape). The bar moves to the first unobstructed corner (top right, bottom right, top left, bottom left) only when it would cover the selected match, and resets when closed. Each pane keeps its own bar and remembers its last query: Find next or Find previous with the bar closed reopens it at the newest match without taking keyboard focus from the terminal (or opens empty if nothing was searched yet). Matching uses libghostty's plain-text search (ASCII case-insensitive, no regex). Matches are tinted at 18% accent with a 1 px accent outline, while the selected match uses solid accent with contrasting text and scrolls into view. Search runs locally via `terminal::search` for both Rex panes and local shells, so it also works on paused screens. Clicking the terminal returns keyboard focus to it while leaving the bar open, and so does anything that covers it (a dialog, the palette, the session menu, Activity, or Settings), with the field disabled while a dialog is open. Escape closes the bar regardless of how it got focus, and app shortcuts (other than Copy and Paste) still work while typing in it.

### 7.6 Copy mode and copying
Built, matching Rex's rules (rex-rune `src/app/copy_mode.rs`, `src/terminal/copy_mode.rs`): Ctrl+Shift+X (or Copy mode in the palette) enters copy mode on a live focused pane with a rendered screen. The core moves a cursor and selection over the local copy of the screen and scrollback without forwarding input to the program or server. The copy cursor renders as a solid accent cell while the program cursor is hidden, and the pane header displays an accent badge ("copy", selection mode like "copy · visual" / "copy · line" / "copy · block", and pending counts or prefixes like "copy · 12" or "copy · g").

Keys: `h j k l`, arrows, `w b e W B E`, `0 ^ $`, Home/End, `H M L`, `gg`, `G`, `Ngg`/`NG`, Ctrl+U/D/B/F, PageUp/PageDown, and repeat counts up to 9999. `v`, `V`, and Ctrl+V select characters, lines, or blocks (repeating the same key clears selection) and `o` swaps ends. `y` or Enter copies the selection, `yy`/`Y` copy lines from the cursor, and copying exits copy mode. `/` and `?` open an empty find bar searching down or up (a search already open is kept for `n`/`N`), Enter jumps back to copy mode at the match (or closes if empty), Escape closes the bar while staying in copy mode, and `n`/`N` step matches (reopening the last search if closed). `q`, Escape, or Ctrl+C clear a pending count/prefix first, then selection, then exit copy mode. Ctrl+Shift+C copies the copy-mode selection, Ctrl+Shift+F searches like `/`, Ctrl+Shift+X reclaims focus from the find bar, paste/select-all/clear are ignored, and the scroll wheel scrolls copy mode's view. Clicking anywhere in the grid exits copy mode and swallows that click. Copy mode also ends when the pane loses focus, disconnects, switches boxes, or ends in the backend (such as on a screen switch or reconnect). Previous and Next prompt exit copy mode first. Not built (matching the core): `f`/`t` character-find motions.

Copy on selection (Terminal settings, on by default even though the core defaults to off): releasing a pointer drag copies to the clipboard while the window is focused, in addition to the primary selection. Every copy (selection, Ctrl+Shift+C, copy mode) triggers a 450 ms eased white sweep across the copied text ("Play animation on copy", on by default). In copy mode, exit waits until the sweep finishes before scrolling back. A program's own copy (OSC 52, such as a TUI's copy command) reaches the clipboard as in Rex's client: only from the focused pane on screen, while the window is focused, its box is active, and no dialog or popup is open. It has no sweep. Programs can never read the clipboard.

### 7.12 Dropping and pasting files
Built, matching Rex (rex-rune `drop_files` and `paste_into`): files dropped from another app onto a pane upload through `HostCommand::Upload`. While a file list (`text/uri-list`) is dragged over the panes, the hovered pane gets a 2 px accent outline, and dropping focuses that pane. The core streams the files to the server, which stores them under `~/.local/state/rex/uploads/` and pastes the stored paths as a single batch. Drops always request Copy rather than Move so file managers never delete originals. Drops are ignored while a dialog, the session menu, the palette, the Activity list, or copy mode is active. A non-live pane shows "Files can be uploaded only to a live terminal." Only local regular files are accepted (`file:` URIs naming an absolute path on this machine, up to 100 per drop). Dropping a folder or special file fails the whole batch, pasting nothing and displaying the core's "Upload failed: ..." error above the panes. Deviation from rex-rune, which uploads to every server: on this computer's own Rex server (the default local socket, `BoxConfig::is_this_computer`) the files are already where its programs run, so the original paths are pasted as shell words (bare when safe, otherwise single-quoted, folders included) with no copy under `uploads/`. A name that cannot be typed safely (non-UTF-8 or a control character) still uploads.

Ctrl+Shift+V reads the clipboard in Rex's priority order: copied files (`text/uri-list` or `x-special/gnome-copied-files`) upload like a drop, otherwise text pastes, otherwise a raster image uploads as a single file named for its format (`clipboard.png`, then WebP, JPEG, GIF, BMP, TIFF, and AVIF). Image bytes must match their declared format signature and stay within 64 MB. Like drops, pasted files and images are ignored while an overlay covers the panes. Middle-click pastes only primary selection text. Local shells paste shell-quoted paths directly and refuse pasted images ("Pasting an image needs a Rex server.").

### 7.7 Themes and drawn glyphs
Built, modeled on Rex's Themes page and the core's theme rules (rex-rune `terminal_theme.rs`, `chrome_theme/catalog.rs`, `connection.rs`). The Themes page of Settings (7.13) has **Light Mode** and **Dark Mode** sections, marking the active COSMIC mode with "(active)". Each section groups cards in Rex's order: Custom (imported themes matching that mode), Default (**Follow server**, **Rex default colors**, **COSMIC**), and Built-in (Rex's catalog for that mode). Each 112 px card renders on the theme's background with "Aa" in its foreground, a "~/" selection chip, a cursor block, and eight normal ANSI color dots. The selected card gets a 2 px accent border and bold label. Unspecified colors fall back to terminal defaults. Clicking a card saves it (`theme_light` or `theme_dark`) and applies it immediately if that mode is active.

**Follow server** is the default, matching the official client (`TerminalThemeChoice::FollowServer`): it declares nothing until this app has declared colors once (tracked by `theme_declared`, set when a box reports `theme_declared` and initialized true for pre-existing installs), then declares an empty theme so Rex resets this app's panes to its own Ghostty colors (checked live). A caption under the Default cards notes the current behavior. **Rex default colors** always declares the empty theme. **COSMIC** declares the desktop theme's `primary_container` color with Ghostty's default colors in dark mode (read from the linked `ghostty-vt`) or Rex's Merino Light colors in light mode, tracking desktop theme updates. Matching the official client (`TermColors::body`), a pane's default background blends into the app surface (the theme's background or the desktop card) when both are dark or both are light (such as Rex's default black or another device's matching theme), and otherwise keeps the pane's own background so default text stays readable, with minimum contrast measured against the drawn color. **Keep program backgrounds** (Terminal page, off by default matching Rex) draws an OSC 11 background set by a program instead of blending it, and a theme's cursor-text color then applies only over the theme's own background. **Use extended theme palette** (per appearance, on by default matching Rex) declares and paints colors 16 to 255 generated from the theme's own colors using Ghostty's algorithm (a CIELAB cube between its ANSI colors and a ramp from its background to its foreground), while Follow server and Rex default colors keep the server's. **Remove…** under an imported theme deletes its file after confirmation and reverts any appearance using it to Follow server. "Follow chrome" is not offered. Custom and built-in themes follow COSMIC light/dark switches through the saved pair, rebuilding app chrome with libcosmic `ThemeBuilder` (ground, raised surfaces, accent, success, warning, destructive, text, and neutral tints while keeping system corner radii, spacing, and frosted glass settings) and declaring terminal colors to every Rex server (`HostCommand::Theme`). The core applies them to owned, unclaimed, new, and reconnected panes, while panes owned by another device keep that device's theme. Local shells and demo panes are painted directly. Because selection and cursor-text colors have no protocol field, the grid draws them locally: opaque selection fill with selection text color, and a solid block cursor behind text colored with `cursor_text` (falling back to accent tint and translucent cursor when omitted). If a saved theme cannot be loaded, Follow server is used with an error note while preserving the saved ID.

**Import Theme**: Import… opens the desktop portal file chooser, validates the Ghostty theme file (safe filename, up to 256 KB, valid syntax), copies it into `~/.config/cosmic-rex/themes` without overwriting a different file of the same name, and applies it to the matching mode. **Ghostty Themes**: themes from Ghostty's config appear first, followed by search over installed Ghostty themes (up to 12 cards), where clicking one imports and applies it. The full catalog (~870 themes, 12 to 24 ms) loads off the UI thread when the page opens.

Drawn glyphs: box drawing (U+2500 to U+257F), block elements (U+2580 to U+259F), Braille (U+2800 to U+28FF), Powerline (U+E0B0 to U+E0BF), and kitty branch-drawing characters (U+F5D0 to U+F60D, used by lazygit) are rendered as per-cell shapes in the cell's foreground color after the cursor. Line thickness matches the font's underline in whole pixels (Ghostty's rule) so edges join seamlessly across cells, corners use arcs, and Braille dots sit on an even 2x4 grid. Nerd Font icons are centered and fitted inside one cell up to `(2 * cap_height + line_height) / 3` tall.

### 7.8 Panes and terminal settings

Built from Rex's settings and the core's rules (rex-rune `settings/interface.rs`, `settings/terminal.rs`, `settings/typography.rs`, `app/pane_header.rs`), with Rex's defaults. Saved as `pane_look` and `terminal_look`.

- **Interface → Panes.** Pane style Comfortable (cards with a 12 px gap and window margin) or Compact (edge to edge, no margin, and Rex's straight 1 px rules: one in each split gap, in the panes' text color faintly over their background so it shows whatever the window's color, one under the title bar's row or Hidden's tab strip while there is one, and one against the open sidebar). Pane headers Automatic (Comfortable only), Always, On hover, or Hidden. On hover reveals the header over the pane's top 36 px after 90 ms and hides it 220 ms after the pointer leaves without resizing the terminal. Padding X and Y range from 0 to 32 px (default 8). Fill with program colors supports Off, Automatic, or Always: Automatic follows Ghostty's `window-padding-color = extend` and skips top/bottom extension on both screens where the edge row has the default background or a Powerline glyph. Deviation from Ghostty's `extend-always`: Always also leaves a row with Powerline glyphs alone at the top and bottom, matching Rex on macOS, since the glyphs fit their row and a stretched status line looks notched.
- **Background opacity.** 0 to 100% in 5% steps (default 100%) for every pane's terminal background, multiplied by inactive surface opacity on inactive panes. The window behind the panes stays opaque unless COSMIC's frosted glass is enabled for windows, so the desktop shows through only then (Ghostty's `background-opacity`). Every theme keeps the desktop's frosted glass, not only the COSMIC theme. Background opacity for colored cells (off by default, Ghostty's `background-opacity-cells`) also applies it to program-colored backgrounds and edge-color padding. Inverse cells, selection, the cursor, text, and the On hover header band stay opaque.
- **Active and inactive panes.** Highlight active pane edges (on in Comfortable, off in Compact until set) with configurable opacity, inactive pane content and surface opacity down to 20%, and focus follows mouse.
- **Terminal.** Font size in points, matching Ghostty and Rex on Linux (×4/3 to pixels), defaulting to 11 pt (Rex's Linux default). A size saved in pixels by earlier versions is converted once to points (14 px becomes 10.5 pt) so text keeps its size. Row height uses the font's own line metrics (ascent, descent, and line gap), matching Ghostty and Rex on macOS, scaled by the line height setting. Font weight 100 to 900 (default 400) for variable fonts, drawn on the font's `wght` axis (grayed out for fixed-weight fonts). Font style, line height (-20% to +100% in 1% steps, matching macOS), character spacing in points or percent (widening cells while keeping font size), ligatures (off by default, matching Rex, and only active with zero spacing), and bold/italic rendering. Cursor style Block, Bar, or Underline (a segmented control) when programs don't set one, Force style, Adjust thickness of the bar and underline cursors (0.5 to 3 px in 0.5 steps, 1 px by default, matching Rex for Windows, snapped to whole screen pixels and never thinner than one), Rounded corners for the cursor (off by default: a pill for bar and underline, the selection's corner radius for a block or the unfocused outline), and Blink speed Off, Slow, Normal, or Fast (a program that requests a steady cursor keeps it unless Force style is on). Emoji render in color from the installed color emoji font, fitted to their cells as in Ghostty. Selection Foreground and Background from theme or cell colors (with inverse fallback when both match), plus rounded corners.
- **Default shell per machine** (the host's page in Settings): single program name or path without arguments, used for new sessions, tabs, and splits on that machine without affecting running terminals.
- **Default folder per machine** (the host's page, not for the app's own shells): an absolute path where new sessions start (empty uses the server's default). Tabs and splits start in their pane's folder.
- **Interface → Tabs.** Show tab icons 0 to 5 (default 3) and Use color for tab icons (default Always), the macOS defaults, saved in `tab_look` (6.2).
- **Not built, with reasons:** smooth scrolling (the core sends only visible rows), key sequence hints (no multi-key bindings yet), bold as bright colors (the palette stays inside the core, Bleeding Edge in Rex).

### 7.13 Settings

Built after Rex's Settings window (rex-rune `settings_shell.rs`, `settings_nav.rs`, `settings_view.rs`, and the macOS sidebar). View → Settings…, Ctrl+,, or the palette (Settings… and Settings: each page) opens it in its own window: 816 × 680 at first, resized from its edges (to at least 600 × 420) and moved by dragging its header, with COSMIC's window corners and edge. The main window stays usable beside it. If it is already open, these bring it forward (on the requested stop, if any). It opens on the page it was left on (General the first time), or on a requested stop (a host's gear, the sidebar footer's Remote Hosts, or a palette entry).

- **Sidebar** (204 px): Search Settings, then the pages in groups, each a 32 px row behind a 24 px tile in its own palette color with a COSMIC icon (no Rex artwork): Server (with its state under it: Running, Not running, or Disconnected), General and Remote Hosts, Interface and Themes, and Terminal, Shortcuts, Integrations, and Notifications. The active page is tinted. Developer and Updates are not built.
- **Header** (56 px): Back and Forward in one rounded pill with a rule between them (up to 64 history entries, navigated with Alt+Left/Alt+Right or mouse side buttons), the page title, and Close (macOS uses window buttons). Dragging the header's empty space moves the window.
- **Pages look like the Mac's**: a bold heading in line with the rows, a card of rows with dividers inset as far as the rows, small print under a card, segmented controls where the Mac has them (Toolbar layout, Pane style, Cursor style), sliders for counts and stops (Show tab icons, Undo Close's Time limit, cursor thickness), and samples in the terminal's font and theme colors (Typography and Advanced Font Settings, the cursor, a selected word).
- **Sub-pages** open from a row with a ">" and keep their parent sidebar page highlighted with the parent one step back: Edit Host (Remote Hosts' info button, or Server's Host settings for this computer), Appearance, Tabs, and Panes (Interface's Advanced customization, Customize tabs, and Customize panes), Advanced Font Settings (Terminal), and Working, Blocked, Error, and Done (Notifications' Program Activity).
- **Search.** Pages by title and topic words, settings by label, then by their description and section, ranked as Rex: the label starts with the query or holds its words whole, a word starts with it, it holds it, it holds every word, initials ("fsize" finds Font size), then description words. At most 40 results replace the pages: a page with its tile, a setting with its page under it. Up and Down walk them, Enter or a click opens the page (unlike Rex, without scrolling to the setting), and "No settings match." when nothing does. Escape clears the search, and Escape again closes Settings.
- **Pages.** General (app card with version, Rex server version, license, and Startup), Server (Rex Server card with state, uptime, sessions, Server Version, Local API, Tailscale, and This Computer), Remote Hosts (card of hosts with monogram, address, state, Move up/down, and info button, plus right-aligned Add Remote Host…), Interface (Appearance, Toolbar, Panes, Undo Close, Keyboard), Themes (Light Mode and Dark Mode with the active appearance marked Active in muted ink, each showing Custom, Default, and Built-in groups in one horizontally scrolling row with dividers, plus Use extended theme palette, Import Theme, and Ghostty Themes), Terminal (Typography, Colors, Cursor, Selection), Shortcuts (Filter Shortcuts by name or keys, each shortcut's keys in a chip), Integrations (below), and Notifications (Program Activity with a rule under its heading, the four states with round tiles and where each shows, and System Notifications).
- **Integrations** (matching the Mac page in rex-rune `docs/parity-2026-11/beta/b06-integrations-notif-hosts.md`) runs the local `rex skill` command (always with `--autostart=false` so it never starts a server) and reads `rex skill status --json` each time the page opens. Coding Agents shows the Claude Code and OpenCode marks (Codex, Pi, and Antigravity have no licensed mark here, so only the footnote names them), "Integrate with available agents" (on when Rex has files in any agent, running `setup` when turned on and `remove` when turned off), and the footnote "Teach Claude Code, Codex, OpenCode, Pi and Antigravity how to use Rex." Antigravity is reported by Rex 1.1.0-preview.1 and newer. Agent Behavior shows "Let agents name sessions" (saved locally, off by default to match `rex skill setup`, passed explicitly via `--session-naming=` on every setup, and re-running setup for installed agents when toggled) with the footnote "Changes apply to new agent sessions." Every change runs with `--dry-run` first and opens a confirmation dialog listing each file it creates, updates, replaces, or removes (omitting unchanged files and unsupported items) so nothing changes until confirmed. While a change runs, its dialog cannot be closed so a second change cannot start concurrently. "Let agents name sessions" stays disabled until status loads. Unlike the Mac, extra notice rows appear only when needed, each targeting the exact agents it names: Set Up… (agents detected after integration was enabled), Update… (files from an older Rex), Replace… (a non-Rex skill named `rex`, using `--force`), unreadable agent files, and Check Again when `rex` is missing or fails.
- **Not built** (no support here, or macOS only): Developer, updates, app icon and Dock, Client Info, Remote Control, iOS pairing, Stop or Update Server, Tailscale sign-in, the SSH agent picker, port forwards, color scheme, Glass and tint, sidebar text size, gestures, Animation, Quick Terminal, the theme editor, Display P3, Force theme palette, bold as bright, smooth cursor, scrolling and resizing, cursor shaders, key sequence hints, Option key, clipboard read and link permissions, the path browser, generated titles, a startup command (each host has a default shell), font faces, smoothing and fallbacks, shell icon theme, Tabs fill available space, pane header fill, highlight colors and fade, autobalance, floating windows, notification position, Dock badge, sounds, idle processes, and blocked tab animation.
- **While open**, keys typed in the Settings window stay there: app shortcuts, menu keys, and Ctrl+, do nothing from it, and its Escape is its own. The main window keeps its keys, and panes count as active (cursor blink, notifications, program clipboard writes) only while a window other than Settings has keyboard focus. Right-click menus keep their own keys. Any dialog (Remove host, Add Remote Host, Remove theme, Turn off password login, or one from the main window) shows over the main window and in place of the Settings page, scrolling when the window is small, until answered from either window. Menu keys wait while a dialog is open. Bringing a window forward uses an activation token since Wayland ignores plain focus requests, though the desktop may only mark the window as wanting attention. Steps that run in a terminal in this app (make, install, or add a key) bring the main window forward and leave Settings open. Escape, Close, or closing from the desktop closes Settings and drops unsaved host edits. The Settings window matches libcosmic's window corners (square while the main window is maximized or tiled, updated as the main window changes) with blur disabled behind its opaque frame. The inbox keeps the right-hand drawer.

## 8. Box identity

| Where | What | Why there |
| --- | --- | --- |
| Pane header, left | Monogram chip in the box tint, then program or title | Adjacent to the cursor: the last thing seen before typing |
| Header centre | `[ST] studio › api-refactor › tests` | One fixed place to verify the whole path |
| Sidebar | Box row above its sessions | Spatial map |
| Window title | `api-refactor · studio · cosmic-rex` | Alt-Tab, workspace overview, tiling stack titles |

- Monogram: two characters derived from the label, editable, unique among saved boxes (the add flow enforces it). It is text, so identity survives monochrome and colour blindness.
- Tint: six fixed hues chosen to stay apart under common colour-vision deficiencies, used only on the chip and a 2 px rule on top of the pane header. Never used for status. Accent is reserved for "where the keyboard is"; warning, destructive and success for agent state.
- When the keyboard target changes box, the chip in the newly focused pane header holds a 2 px accent outline for 600 ms. No modal, no delay.
- Optional per box, later: "Careful box" adds a hatched band to the pane header and asks before multi-line paste.

## 9. Connection states

| State | Box row | Pane | Input |
| --- | --- | --- | --- |
| Online | Label only | Normal | Sent |
| Slow (round trip over 150 ms, or a sent key unanswered for 2 s) | "slow 240 ms" | Header shows "slow" | Sent; no local echo is faked |
| Connecting | Dashed ring, "Connecting… 3 s" | Skeleton with box identity | Off |
| Resuming (link lost under 60 s; server keeps the client [V protocol]) | Dashed ring, "Resuming…" | Last screen, **diagonal hatch overlay**, plate "Paused · last screen from 14:02:10", cursor hidden, focus ring dashed | Off, not queued |
| Reconnecting | Dashed ring, "Retrying in 8 s · Retry now" | Same as resuming | Off |
| Needs you | Diamond, "Check host key…" or "Sign in…" | Plate with the one action | Off |
| Offline by choice | Slashed circle, "Disconnected" | Sessions hidden behind "Connect" | Off |
| Cannot connect | Cross, reason in words (refused, not admitted, no server at socket, version too old) | Error state (14) | Off |
| Newer server than this client knows | "Watching only" | Normal, banner | Off for replies and closes; typing allowed is [U], default off |

Rules:
- A key pressed while input is off is dropped and answered by a one-line note on the plate, "Not sent: studio is paused" (at most once per 3 s). It is never queued or replayed [V protocol].
- On return: the screen is replaced from the server, the plate says "Back. Screen reloaded. Nothing typed while paused was sent." for 4 s, focus stays where it was.
- On resume from suspend every box goes to "Checking…" before anything is shown as live.
- One banner at most, in the content area for the focused box (`widget::warning` [V]); other boxes speak through their sidebar row.

## 10. Attention: the inbox

- **Item**: one pane's most urgent record, keyed by box, pane and record id.
- **Sections, in order**: Needs you (blocked; longest wait first), Failed, Finished (done and not yet seen), then one collapsed line "Working (n)". Idle is not listed.
- **Count** on the chip and applet = Needs you + Failed. Finished shows as a small check beside the chip, never as a number.
- **Row**: shape and state word ("Approval", "Question", "Sign-in", "Needs input", "Error", "Done"); monogram and `session › tab`; waited time; up to two lines of the program's message behind a quote bar; the program's self-reported name in caption text.
- **Seen**: a Finished or Failed item clears when its pane has had keyboard focus for 1 s or receives a key, or by "Dismiss". A blocked item leaves only when the program's state changes.
- **Offline boxes**: their items stay, dimmed, "as of 14:02", and cannot be answered.
- **Keys**: Ctrl+Shift+A opens and focuses the list; arrows move; Enter opens the answer sheet (blocked) or goes to the pane (others); Shift+Enter always goes to the pane; Ctrl+Shift+G goes straight to the pane that has waited longest without opening anything.
- **Empty**: "Nothing needs you." plus, when no program has ever reported on any box, one line on how agents report status.
- Build: context drawer [V] with a `scrollable` column of `button::custom` cards (as today's `agents.rs`), section labels as `text::caption_heading`.

### 10.1 Answer sheet

Opened only by the operator, from an inbox row. `Application::dialog()` with `widget::dialog` [V], max width 560.

```
┌ Approval request ─────────────────────────────────────────┐
│ [ST] studio › api-refactor › tests                        │  client words: where
│ Program reports itself as "claude-code" · waiting 4 min   │  client words: who claims
│ ┌ The program says ─────────────────────────────────────┐ │
│ ▏ Run cargo test --workspace?                           │ │  program words, quoted
│ └───────────────────────────────────────────────────────┘ │
│ ┌ Screen, last 12 lines · live ─────────────────────────┐ │
│ │ ...                                                   │ │  plain text excerpt
│ │ ❯ 1. Yes   2. Yes, and don't ask again   3. No        │ │
│ └───────────────────────────────────────────────────────┘ │
│ Send key:  [ 1 ] [ 2 ] [ 3 ] [ y ] [ n ] [ Enter ] [ Esc ]│  labelled by what is sent
│ Reply:     [______________________________] [ Send ]      │  paste, then Enter
│ Goes to studio. Sent once; never repeated.                │
│                         [ Cancel ]   [ Open terminal ]    │  default: Open terminal
└───────────────────────────────────────────────────────────┘
```

- **Buttons say what is sent, not what it means.** The client cannot know that "1" means yes. There is no "Approve" button. The screen excerpt is what gives the keys meaning, so the key row is disabled until the excerpt has loaded.
- **Stale guard.** The sheet holds a ticket: box, pane, record id, record revision, connection epoch. Before any send the backend compares the ticket with the current record. On mismatch nothing is sent; the sheet shows "This changed while you were reading" with the new state and re-arms after 300 ms if it is still blocked.
- **Accident guards.** Controls are inert for 300 ms after the sheet opens or its content changes; key repeat is ignored; Enter in the reply field sends only when the field is non-empty; outside the field Enter means Open terminal. Clicking the scrim does nothing; Escape cancels.
- **Outcomes.** "Sent. Waiting for the program…" until its status changes, then the sheet closes with a toast "claude-code is working again". After 5 s without a change: "Sent, but the program has not reacted. Open the terminal to check." No resend from that state.
- **Sign-in requests** have no key row or reply field: "Sign-in is answered in the terminal".
- **Sizing.** The sheet never takes size and never changes the shared active tab; that is its advantage over navigating.
- Until the excerpt exists (`backend-gaps.md` G5) the sheet is the top half plus "Open terminal" only.

## 11. Ownership and size

A pane has one size, set by one device at a time. Built as Rex does it (rex-rune `app/workspace.rs` `claim_visible`, `connection.rs`), with no button:

- While the window has focus it takes every pane on screen, once each time it comes forward, and again on switching tab or session. Another device can take a pane back and keeps it until this window next comes forward. A window without focus takes nothing.
- Typing, pasting or a mouse press into a pane sized elsewhere or by nobody takes it once. Scrolling, the wheel, pointer motion and selection never do.
- A pane sized elsewhere is drawn whole at a smaller font (never under 70%), then cut off around the cursor.
- Not built: sending window resizes only after a 150 ms settle.

## 12. Session menu and quick switcher

Built: the title-bar session menu. Clicking the session button (or pressing Ctrl+Shift+K) opens a non-modal `popover` (`Position::Bottom`, 380 px wide) containing a `search_input` ("Filter or create…"), each box in sidebar order with a "+" button (or "Not connected"), its sessions (✓ on the active one, Ctrl+Shift+1…9 on the first nine), a "Create \"name\" on box" action when the typed name is unused, "New Session" (Ctrl+Shift+N), and "Add Remote Host…". Filtering matches session or box names while preserving slot numbers. Enter opens the first online match or creates a session with the typed name on the active box. Escape or clicking outside closes the menu, and no keystrokes reach a terminal while it is open. Selection starts on the first match or Create row while filtering (otherwise the active session), and ↑/↓ or Ctrl+J/Ctrl+K step through openable sessions and action rows, clamping at the ends. Each box heading shows its monogram and link badge, opens the box's page on click, and has a new session button (SSH keys and editing live on the Remote Hosts page). The last active box and session are persisted in cosmic-config and reopened on launch (`--session` takes precedence).

Built: the command palette (Ctrl+Shift+P), a separate non-modal `popover` centered under the title bar (460 px wide). It lists currently applicable commands with their shortcuts from the Keyboard shortcuts table: sessions (new, change, rename, close), tabs and panes (new tab, rename, close, split, zoom, copy, paste, select all, clear, find, find next, find previous), text size, inbox, Settings and each of its pages, the other toolbar layouts, Add Remote Host…, and test notification. Every typed word must match the label, ranked by prefix match then word-prefix match. ↑/↓ or Ctrl+J/Ctrl+K move the selection (scrolling to keep it visible), Enter runs it, and Escape or clicking outside closes it. Opening it closes the session menu, and Ctrl+Shift+K switches back. No keystrokes reach a terminal while it is open.

Built: server actions from the box's Rex config and block kinds follow the built-in commands, showing their category as the hint and matching on keywords too. Actions with required arguments, pane actions without a focused pane, and actions colliding with a built-in title are omitted. Running one sends it with origin `palette` and the focused session and pane. When an action opens a prompt (`rex.ui.pick` or `rex.ui.input`), the palette switches to it with the title and "Asked by {action}" above the input field. Pick lists show items with optional icon, subtitle, and detail filtered by typed words, a "Use “text”" row when custom input is allowed, and a Done row with the selected count for multi-select. Input prompts show a single submit row. Escape or clicking outside cancels the prompt, and prompts answered elsewhere or past their deadline close automatically. After an action, `session.select` opens that session, `pane.zoom` zooms the pane, and `client.palette.toggle` toggles the palette, while other queued requests are ignored.

Planned (item 5): the rest of the quick switcher below.

One overlay, Ctrl+Shift+K (also the breadcrumb, and Ctrl+Shift+P opening it in command mode). `popover` with `modal(true)`, `Position::Center` [V], 560 wide, containing `search_input` [V] and a result column.

```
┌──────────────────────────────────────────────────────┐
│ 🔍 inf|                                              │
├──────────────────────────────────────────────────────┤
│ NEEDS YOU                                            │
│ ◆ [FG] infra › plan           Question · 1 min    ↵  │
│ SESSIONS AND TABS                                    │
│ ✕ [FG] infra                  3 tabs                 │
│ ○ [FG] infra › shell                                 │
│ COMMANDS                                             │
│   New session on…   Reconnect forge   Add Remote Host…│
└──────────────────────────────────────────────────────┘
```
- Empty query: Needs you first, then recent panes (most recent first, current excluded), so Ctrl+Shift+K, Enter is "back to where I was".
- Matching: case-insensitive subsequence over box label, monogram, session, tab, program; a leading `>` limits to commands, `@` to boxes.
- Every result row starts with shape and monogram, so the target box is read before Enter.
- Enter goes; Ctrl+Enter on a blocked row opens its answer sheet. Offline targets are listed dimmed and cannot be chosen.

## 13. Adding a box

A dialog in three steps; the header always shows "Step n of 3".

1. **Where is it?** Three choices, each with a factual status line (the local Rex server is already pinned as the first box).
   - *From your other devices*: boxes already saved through the Mac or iOS app, read from the home server's host list [V `hosts.list`]. Fastest path, listed first when available.
   - *Tailscale*: machines from the local `tailscale status` [V rex-rune `tailnet::status`]. Listing is local; a machine is contacted only when chosen.
   - *SSH or address*: `user@host`, or an `https://` address. SSH uses the system's keys and config.
2. **Check.** A read-only check (hello and `server.status` only [V rex-rune `Probe`]) shows: reachable or not and why, server version and whether this client supports it, the account, session count. An unfamiliar SSH host key shows its fingerprint for explicit confirmation; a changed key is refused. Above the continue button: **"Connecting gives this app everything your account can do on this box."**
3. **Name it.** Label, monogram (unique), tint, "Connect when the app starts". Add.

After Add the box appears connected, observing only: sessions and statuses are listed, no session is attached, nothing is created or sized. Removing a box that came from the shared list asks "Remove from this device only / Remove everywhere" and defaults to this device.

## 14. Empty, loading, error, offline

| Situation | Shown |
| --- | --- |
| Rex not installed here | This Computer stays first, not connected, with "Rex isn't installed on this computer" and where to get it |
| No boxes (only with `--endpoint` given a bad address) | Centred: "Add a box to begin", "Add Remote Host…", one line on what a box is |
| Box connected, no sessions | "No sessions on forge." with **New session on forge…** (explicit creation) |
| Session selected, panes loading | Pane frames from the layout at once, headers filled, bodies blank in the terminal background; "Loading screen…" only after 400 ms. No shimmer |
| Connecting for more than 2 s | Elapsed seconds and the address; after 8 s "Details" with the last error |
| Pane is not a terminal | Header plus "This pane type is not supported yet" |
| Cannot connect | Title in words, cause, what still works, one primary action (Retry, Check host key…, Edit box…) |
| Everything offline | Sidebar as of last contact; content: "No box is reachable. Retrying studio in 8 s, forge in 20 s." |
| Inbox with nothing | "Nothing needs you." |

## 15. Destructive and shared actions

| Class | Examples | Policy |
| --- | --- | --- |
| Local only | Close window, collapse, disconnect a box, local one-pane view | Immediate, no question. Closing the app ends nothing on any box |
| Seen by other devices, reversible | Switch tab, split, new tab, zoom, rename | Immediate on explicit command; a toast names the box; Undo where it exists |
| Ends a program | Close pane or tab with a running program, close session | Immediate by default, matching Rex, with Undo close where the server supports it (API 20 [V protocol]). With Ask before closing on (7.9): dialog titled with the box: "Close tab 'tests' on studio?", lists what will end, default **Keep running**, destructive button is `button::destructive`, never the Enter default, inert 300 ms |
| Server level | Stop or install a server | Not offered |

Built: Undo close (7.9) restores the last pane, tab, or session closed from this window.

Never available from a notification, the applet, or while the box is not online. Creation is always explicit and names its target box before it runs.

## 16. Keyboard

Principles: a focused terminal receives every key except chords with **Ctrl+Shift** or **Ctrl+Alt** (and Ctrl+Tab, which legacy terminals cannot encode). Never plain Ctrl+letter (readline, vim, tmux), never Alt+letter (readline word motion, TUI menus), never Super (the compositor), never bare function keys (htop, mc), never Escape.

| Keys | Action | Collision check |
| --- | --- | --- |
| Ctrl+Shift+K | Session menu (the quick switcher grows from it) | Plain Ctrl+K is readline kill-line and nano cut, so the native Cmd+K maps to the shifted form |
| Ctrl+Shift+N | New session on the box on screen | The official client's Cmd+N |
| Ctrl+Shift+P | Command palette (built as its own list, not a switcher mode) | VS Code's and many terminals' palette chord |
| Ctrl+Shift+A | Inbox | Existing binding in `grid.rs` [V] |
| Ctrl+Shift+G | Go to the agent that has waited longest | |
| Ctrl+Alt+1…9 | Box n, last focused pane there | COSMIC defaults bind no Ctrl+Alt chord [V local defaults file]; VT switching uses Ctrl+Alt+F-keys, not digits |
| Ctrl+Shift+[ / ] | Previous / next session in sidebar order | |
| Ctrl+Tab, Ctrl+Shift+Tab | Next / previous tab across every connected box, wrapping (unfocused sessions count as one stop) | Built, matching the core's Linux default |
| Ctrl+PageDown / PageUp | Next / previous tab in the session, not wrapping | Built, matching the core's Linux default |
| Ctrl+Shift+PageDown / PageUp | Move the tab right / left (`session.move_window`) | Built, matching the core's Linux default |
| Ctrl+Shift+1…9 | Tab n, or session n while the session menu is open | Matches Rex's Go to Tab (Cmd+1…9) and cosmic-term. Plain Ctrl+digits still go to programs (Ctrl+2 is NUL, Ctrl+3 is Esc) |
| Ctrl+Alt+arrows | Focus pane in that direction, wrapping (`session.focus_direction`) | Built. Free in COSMIC defaults [V], leaving Alt+arrows to programs |
| Ctrl+Shift+T / D, Ctrl+Alt+D or Ctrl+Shift+E | New tab / split right / split down | Built (Ctrl+Alt+D matches the core) |
| Ctrl+Shift+X | Copy mode (7.6) | Built, matching the core's Linux default (⇧⌘C on macOS) |
| Ctrl+Shift+↑ / ↓ | Previous / next shell prompt | Built (requires shell prompt marks such as fish 4) |
| Shift+PageUp / PageDown | Scroll 20 lines | Built, matching the core |
| Ctrl+Shift+Space | Pane commands: opens the palette, since libcosmic's pane menu opens only on a click | Built (deviates from the core's pane menu) |
| Ctrl+Shift+Enter | Zoom pane (shared; toast says so) | Existing [V] |
| Ctrl+Shift+W | Close pane (policy in 15) | |
| Ctrl+Shift+C / V / F | Copy / paste (copied files or an image upload, 7.12) / find | Convention, paste order as Rex |
| Ctrl+Shift+R | Reconnect the focused pane's terminal stream | Built, matching the core |
| Ctrl+Shift+B | Sidebar (Left and Hybrid layouts, since Above has none) | Built |
| Ctrl+Alt+Shift+T | Reveal toolbar (7.9) | Built, matching the core's Linux default. Undo close has no shortcut since Ctrl+Shift+T is New tab |
| Ctrl+click | Open the link under the pointer (7.10) | Built, matching the core, and Ctrl alone sends nothing to programs |
| Ctrl+F6, Ctrl+Shift+F6 | Cycle regions: panes, tabs, sidebar, header, inbox | Bare F6 belongs to htop and mc |
| Ctrl+, | Settings, or bring it forward (7.13) | Built |
| Ctrl+= / - / 0 | Larger / smaller / default text size (Ctrl+Shift+- stays Ctrl+_ for programs) | Built |

Programs using the kitty keyboard protocol can see Ctrl+Shift chords; all bindings will be rebindable and "Send next key to the terminal" is a switcher command. COSMIC's own Super chords (focus, move, workspaces, Super+Q close [V]) are untouched; Super+Q needs no confirmation because closing ends nothing.

**Focus.** On window activation, focus returns to the last focused pane, never to a chrome control. Inside chrome regions Tab and arrows work as usual; Escape returns to the pane. While focus is in chrome, the pane's focus ring changes from solid accent to a dashed neutral outline and its cursor is hollow: typing will not reach a terminal, and it shows. Overlays trap focus; closing one returns focus to where it came from. Order within the window: pane grid, tab bar, sidebar, header (toggle, breadcrumb, chip, menu), inbox.

## 17. Accessibility

- **Status is shape + word + colour**, in that order of reliance:

| State | Shape (12 px, 1.5 px stroke) | Word | Colour token |
| --- | --- | --- | --- |
| Blocked | Filled diamond ◆ | Approval / Question / Sign-in / Needs input | `warning` |
| Error | Cross ✕ | Error | `destructive` |
| Done, unseen | Check ✓ | Done | `success` |
| Working | Three-quarter ring ◔, static | Working | `on_bg` at 70% |
| Idle | Small hollow circle ○ | Idle | `on_bg` at 45% |
| Link lost | Dashed ring | Paused / Reconnecting | `on_bg` at 70% |
| Disconnected | Slashed circle ⦸ | Disconnected | `on_bg` at 45% |

  Each differs in outline, so the set survives greyscale. Words appear wherever width allows and always in accessible names.
- **Contrast**: text at least 4.5:1, shapes and focus ring at least 3:1 against their container. Use the `*_text_color()` variants on containers and `on_*` on fills [V cosmic-theme]. Unfocused panes are not dimmed (it costs contrast). With `theme.is_high_contrast` [V] chips gain a 1 px border and the focus ring goes to 3 px.
- **Paused panes** use a hatch pattern and a text plate, not a colour shift alone.
- **Reduced motion**: no reduced-motion token was found in libcosmic at this revision [V by search]; provide an app setting and honour the desktop portal value if one exists [U]. When on: all durations zero, no pulse.
- **Screen reader**: enable libcosmic's `a11y` feature (off in `crates/cosmic/Cargo.toml` today because default features are disabled [V]). Buttons take `.name()` and `.description()` [V]. Names are composed by the client: "studio, api-refactor, tests: approval request, waiting 4 minutes". Program text is read after the word "says". New blocked items should be announced once; whether libcosmic exposes a live region is [U]. The terminal grid has no accessible text yet; this is a known gap, stated in Settings.
- **Targets**: at least 32 px high for pointer targets, 40 px in the sidebar and inbox; close buttons included.
- **Text**: chrome follows the desktop font and scale. The terminal font and size are their own settings on the Terminal page of Settings: the font starts as COSMIC's monospace font, and Ctrl+= / Ctrl+- zoom for one run, as cosmic-term [V].

## 18. Notifications and applet

Built as the official client does it: the rules are the core's own (rex-rune `src/app/activity.rs` and `src/app/notify`), and the settings are the Mac's Program Activity and System Notifications (the Notifications page of Settings). This replaces the earlier draft here (client-written text only, a 30 s limit and storm summaries), which the official client does not do.

| Event (live change or working/waiting program finishing, never states read on connect [V core `live`]) | Tab in front and window focused | Otherwise |
| --- | --- | --- |
| Blocked | Tab word ("Needs approval", "Question", "Needs sign-in", "Needs input") | Tab word, desktop notification (critical urgency) |
| Error | Tab word "Error" | Tab word, desktop notification (critical urgency) |
| Done, or a working program's report going away | Nothing | Tab word "Done" until the tab is seen, desktop notification |
| Working | Bottom progress bar ("Working" label only if enabled) | Same, plus notification only if enabled (off by default) |
| Program's own notification (OSC 9 / 777) | Nothing | Desktop notification with its title (or the tab name) and body, plus "session · box" |
| Bell | Nothing | Tab word "Bell" until the tab is seen, no notification |
| Box needs you (sign-in, host key, no server), after it connected earlier in this run | Banner | Banner, desktop notification (critical urgency) that opens the box |

- Tab word order matches the core: trouble, then Bell until seen, then a paused or failed progress report, then Done until seen, then opt-in Working. A tab's state is folded from all its panes: Blocked, Error, Working, Done, Idle.
- Text matches the official client: "program · word" (or tab name if unknown) as summary, with the program message and "session · box" as body. Program text uses the backend's plain text (control and bidi characters stripped, max 200 chars), NUL-stripped and markup-escaped when supported.
- One notification per tab, replaced as its state changes and closed once the tab is seen (up to 64 tracked). Program notifications are never replaced, close when their tab is seen, and are rate-limited to five per 30 s (the spec recommends rate-limiting and the core does not enforce it). A box notification closes once its problem clears or the box is viewed with the window focused.
- The only action is the default one: open that tab and raise the window with the desktop's activation token. COSMIC's service (cosmic-notifications 1.12) advertises actions and body markup [V `GetCapabilities`]. No approve, deny or close.
- A test button on the page posts one notification without a target.
- No sounds. Not built yet: the Dock-style count, and Tailscale's own notifications.

**Panel applet** (separate small binary, `cosmic::applet::run`, feature `applet` [V]): the diamond with the count, or a quiet outline when nothing waits; paused boxes add the dashed ring. Popup (`popup_container` [V]): the top of the inbox, each row with monogram and waited time; pressing a row raises the main window on that row; footer "Open cosmic-rex". It reads state from the running app over the session bus and opens no connection of its own, so it adds no client to any box. App not running: "Not running · Open".

## 19. Visual and motion specification

All values come from the active COSMIC theme; numbers below are the Standard-density, Round defaults [V cosmic-theme] and change with the desktop.

| Use | Token | Default |
| --- | --- | --- |
| Hairline gaps, shape to label | `space_xxxs` | 4 |
| Inside chips, between rows | `space_xxs` | 8 |
| Card padding, pane gap (8 in Compact) | `space_xs` | 12 |
| Sidebar and drawer padding | `space_s` | 16 |
| Dialog padding | `space_m` | 24 |
| Empty-state spacing | `space_l` | 32 |
| Monogram chip, key buttons | `radius_xs` | 4 |
| Pane cards, inbox cards, rows | `radius_s` | 8 |
| Dialogs, switcher | `radius_m` | 16 |
| Attention chip, size chip (pills) | `radius_xl` | 160 |
| Settings: sidebar rows, page tiles, key chips, samples, segmented controls | `radius_s` | 8 |
| Settings: Back/Forward pill, state tiles, Rex Server tile | `radius_xl` | 160 |

| Text | libcosmic | Size / line |
| --- | --- | --- |
| Empty-state title | `text::title3` | 24 / 36 |
| Dialog title | `text::title4` | 20 / 30 |
| Box label, card title | `text::heading` | 14 / 21 bold |
| Rows, body | `text::body` | 14 / 21 |
| Section labels | `text::caption_heading` | 12 / 17 semibold |
| Paths, times, chips | `text::caption` | 12 / 17 |
| Program text, excerpts | `text::monotext` | 14 / 20 |

Colour roles: window `background`, sidebar and drawer `primary` container, cards and rows `primary` component, pane surround `background`, and terminal colors from the server (in the theme declared by this app, section 7.7) without tinting. Any theme other than COSMIC rebuilds all of these roles from its own palette. Accent only for keyboard location (focus ring 2 px, selected session pill, primary buttons). `warning`, `destructive`, `success` only for agent and link state. Box tints are six fixed values outside the theme, used on 20 × 20 chips and 2 px rules only.

Fixed sizes: sidebar 280 (libcosmic's), drawer 344 (libcosmic's [V]), pane header 28, tab bar 40, status shape 12, monogram chip 20 × 20 with 11 px semibold caps, focus ring 2.

Depth: three planes only. Ground (terminal cards on background), side surfaces (sidebar, drawer), overlays (switcher, dialogs, popovers) with the theme's shadow and a 40% scrim. The app adds no blur or translucency of its own: windows are frosted only when COSMIC's frosted glass is enabled (the target is a modest integrated GPU).

Motion:

| What | Duration | Curve |
| --- | --- | --- |
| Hover, press, focus ring | 100 ms | linear |
| Popover, switcher, dialog in/out (opacity, 8 px rise) | 150 ms | `anim::smootherstep` [V] |
| Sidebar and drawer slide | 200 ms (matches libcosmic toggler [V]) | smootherstep |
| Identity outline on box change | 600 ms hold, 150 ms fade | |
| Toast | 5 s (`toaster` Short [V]); 15 s when it carries Undo | |

Terminal content never animates. Nothing loops: the working shape is static, because a spinner would force continuous redraws on every visible row. The window repaints only on a backend wake or input, as today [V `main.rs`].
