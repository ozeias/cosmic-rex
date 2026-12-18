# cosmic-rex

An unofficial [Rex](https://www.superlogical.com/rex) client for the COSMIC desktop, in Rust with libcosmic. Work in progress. Not affiliated with Superlogical or System76.

![Demo window: boxes and their sessions in the sidebar, tabs in the title bar, and two split terminals with their pane buttons](docs/images/demo.png)

## What it does

- **Settings pages.** Open any settings page from the View menu in the right-hand drawer. Changes apply immediately and are saved between runs.
  - **Notifications…** configures tab activity labels and which events send desktop notifications (Blocked, Error, Done, terminal notifications, and machines needing attention by default, plus optional Working), with a test button.
  - **Server…** shows the local Rex server's uptime, session count, version, API revision, listener address (with a copy button), and Tailscale status.
  - **Interface…** switches between **Above** (default, everything in the title bar) and **Left** (adds a sidebar) toolbar layouts, sets the toolbar behavior (see **Toolbar** below), and toggles Ctrl+J / Ctrl+K navigation in the session menu. Its Tab icons section sets how many program icons each tab shows (0 to 5, default 3, stacked as on macOS) and which are rendered in color (Always by default, Active pane, Active tab, or Never). Its Closing tabs section sets whether closing asks first, what closing a session's last tab does, and how long Undo close can restore a closed item. Its Panes sections match Rex's options: Comfortable cards or Compact edge-to-edge panes, Automatic/Always/On hover/Hidden headers, horizontal and vertical padding, extending edge cell colors into padding (Ghostty's rule), active pane outline and opacity, inactive pane opacity, background opacity (optionally for program-colored cells too, showing the desktop through when COSMIC's frosted glass is enabled for windows), and focus follows mouse.
  - **Themes…** picks separate light and dark themes that switch automatically with COSMIC. See **Themes** below.
  - **Terminal…** sets the terminal font, font size (in points, matching Ghostty's `font-size`) and style, font weight (100 to 900, for variable fonts), line height, character spacing, ligatures (off by default, matching Rex), bold/italic rendering, minimum contrast, and Keep program backgrounds (off by default, matching Rex: draws an OSC 11 background set by a program instead of blending it into the app surface). Defaults to COSMIC's system monospace font, with a toggle to show non-monospace fonts. Larger and Smaller text zoom for the current run only, and Default text size resets to the saved size. Its Cursor section configures cursor style, overriding program cursor shapes, bar and underline cursor thickness (0.5 to 3 px, 1 px by default matching Rex), rounded cursor, and blinking. Its Selection section toggles Copy on selection and the copy animation (both on by default), configures selection colors, and toggles rounded corners.
  - **Remote Hosts…** lists every machine and its status, with controls to edit, set up SSH keys, connect or disconnect, reorder, remove, or add a host. Editing a machine also sets its default shell for new sessions, tabs, and splits, and its default folder (an absolute path where new sessions start, or empty for the server's default). Tabs and splits start in their pane's folder.
  - **Keyboard shortcuts…** lists every shortcut.
- **Session menu.** Click the session name in the title bar (or press Ctrl+Shift+K) to see sessions across all machines in one list. Type to filter, move the highlight with arrow keys or Ctrl+J / Ctrl+K, and press Enter to open it or create a new session. Each machine's heading shows its connection status and a new session button, and clicking the name opens its page. Right-click the title-bar session name to rename, move, or close it. The app reopens your last session on launch.
- **Command palette.** Press Ctrl+Shift+P to search and run any available action (sessions, tabs, panes, text size, inbox, activity, settings pages, toolbar layout, and adding a host) along with its shortcut. Filter by matching all typed words, navigate with arrow keys or Ctrl+J / Ctrl+K, and press Enter to run. It also lists server actions from the box's Rex config (such as `~/.config/rex/` actions like "Open Project…") and displays any pick list or text prompt they ask inline. Remote actions that ask this computer to run a local command are not supported yet.
- **Tabs and splits.** Tabs sit in the title bar and have their own menu for renaming and closing. A tab nobody named shows the title of its pane's program, as in Rex. In a narrow window, tabs narrow together and then scroll, and below 1100 px wide the drawer overlays the panes instead of squeezing them (minimum window size 640 by 480). Tabs also display status labels when a program needs input, fails, pauses, or finishes (keeping "Done" until viewed) along with a bottom progress bar. Each pane has buttons to split right or down, zoom, and close, and a right-click menu with copy, paste, select all, and clear. Closing a pane, tab, or session takes effect immediately, matching Rex, and Undo close can restore it (enable Ask before closing on the Interface page to confirm first). You can also move a tab to the previous or next session on the same box from the tab menu or command palette (API 22+).
- **Program icons.** Tabs show a stack of program tiles matching Rex on macOS (focused pane in front), pane headers and inbox cards show the program's glyph, and the session menu and sidebar show a full-color tile per session, matched the same way as Rex (by program name, then script path, then executable, falling back to Shell). Marks come from [Simple Icons](https://simpleicons.org) v16.41.0 (CC0, plus credited MIT, CC BY, and CC BY-SA marks such as Rust, Git, and Neovim in [docs/licenses/simple-icons.txt](docs/licenses/simple-icons.txt)). `lazygit`, `gitui`, and `tig` show a custom Git Changes icon, while programs without a usable mark, such as Codex, Antigravity, or Emacs (GPL mark), show Shell. Rex's own icon set belongs to Superlogical and is not used, and each mark remains its owner's trademark.
- **Undo close.** Undo close in the command palette restores the last pane, tab, or session closed from this window, held for 1 minute by default (Off, 1, 5, or 10 minutes on the Interface page, while servers before API 33 always hold closes for 1 minute). Setting it to Off makes closes immediate. It has no shortcut since Ctrl+Shift+T opens a new tab.
- **Closing the last tab.** By default, closing a session's last tab closes the session too (Undo close can restore it), and the session also closes when its last program exits while focused or when its only tab moves to another session. Keep session (the core's default) leaves it open with no tabs and shows a New tab button.
- **Session links.** Copy session link (session menu) and Copy tab link (tab menu) copy a `rex://session` link in Rex's format, naming the box's address without any password. Opening one (from a browser or via `cosmic-rex 'rex://session?...'`) opens that session or tab on the matching saved box, connecting it first if needed. Links never add a box, pairing links are refused, and `rex://` links printed in a terminal never open (matching rex-rune) so a program cannot navigate this window. A plain launch or link reuses the existing window (`COSMIC_SINGLE_INSTANCE=0` disables this), while `--demo`, `--endpoint`, and other flags still start a separate window.
- **Open at login.** A switch on the Interface page (Startup) writes this app's XDG autostart entry, and turning it off marks the entry hidden instead of deleting it.
- **Next session.** When the active session closes (locally or from another device), the next session on the same box opens, falling back to the previous one or the box's new-session screen.
- **Clickable links.** Hold Ctrl over a web or mail URL (`https://`, `http://`, `ftp://`, `mailto:`) or an OSC 8 hyperlink to underline it and show a pointer cursor. After a brief hover, a tooltip shows the destination URL. Ctrl+click opens it with `xdg-open`, even in programs that capture the mouse. Soft-wrapped URLs are detected across lines, and trailing punctuation or unmatched closing brackets are excluded. Other schemes, including `file:` and `ssh:`, never open.
- **Toolbar.** Toolbar behavior on the Interface page can be **Always show** (default), **Show on hover**, or **Hidden**. When the toolbar row is hidden, panes fill the window. **Show on hover** floats the toolbar over the panes when resting on the top edge and hides it shortly after leaving, without resizing terminals, and keeps it visible while a menu is open. **Reveal toolbar** (`Ctrl+Alt+Shift+T` or the command palette) toggles the floating toolbar in either mode so the window can still be moved, closed, or controlled. Since COSMIC can only hide the entire title bar, the floating toolbar includes the window buttons and supports dragging.
- **Desktop notifications.** When a program in a background or unfocused tab waits for input, fails, or finishes, a notification shows the program, its message, and its session and machine. Each tab keeps at most one notification, updated in place and cleared when you view the tab. Clicking it focuses that tab. Pre-existing states on connect never trigger notifications. Programs can also send OSC 9 or OSC 777 notifications (rate-limited to five per 30 s). These are never replaced and clear when you view their tab. A bell in an unseen tab marks it "Bell" without posting a notification. A machine that connected earlier in the session and then needs attention (sign-in, host key, or no Rex server) sends one notification that opens its page.
- **Automatic pane sizing.** While the window is focused, visible panes automatically take this window's size whenever it comes forward or switches tabs or sessions. Typing into a pane sized by another device claims it too, while another device that takes a pane back keeps it until this window next comes forward.
- **Select and copy** on this client's own copy of the screen, so nothing reaches the program. Programs that ask for the mouse get it unless Shift is held. Releasing the pointer copies selected text to the clipboard (Copy on selection) and to the primary selection for middle-click paste, confirmed by a brief highlight sweep. Programs can copy via OSC 52 (matching Rex and Ghostty) from the focused pane while this window is focused, and can never read the clipboard.
- **Drop and paste files.** Drop files from a file manager onto a pane, matching Rex. The hovered pane shows an accent outline and takes focus on drop. The Rex server stores the files on its machine (under `~/.local/state/rex/uploads/`) and pastes their stored paths into the pane. Ctrl+Shift+V follows Rex's order: copied files upload the same way, otherwise text pastes, otherwise a copied image uploads as `clipboard.png` (or `.jpg`, `.webp`, and so on). Only regular files are accepted (up to 100 per drop and images up to 64 MB), and dropping a folder fails the whole batch with the error shown above the panes. Uploads are ignored on non-live panes, while a dialog or popup is open, and in copy mode. On this computer's own Rex server, the files are already on disk where its programs run, so their original paths are pasted directly (shell-quoted, including folders) instead of uploading copies. Local shells behave the same way and do not accept pasted images.
- **Copy mode.** Press Ctrl+Shift+X to navigate a pane's screen and scrollback with the keyboard using Rex's bindings: `h j k l` and arrows, `w b e`, `0 ^ $`, `H M L`, `gg`/`G` (with optional line counts), Ctrl+U/D/B/F, and repeat counts. Use `v`, `V`, and Ctrl+V for character, line, or block selection, `o` to swap ends, `y` or Enter to copy a selection, and `yy` or `Y` to copy lines. `/` and `?` open the find bar to search down or up, Enter jumps to the match, and `n`/`N` step matches. Press `q`, Escape, or click a pane to exit. The pane header shows a "copy" badge with any pending mode or count, and no keystrokes reach the program.
- **Find in the terminal.** Press Ctrl+Shift+F to search a pane's screen and scrollback using libghostty's search. A corner bar shows the match position ("3/12"), Enter and Shift+Enter step through older and newer matches while scrolling to each one, and Escape closes it. The bar automatically moves to another corner if it would cover the selected match. Find next and Find previous in the command palette reopen the last query for that pane. Search runs locally on this client's screen copy without sending anything to the server.
- **One inbox for agents.** Questions, approvals, errors, and finished runs from every box, grouped by what they need. The tray button in the title bar opens it and shows how many need attention.

  ![The inbox beside a terminal: a question, an approval, an error and a finished run](docs/images/inbox.png)

- **Answer from the inbox.** An answer sheet shows what the program said and the end of its screen, with buttons for the keys it expects or a typed reply. It is sent once, and only if the question is still the same one.
- **Activity.** The eye button in the title bar matches Rex on macOS, listing every tab across connected boxes whose program reports a status: needs you, error, working, done, and idle (newest first), showing each tab's program tile, session, elapsed time, and message. Type to filter, navigate with arrow keys, and press Enter or click to open the tab. The filter button on the left of the search field opens Rex's saved options: All Hosts or Online Hosts, per-machine checkboxes, Show Idle Processes (programs explicitly reporting idle, such as `dzo`, on by default), and Group by Session or Group by Priority.

  ![An answer sheet for an agent's question, with key buttons and a reply field](docs/images/answer.png)

- **This Computer comes first.** Your local Rex server is always listed first so the app opens straight to its sessions. If it isn't running, the app starts it with `rex server start` (or tells you if Rex isn't installed). It can be renamed but not removed. Add other machines with **Add Remote Host…**.
- **Your tailnet's machines** are listed when adding a box, from the local `tailscale` command. Choosing one fills in `ssh://name.tailnet.ts.net`: plain SSH with your own keys over the tailnet, never `tailscale ssh`. A machine running Tailscale SSH is marked, since it answers port 22 there instead of sshd.
- **SSH keys** for any `ssh://` box (SSH key… on the Remote Hosts page): make a key, install it with `ssh-copy-id`, check that it logs in with passwords refused, and then turn off password login on that machine. Anything that asks for a passphrase, a password or sudo runs in a terminal in this app, so the app never sees it. Turning passwords off writes `/etc/ssh/sshd_config.d/00-cosmic-rex-keys-only.conf`, which sshd checks before reloading. It is only offered after the key check passes.
- **Setup when a box won't connect.** The session menu (and the sidebar) says why ("! key", "! host key", "! no Rex server"), and the box's page offers the fix: the SSH key sheet, comparing and trusting a host key, starting Rex once where it is installed, or `rex server install` in a terminal here. None of these run unless chosen. A changed host key is never accepted from here. A refused login stops retrying, so the box isn't hit with failed logins (and fail2ban doesn't ban you), until you try again.
- **Passphrase keys:** the key sheet notices a key the SSH agent doesn't hold, which connections can't use, and offers `ssh-add` in a terminal.
- **Local echo** draws typing before the server confirms it, underlined until it does.
- **Minimum contrast,** as in Ghostty: Improve text contrast on the Terminal page moves text that is too close to its background toward black or white until it reaches 3:1, 4.5:1 or 7:1, keeping its hue. Box-drawing, block, and Powerline characters keep their colors, as in Ghostty, so split lines and borders that programs such as nvim draw close to the background stay subtle. It is saved between runs.
- **Nerd Font icons** in prompts and status lines draw without installing anything: the app bundles Symbols Nerd Font Mono ([MIT](docs/licenses/nerd-fonts.txt), v3.4.0) and fits each icon cleanly inside one cell, matching Ghostty. Emoji render in color from the system's color emoji font (such as Noto Color Emoji), sized to fit their cells.
- **Drawn lines and graphs.** Box drawing, block elements, Braille, Powerline separators, and kitty branch-drawing characters (used by lazygit's commit graph) are drawn as pixel-aligned vector shapes rather than font glyphs. Lines meet cleanly across cell boundaries at the font's underline thickness so lazygit, btop, and Neovim panels render sharply.
- **Themes.** The Themes page offers separate Light Mode and Dark Mode theme card rows (previewing foreground, selection, cursor, and ANSI colors). **Follow server** is the default for both, matching the official client: panes keep the server's colors (Ghostty's), blended onto the app surface when both are dark or both are light. **Rex default colors** resets this app's panes to those defaults, and **COSMIC** pairs Ghostty's colors (dark) or Rex's Merino Light (light) with the desktop theme's card color. Rex's 50+ built-in themes and imported Ghostty theme files are available too. **Use extended theme palette** (on by default per appearance, matching Rex) generates colors 16 to 255 from the theme's own colors using Ghostty's algorithm, while Follow server and Rex default colors keep the server's. **Import…** imports a Ghostty theme file into the matching appearance, **Remove…** under an imported theme deletes it (reverting any appearance using it to Follow server), and installed Ghostty themes can be searched and imported in one click (with the theme from your Ghostty config listed first). Choosing a theme updates both app chrome and terminals via `terminal.set_theme` on owned, unclaimed, new, and reconnected panes (panes owned by another device keep that device's theme), plus local selection and cursor-text colors.

### Keys

| Keys | Does |
| --- | --- |
| Ctrl+Shift+T | New tab |
| Ctrl+PageDown / Ctrl+PageUp | Next / previous tab in the session |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab across every connected machine (another session counts as one stop) |
| Ctrl+Shift+PageDown / Ctrl+Shift+PageUp | Move the tab right / left |
| Ctrl+Shift+D / Ctrl+Alt+D (or Ctrl+Shift+E) | Split right / down |
| Ctrl+Alt+arrows | Focus the pane on that side |
| Ctrl+Shift+Enter | Zoom or restore the pane |
| Ctrl+Shift+W | Close the pane |
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste (copied files or an image upload, as when dropped) |
| Ctrl+Shift+X | Copy mode |
| Ctrl+Shift+F | Find in the pane (Enter / Shift+Enter: older / newer match, Escape closes) |
| Ctrl+Shift+↑ / Ctrl+Shift+↓ | Previous / next shell prompt (needs a shell that marks its prompts, such as fish 4) |
| Shift+PageUp / Shift+PageDown | Scroll 20 lines up / down |
| Ctrl+Shift+R | Reconnect the pane's terminal stream |
| Ctrl+Shift+Space | Command palette, for the pane's commands |
| Ctrl+Shift+A | Open or close the inbox |
| Ctrl+Shift+K | Open or close the session menu |
| Ctrl+Shift+P | Open or close the command palette |
| Ctrl+Shift+1…9 | Go to tab 1 to 9 (or session 1 to 9 when the session menu is open) |
| ↑ / ↓, Ctrl+J / Ctrl+K | Move selection in the session menu, palette, or Activity list (Enter opens or runs it) |
| Ctrl+Shift+N | New session on the active machine |
| Ctrl+= / Ctrl+- / Ctrl+0 | Larger / smaller / default text size (also in the View menu) |
| Ctrl+, | Terminal settings |
| Ctrl+Shift+B | Show or hide the sidebar (Left layout) |
| Ctrl+Alt+Shift+T | Toggle the floating toolbar when its row is hidden |
| Ctrl+click | Open the link under the pointer |

## Built on rex-rune

The core is [rex-rune](https://github.com/shuv1337/rex-rune) (MIT, Copyright 2026 shuv): protocol, SSH and Tailscale, reconnection, and terminal state. It is used unmodified as a git dependency at one revision. The frontend, typing path, local shells, and box model here are new, while some small pieces (such as key naming) are adapted from it and the program icon matching tables are ported from it into `crates/cosmic/src/icons.rs`. Its license is in [docs/licenses](docs/licenses/rex-rune.txt).

Only `crates/backend` talks to rex-rune, through a small API of its own, so a change upstream is absorbed there and never reaches the UI. Its contract tests build the core's models from server JSON, so an upgrade that changes parsing, layout or status handling fails the tests instead of shipping.

To take a new rex-rune:

    scripts/update-backend.sh          # upstream's newest master
    scripts/update-backend.sh <sha>    # or a chosen revision

    scripts/update-backend.sh --check  # only say whether upstream moved

It moves every pin together (rex-rune and the `rexrs` and `ghostty-vt` it patches), prints the upstream compare link, warns if upstream changed its own pins, then runs clippy and all tests. If they fail, the old pins are put back. If they pass, review the compare link, run the live test against a throwaway session, and commit `Cargo.toml` and `Cargo.lock`. To try a patched core, point those three entries in the root `Cargo.toml` at a fork.

To update bundled program icons from a new [Simple Icons](https://simpleicons.org) release:

    mise run icons:update            # latest release
    mise run icons:update 16.41.0    # specific version

It downloads the package from the npm registry (requires curl and jq), verifies its sha512 checksum, and runs `cargo run -p xtask -- simple-icons`, regenerating `crates/cosmic/src/icons/simple.rs` and `docs/licenses/simple-icons.txt` while aborting if a mark carries an incompatible license. Without mise, run `bash scripts/update-icons.sh`. Then run the tests, review the diff, and commit both files. The program-to-mark mapping lives at the top of `crates/xtask/src/main.rs`. Regular builds and packaging always use the committed files.

## Install

Pop!_OS and Ubuntu 24.04 or later: download `cosmic-rex_*_amd64.deb` from the [latest release](https://github.com/ShaneBreazeale/cosmic-rex/releases), then

    sudo apt install ./cosmic-rex_*_amd64.deb

Arch Linux and CachyOS: build and install from the latest commit:

    cd packaging/arch && makepkg -si

To test uncommitted changes, run `COSMIC_REX_DEV=1 makepkg -sif` to build from the working tree (version ends in `.dev`).

Other distributions: the release's `cosmic-rex-*-x86_64-linux.tar.gz` holds the binary; run `cosmic-rex` from it.

There is no Flatpak. A terminal runs your shells, ssh and tailscale on the host, so a sandbox would have to be opened all the way and would protect nothing.

## Build

Requires Rust 1.99+, Zig 0.17.1 on `PATH`, and `libxkbcommon-dev` on Pop!_OS/Ubuntu. Run `scripts/fetch-zig.sh` to fetch Zig into `.toolchain/zig` and add it to `PATH`, or use [mise](https://mise.jdx.dev) (`mise install` for the toolchain, `mise run install:arch` to build and install the Arch package, `mise run install:arch:dev` to include uncommitted changes).

    cargo run --release                # your saved boxes
    cargo run --release -- --demo      # no server needed (--stress times drawing)
    cargo run --release -- --endpoint local   # this computer's shells, for this run only

The screenshots come from the demo: `cargo run --release -- --demo [--inbox | --activity | --ask | --palette | --question | --find | --copy | --glyphs | --page interface|themes|terminal] [--theme rex/rose-pine] [--compact] [--headers auto|always|hover|hidden] [--url] [--toolbar always|hover|hidden] [--reveal] [--size 640x480] --bench 4 --screenshot shot.ppm`. The offscreen capture can miss some title-bar text (such as tab labels and the inbox count), so check the title bar on screen.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/design](docs/design).
