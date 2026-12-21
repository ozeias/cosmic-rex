# Security audit

December 2026, audited at rex-rune `b38f257b` (then `f0147521`, `7262bd8f`, `51b16e1a`, and `90785659`) and libcosmic `009fb9d4` (then `3df407f4` and `b126d48f`). Covered this repo's code, the pinned core (rex-rune, rexrs, ghostty-vt, ghostty-vt-sys), all build scripts and git dependencies, the Zig download, and CI.

Nothing malicious or tampered with was found, and there are no argument injection, shell injection, or host-key bypass issues. The medium bug found in the core was fixed in rex-rune `f0147521`, and all core upgrades since are reviewed below (see "Core upgrade review").

## Re-run

```sh
cargo audit                 # RustSec advisories over Cargo.lock
cargo deny check            # advisories, licenses, bans and sources (deny.toml)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
shellcheck scripts/*.sh
```

`deny.toml` lists each accepted advisory and why. Unmaintained and unsound crates fail anywhere in the dependency graph, so new ones will break the check until fixed or explicitly allowed.

CI runs both tools on every push and pull request in the `deps` job of `.github/workflows/ci.yml` (`cargo-deny` 0.22.3 and `cargo-audit` 0.23.0, matching `mise.toml`). `cargo deny` checks the Linux target graph, while `cargo audit` checks all of `Cargo.lock` for vulnerabilities. Its unmaintained warnings for `zvariant` 5, `zbus_names` 4, and `chrono` refer to unused entries in `Cargo.lock` (`cargo tree --target all -e all -i` finds no path), and `paste` is only compiled on macOS (Metal), which is why `deny.toml` does not list them. Mark the `deps` job as required in branch protection to block merges on failure.

## Findings

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | Medium | Remote panes never drain Ghostty's event queue (rex-rune `src/terminal.rs`, `TerminalStream::feed`). Every bell, title, query reply, and clipboard write is queued forever, so noisy output (`yes $'\a'`, repeated OSC 52) can exhaust memory. | Fixed: rex-rune `f0147521` (from `9dcb992`, "Bound terminal events") drains events every 4 KiB of output and after each resize, denies clipboard writes, and turns off size reports. |
| 2 | Medium | `serde_json` 1.0.154 had RUSTSEC-2026-0650 (stack overflow on untrusted JSON), -0649, and -0659, plus five yanked crates in `Cargo.lock`. | Fixed: updated `serde_json` to 1.0.157 and replaced yanked crates in `Cargo.lock` (`ab_glyph` 0.2.33, `owned_ttf_parser` 0.25.3). |
| 3 | Medium | The release build job exposed a `contents: write` token to all build scripts, Zig, and tag-pinned actions, and checkout persisted credentials in `.git/config`. | Fixed: the build job runs read-only with no token, no cache, and `persist-credentials: false`. A separate publish job verifies `.sha256` files and only runs `gh`. |
| 4 | Medium (CI) / low | GitHub Actions were pinned by mutable tag/branch, and CI ran `cargo clippy` / `cargo test` without `--locked`. | Fixed: pinned actions by commit SHA and added `--locked` everywhere. |
| 5 | Low to medium | The plaintext `http` check could be bypassed with `http://example.com\.ts.net:7297`, which passed as a tailnet host even though the core's URL parser connects to `example.com` in cleartext. | Fixed: `boxes.rs` validates hosts using `url::Url` (same parser as the core). Added regression test. |
| 6 | Low | `ssh://` users and hosts allowed shell metacharacters (`ssh://$(cmd)@box`), which OpenSSH < 9.6 could pass to `ProxyCommand`, `LocalCommand`, or `Match exec` via `%h`/`%r`/`%u` (CVE-2023-51385). | Fixed: restricted hosts to `[A-Za-z0-9._:%-]` and users to `[A-Za-z0-9._@+-]` on box creation and before any key or setup step. Added regression test. |
| 7 | Low | `plain()` allowed some invisible characters through (soft hyphen, Unicode tag characters `U+E0000` block, `U+206A..206F`, Hangul fillers, and other format characters). | Fixed: dropped all Unicode `Cf` format characters, line/paragraph separators, and Hangul fillers. Added regression test. |
| 8 | Low | The "keys only" setup script ran `sshd -T` without connection parameters, which ignores `Match` blocks that could still allow password logins. | Fixed: the script now warns when `Match` blocks exist in `sshd` config. |
| 9 | Low | Unknown prompt kinds could be answered from the inbox, even if they were a password prompt under a new name. | Fixed: only `permission`, `question`, and empty kinds can be answered in the inbox. Others must be answered in the terminal. Added regression test. |
| 10 | Low | `RUST_LOG=trace` or `debug` caused tungstenite to log full websocket messages (tokens, data tickets, keystrokes, screens). | Fixed: capped `tungstenite` and `tokio_tungstenite` at `warn`. Explicitly targeting a submodule (like `tungstenite::protocol=trace`) still works if requested. |
| 11 | Low | Newly created config directories used the default mode (usually `0755`). | Fixed: new config directories are created with mode `0700`. `boxes.json` was already written atomically with mode `0600`. |
| 12 | Info | `crates/cosmic` had no `unsafe` code but did not enforce `#![forbid(unsafe_code)]`. | Fixed: added `#![forbid(unsafe_code)]`, matching `crates/backend`. |

## Accepted risks

- **Unsound or unmaintained crates under libcosmic:** `lru` 0.16 (RUSTSEC-2026-0253, unsound only if a key's `Hash` or `Eq` panics), `memmap2` 0.8 (RUSTSEC-2026-0186, maps the compositor's keymap), and unmaintained `basic-toml`, `rustybuzz`, and `ttf-parser`. None parse remote input. Still present at libcosmic `b126d48f`. Revisit when upgrading libcosmic.
- **Plain `http` to 100.64.0.0/10:** This range covers both Tailscale and carrier-grade NAT, so off a tailnet traffic can cross an ISP network in cleartext. The app cannot tell them apart. Use `https://` or `ssh://` to avoid this.
- **Interrupted "keys only" step:** If the SSH session drops between writing the config file and running `sshd -t`, the file remains on disk. Its contents are static and valid, and key login is verified beforehand.
- **Pasting without bracketed paste:** In a local shell without bracketed paste enabled, newlines act as Enter (standard terminal behavior). Control characters are still stripped.

## Core upgrade review (rex-rune `b38f257b` to `f0147521`)

86 commits. Most of the diff is in the bundled UI toolkit (`vendor/rune`), which this app does not build. In the code we do build:

- **Unchanged:** `ghostty-vt` and `ghostty-vt-sys` (same `libghostty-vt` build and Zig 0.17.1), `tokio-tungstenite` 0.30, TLS setup, SSH options, endpoint parsing, host-key handling, and remote-control refusal (`perform::receive`). No build scripts or vendored manifests changed, and `Cargo.lock` added no new crates.
- **SSH:** Trimming `ssh` stderr now slices on a character boundary to avoid panics. Other SSH changes are test-only.
- **API:** The core speaks API revision 37 and negotiates down to 31 with `rex 1.0.1`.
- **Commands:** Taking pane size still uses explicit `OwnMode::Take`. Closes keep the previous behavior (server default undo window, no connection pinning, dropped while disconnected).
- **New model state:** None grows unboundedly under our usage. `session_close_checks` only populates on `CheckEmptySession` (never sent here), and `local_tabs` tracks one entry per open session.
- **Live test:** `examples/live.rs` passes against `rex 1.0.1`. It runs its throwaway session in `/bin/bash` and skips the local-echo check on links under 25 ms (where local echo is off by design).

Upstream `libghostty-vt` has tagged `vt-1.1.0` and crates.io has `ghostty-vt` 0.9.0 (`libghostty-vt` 1.0.1), but neither can be bumped independently because `rex-rune` pins `ghostty-vt = "=0.8.0"` and relies on a custom image iterator in its patched copy. Similarly, `a10y/rexrs` has newer commits (`a1210c6`), but `rex-rune` depends on its own copy regenerated for API 37 (Rex 1.0.2-preview.1), so both stay patched to `rex-rune`.

## Core upgrade review (rex-rune `f0147521` to `7262bd8f`)

26 commits, alongside libcosmic `009fb9d4` to `3df407f4` and a `cargo update`. With default features off we compile all of rex-rune's `src/` except `src/app`. Most of this diff is in `src/app` and `vendor/rune`, which we do not build.

- **Unchanged:** `build.rs`, `vendor/ghostty-vt` and `ghostty-vt-sys` 0.8.0 (same checksum and Zig 0.17.1), `tokio-tungstenite` 0.30, TLS setup (`ring` is installed as the provider before every connection, `transport.rs:79`), endpoint parsing, remote-control refusal (`perform::receive`), uploads, and the hand-written `rexrs` protocol code. The event draining from finding 1 is intact.
- **SSH (`f1582f5`, Rex-only gateways):** A new first probe runs the fixed command `rex server status --json --autostart=false` through the same `run()`, which keeps `BatchMode=yes`, `StrictHostKeyChecking=yes`, and `--` before the destination. The socket it accepts must be an absolute path with no `:`, whitespace, or control characters. The tunnel retries once with `-N` only when the gateway refuses the command. Host-key checks changed in tests only.
- **API:** The core advertises revisions 0 to 41 and still negotiates 31 with `rex 1.0.1`. The regenerated `rexrs` adds schema fields only (audio, device policy, and `program_path`, which the core ignores), leaving framing and limits unchanged.
- **Commands:** Close behavior is unchanged. The core now treats 0 seconds as "no undo hold" and caps holds at 600. We send 60, 300, or 600, or a plain request when Undo Close is off.
- **New model state:** Keymap merge maps are populated only from `HostCommand::MergedKeymap`, which we never send. Pending tab changes store attached session IDs only and are cleared.
- **Updater:** `src/update.rs` and `ureq` are compiled but never called from our code.
- **Dependencies:** `ureq` 3.6 switches its `rustls` feature to `aws-lc-rs`, which adds `aws-lc-rs`, `aws-lc-sys` (bundled C built with `cc`, no network or CMake needed), `cmake`, and `dunce`. `zbus` 6.6 adds `zocket`. Connections still use `ring`. `cargo deny check` passes and `cargo audit` shows the same allowed warnings as before.
- **Live test:** `examples/live.rs` passes (86 checks) against `rex 1.0.1`.
- **Lifecycle (not security):** A `-N` gateway forward no longer ends when its stdin closes. The core's `shut_down_hosts` interrupts it, but this app exits through `wait_for_hosts` only, so a stalled gateway worker can leave `ssh -N` running after exit. Its socket sits in a private per-process directory that the next launch cleans up.

## Core upgrade review (rex-rune `7262bd8f` to `51b16e1a`)

35 commits, 0.20.1 to 0.23.0. We still compile everything except `src/app` and `vendor/rune`.

- **Unchanged:** `build.rs`, `vendor/ghostty-vt`, `vendor/rexrs`, the TLS setup, the remote-control refusal, uploads, and the event draining from finding 1. `Cargo.lock` changes only the rex-rune git sources and version. `cargo deny check` passes.
- **API changes:** `spawn_with_prompts` takes a `DialContext`. We pass `DialContext::direct()`, which never relays through this computer's Tailscale (API 32). `links::Link` now carries a `Target`, and we keep only `Target::Url`, so file and app links still never open.
- **New paths we never start:** pairing writes, port forwards (`ssh -L`), the tailnet relay, and the relay of this computer's actions. Each runs only on a `HostCommand` we never send. Pairing adds a read-only `server.status` refresh.
- **`client_call_requested`:** the core now answers each one immediately. Any call not initiated by a running action of ours is refused (`relay::stray`), so nothing is relayed.
- **SSH:** a tunnel now holds with the fixed `sh -c 'exec cat'`, so a login shell alias cannot replace `cat`. `BatchMode=yes`, `StrictHostKeyChecking=yes`, and `--` are kept.
- **Live test:** `examples/live.rs` passes (93 checks) against `rex 1.0.1`.

## Core upgrade review (rex-rune `51b16e1a` to `90785659`)

12 commits, 0.23.0 to 0.23.1, reviewed before moving the pin. We still compile everything except `src/app` and `vendor/rune`, and the changed files we build are `connection.rs`, `connection/auto_close.rs`, `connection/session_close.rs`, `transport.rs`, `terminal.rs`, `terminal/graphics.rs`, and three settings files.

- **Unchanged:** `build.rs`, `vendor/ghostty-vt`, `vendor/rexrs`, `src/bin`, the TLS setup, remote-control refusal, uploads, and the event draining from finding 1. Upstream `Cargo.lock` moves only `url` 2.5.9, `form_urlencoded` 1.2.3, and `serde_json` 1.0.157 (RUSTSEC-2026-0592, -0649, -0650, -0659), which our lock already had, so ours changes only the rex-rune git sources. No new crates. `cargo deny check` passes and `cargo audit` shows the same 10 allowed warnings.
- **Pre-dialed data socket (`transport.rs`):** a switch to an unattached session dials one `/api/data` socket ahead through `socket_via` (same TLS and relay rules). It is reused only for the same endpoint within 5 s, and dropped immediately on disconnect, epoch change, or a failed switch. The data handshake and ticket check are unchanged, so nothing is granted before HELLO.
- **Switch bring-up (`bring_up`):** pipelines `session.own_block` (only when `Navigate.claim`), theme declarations, and `data.connect` tickets for panes a switch opens. Tickets stay in memory per block, are taken once, expire at the server's `expires_in_ms`, and are cleared on disconnect. Matching rex-rune's UI, we send `claim: true` only while the window is focused and the tab has not been claimed yet in this focus period, passing our focus generation (which the core re-checks right before claiming) and, for a lone pane, this window's measured grid and cell size. Nothing else is claimed until the core answers the switch, leaving the outgoing tab alone. An unfocused window claims and sizes nothing, as before.
- **Auto-close (`auto_close.rs`):** tracks only a session created by this connection with `NewSession.disposable` (rex-rune's `-e` launch), which we never set. Even then, the core only surfaces one close request to the UI after `session.list_blocks` confirms it is empty and never closes anything itself.
- **Kitty images (`graphics.rs`, `terminal.rs`):** a byte scanner for chunked `ESC _ G` transmissions with control data capped at 256 bytes and no `unsafe`. It holds rendering for at most 250 ms per image and 1 s continuously, so a program can slow only its own pane.
- **Settings:** new blur and scroll values are clamped when read. We do not read rex-rune's settings file.
- **New queue:** every `HostCommand::Claim` (sent on focus, switches, and typing into a pane sized elsewhere) now pushes a `ClaimResult` onto `HostModel::claim_results` for the core's UI. `Remote::snapshot` clears `claim_results`, and `Remote::claims` drains `bring_up_claimed` into `Claims` (for the current epoch and focus generation, preventing duplicate claims), matching the other queues from finding 1 so they cannot grow on long-lived connections (covered by `claim_outcomes_the_core_queues_for_its_own_ui_never_pile_up` and `a_switch_in_front_claims_and_sizes_the_panes_it_opens_once`).
- **API changes:** `HostCommand::Navigate` adds `epoch`, `claim`, `focus_generation`, and `size`. We pass the current `connection_epoch` so a queued switch is rejected after reconnect instead of replayed, along with `claim`, `focus_generation`, and `size` as above. Connected session switches use `Navigate` (matching rex-rune's visit), while offline switches still use `Select`. `Host::set_in_front` and focused cross-box switches update the core's window focus under the model lock (matching `HostConnection::set_window_focus`), and new connections start unfocused to match `Claims`. `NewSession` adds `disposable` (default `false`). `HostCommand::FocusActivityPane` is additive and unused here.
- **Live test:** `examples/live.rs` passes (99 checks) against `rex 1.0.1`, and passes with the first-switch check (102 checks) against `rex 1.1.0-preview.1`.

## libcosmic upgrade review (`3df407f4` to `b126d48f`)

22 commits in 8 files, plus one iced commit (nested popup cursor). No `Cargo.toml` or build script changes and no new crates.

- **Changes we build:** popovers capture presses and the cursor over their own background, single-instance activation gives up after 25 s and starts a new instance, button press-down for keyboard activation, `segmented_button` width and drag fixes, and `color_picker` alpha, presets, and recent colors. None read remote input. The applet token fix is behind the `applet` feature, which we do not enable.
- **Moved with it:** two git dependencies that libcosmic tracks by branch. `cosmic-freedesktop-icons` moved from `ab4c57b8` to `a06777ce` (one commit: pick the closest icon size and add a flag to the cache key). `cosmic-settings-config` moved from `ce59aedb` to `966416c8`, whose two commits change only the settings daemon binary, its own config crate, and Nix packaging, none of which we compile.
- **Checks:** `cargo deny check` passes and `cargo audit` shows the same 10 allowed warnings.

## Upstream (rex-rune, ghostty-vt), low or info

Still present at `90785659`. Re-check or report these when upgrading the core:

- The `ssh` probes (now `rex server status --json`, then the shell lookup) and remote `rex version --json` read unbounded stdout for up to 30s and 45s. A compromised remote host could send gigabytes of output.
- `rexrs` queues incoming events without a bound while an RPC call waits (`protocol.rs`), bounded only by bandwidth times the timeout.
- Resize metadata accepts dimensions up to 65535 x 65535 (server-originated only).
- `libghostty-vt` is built with `ReleaseFast` in `ghostty-vt-sys`, disabling Zig bounds and overflow checks while parsing untrusted terminal output. `ReleaseSafe` would keep those checks.
- `set_png_decoder` sets a process-wide function pointer from each host thread and from `local.rs`. It always writes the same pointer, so it is harmless in practice.
- Some unused `ghostty-vt` wrapper APIs have lifetime soundness holes (`PlacementIteration::update`, `graphemes_buf`, `Bytes::new_with_alloc`).
- `ghostty-vt-sys` downloads Ghostty source from `tip.files.ghostty.org` and verifies a pinned SHA-256 before extracting. If that URL is pruned, clean builds fail closed. Its tar extraction does not reject `..` paths, which only matters if the pinned tarball itself were malicious.

## Checked and sound

- **TLS:** `https://` and `wss://` verify certificates and hostnames via rustls and system roots, with no bypasses.
- **SSH:** Every non-interactive `ssh` call uses `BatchMode=yes` and `StrictHostKeyChecking=yes`, places `--` before the destination, rejects leading `-` and whitespace in users/hosts, and parses ports as numbers. Host keys require manual fingerprint confirmation, changed keys are never auto-fixed, and `known_hosts` appends without following symlinks.
- **Local commands** (`ssh-keygen`, `ssh-copy-id`, `ssh-add`, `rex server install`) pass arguments as an argv list through `sh -c '"$@"…'` without interpolation. Passphrases, passwords, and `sudo` prompts run inside a terminal pane so the app never reads secrets. The remote "keys only" script is a constant string.
- **Server setup:** Starting a server shows a confirmation dialog with the exact command. Installing runs `rex server install` interactively in a terminal.
- **Server text:** All UI labels, titles, statuses, agent messages, and screen excerpts pass through `plain()`. Inbox replies are limited to one line with no control characters (max 2000 chars) and only send if the question's timestamp is unchanged.
- **Input connection:** `client.kind` is `"other"`, so prompts never route to it. Outgoing frames respect `max_message_bytes`, and input while disconnected or stalled is dropped instead of queued.
- **Local shells:** Output flows through a bounded channel, programs cannot write to the clipboard, and title reports (`CSI 21 t`) stay disabled.
- **Program copies (Rex panes):** A copy (OSC 52 or a server-side selection) is accepted by the core only from the focused pane of the session on screen, up to 8 MiB, checked again in `Remote::snapshot`, and written to the clipboard only while this window is focused, its box is active, and nothing covers the panes. The text is never logged. Clipboard reads are not supported.
- **Paste:** Bound to the box and pane focused when paste was triggered.
- **Session links:** A `rex://session` link from a launch argument or D-Bus activation is parsed by rex-rune's strict parser and resolved to a saved Rex box only. It never adds or names an unsaved host, refuses `rex://pair`, and never repeats the link in an error. Links printed by programs never open. D-Bus activation comes from the session bus, so only this user's processes can send one.
- **Sidebar tabs:** While the Left layout's sidebar is open, other sessions' tabs come from the core's `PrefetchViews`, read-only `session.view` requests (no attach, no data tickets, one in flight, paced, backed off on failure), sent only while the open sidebar lists tabs and never for a collapsed host. Their labels and program names pass through `plain()` like the session on screen. Tab actions from a sidebar row act on that row's box, session, and tab only.
- **Host icon and folds:** `BoxConfig.icon` reads an unknown name as Auto (serde `other`), so a hand-edited `boxes.json` still loads. Sidebar folds (`sidebar_folded`) are capped at 256 hosts and 256 sessions per host on load and forgotten when their box or session is gone.
- **Autostart:** Open at login writes only `autostart/io.github.ShaneBreazeale.cosmic_rex.desktop` under an absolute config directory, replacing it atomically via rename, and never deletes it.
- **Settings:** Values loaded from cosmic-config are validated against fixed options.
- **Credentials:** Tokens stay in memory only, and holding types do not log or print them.
- **ghostty-vt FFI:** All `unsafe` paths exercised here validate nulls, lengths, and buffer sizes. `frame.rs` reads owned copies rather than raw FFI memory.
- **Supply chain:** All git dependencies are locked to full commit SHAs (`pop-os`, `iced-rs`, `rex-rune`, and `jackpot51/rust-atomicwrites`), and `[patch]` entries resolve to the same `rex-rune` commit. Out of 71 build scripts, only `ghostty-vt-sys` accesses the network and verifies a pinned SHA-256. The Zig 0.17.1 checksums in `scripts/fetch-zig.sh` match `ziglang.org` and are checked before extraction. Every copyleft license in the graph has a permissive alternative.
