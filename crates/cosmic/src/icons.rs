//! Program icon matching and SVG rendering.
//!
//! Alias and script matching tables are ported from rex-rune (`src/app/program_icons.rs` and
//! `tab_icons.rs`, MIT, Copyright (c) 2026 shuv). Icon artwork comes from Simple Icons
//! ([`simple`]: CC0-1.0, plus credited MIT, CC BY, and CC BY-SA marks in
//! `docs/licenses/simple-icons.txt`), plus our own stroke-drawn Shell and Git Changes glyphs.
//! Tables preserve rex-rune slugs, falling back to Shell if a slug has no bundled mark.
mod simple;

use crate::{Message, contrast::luminance};
use cosmic::{
    Element, Theme,
    iced::{Background, Border, Color, Length, Padding, advanced::svg, widget::Stack},
    theme, widget,
};
use rex_backend::Program;
use std::{collections::HashMap, sync::LazyLock};

/// Simple Icons mark: a single SVG path on a 24x24 viewBox with its brand color.
pub struct Mark {
    pub slug: &'static str,
    pub hex: u32,
    pub path: &'static str,
}

pub struct Icon {
    pub slug: &'static str,
    hex: u32,
    /// Monochrome mark handle.
    glyph: svg::Handle,
    /// Brand-colored tile handle.
    tile: svg::Handle,
    /// Darkened tile variant used when stacked behind another tile.
    shade: svg::Handle,
}

/// Process name aliases mapped to rex-rune slugs.
const ALIASES: &[(&str, &str)] = &[
    ("top", "shell-top"),
    ("atop", "shell-top"),
    ("gtop", "shell-top"),
    ("gotop", "shell-top"),
    ("btm", "shell-top"),
    ("glances", "shell-top"),
    ("nvtop", "shell-top"),
    ("sleep", "shell-sleep"),
    ("caffeinate", "shell-caffeinate"),
    ("log", "shell-log"),
    ("tail", "shell-log"),
    ("head", "shell-log"),
    ("journalctl", "shell-log"),
    ("lnav", "shell-log"),
    ("distrobox", "shell-container"),
    ("toolbox", "shell-container"),
    ("nvim", "neovim"),
    ("nvim-qt", "neovim"),
    ("neovide", "neovim"),
    ("vi", "vim"),
    ("view", "vim"),
    ("vimdiff", "vim"),
    ("gvim", "vim"),
    ("mvim", "vim"),
    ("emacsclient", "emacs"),
    ("hx", "helix"),
    ("kak", "kakoune"),
    ("pico", "nano"),
    ("subl", "sublime"),
    ("sublime_text", "sublime"),
    ("claude", "claude-code"),
    ("claude code", "claude-code"),
    ("pool", "poolside"),
    ("grok-build", "grok"),
    ("agent", "cursor"),
    ("mastracode", "mastra"),
    ("agy", "antigravity"),
    ("vibe-rs", "mistral"),
    ("pi-coding-agent", "pi"),
    ("cursor-agent", "cursor"),
    ("gh-copilot", "copilot"),
    ("kiro-cli", "kiro"),
    ("llama-cli", "llama"),
    ("llama-server", "llama"),
    ("llamafile", "llama"),
    ("vibe", "mistral"),
    ("lume", "cua"),
    ("bob", "ibm-bob"),
    ("hf", "hugging-face"),
    ("huggingface-cli", "hugging-face"),
    ("lazygit", "git-changes"),
    ("gitui", "git-changes"),
    ("tig", "git-changes"),
    ("tuicr", "git-changes"),
    ("gh", "github"),
    ("glab", "gitlab"),
    ("glab-tui", "gitlab"),
    ("duo", "gitlab"),
    ("jjui", "jj"),
    ("lazyjj", "jj"),
    ("but", "git-butler"),
    ("gitbutler", "git-butler"),
    ("docker-compose", "docker"),
    ("lazydocker", "docker"),
    ("podman-compose", "podman"),
    ("kubectl", "kubernetes"),
    ("kubectx", "kubernetes"),
    ("kubens", "kubernetes"),
    ("helm", "kubernetes"),
    ("minikube", "kubernetes"),
    ("orb", "orbstack"),
    ("orbctl", "orbstack"),
    ("container", "apple-container"),
    ("nodejs", "node"),
    ("npm", "node"),
    ("npx", "node"),
    ("tsx", "node"),
    ("ts-node", "node"),
    ("nodemon", "node"),
    ("bunx", "bun"),
    ("pnpx", "pnpm"),
    ("ipython", "python"),
    ("pip", "python"),
    ("pytest", "python"),
    ("py", "python"),
    ("uvx", "uv"),
    ("irb", "ruby"),
    ("bundle", "ruby"),
    ("bundler", "ruby"),
    ("rails", "ruby"),
    ("rake", "ruby"),
    ("gem", "ruby"),
    ("composer", "php"),
    ("artisan", "php"),
    ("swiftc", "swift"),
    ("xcodebuild", "xcode"),
    ("xcrun", "xcode"),
    ("xcbuild", "xcode"),
    ("iex", "elixir"),
    ("mix", "elixir"),
    ("elixirc", "elixir"),
    ("dotnet", "net"),
    ("clang++", "clang"),
    ("clangd", "clang"),
    ("clang-cpp", "clang"),
    ("clang-cl", "clang"),
    ("gcc", "gnu"),
    ("g++", "gnu"),
    ("cpp", "gnu"),
    ("make", "gnu"),
    ("gmake", "gnu"),
    ("configure", "gnu"),
    ("libtool", "gnu"),
    ("pub", "dart"),
    ("fvm", "flutter"),
    ("cargo", "rust"),
    ("rustc", "rust"),
    ("rustup", "rust"),
    ("rust-analyzer", "rust"),
    ("gopls", "go"),
    ("gradlew", "gradle"),
    ("bazelisk", "bazel"),
    ("buck2", "buck"),
    ("psql", "postgres"),
    ("pg_dump", "postgres"),
    ("sqlite3", "sqlite"),
    ("redis-cli", "redis"),
    ("redis-server", "redis"),
    ("pgcli", "dbcli"),
    ("mycli", "dbcli"),
    ("litecli", "dbcli"),
    ("iredis", "dbcli"),
    ("mssql-cli", "dbcli"),
    ("athenacli", "dbcli"),
    ("vcli", "dbcli"),
    ("jupyter-lab", "jupyter"),
    ("jupyter-notebook", "jupyter"),
    ("jupyter-console", "jupyter"),
    ("jupyter-qtconsole", "jupyter"),
    ("snow", "snowflake"),
    ("snowsql", "snowflake"),
    ("tofu", "terraform"),
    ("brew", "homebrew"),
    ("nix-build", "nix"),
    ("nix-shell", "nix"),
    ("nix-env", "nix"),
    ("nix-store", "nix"),
    ("nixos-rebuild", "nix"),
    ("nom", "nix"),
    ("home-manager", "nix"),
    ("wrangler", "cloudflare"),
    ("cloudflared", "cloudflare"),
    ("workerd", "cloudflare"),
    ("tailscaled", "tailscale"),
    ("bk", "buildkite"),
    ("buildkite-agent", "buildkite"),
    ("az", "azure"),
    ("turbo", "turborepo"),
    ("vite-plus", "vite-2"),
    ("adb", "android"),
    ("gum", "charm"),
    ("glow", "charm"),
    ("vhs", "charm"),
    ("mods", "charm"),
    ("unrealeditor", "unreal-engine"),
    ("unrealbuildtool", "unreal-engine"),
    ("ue4", "unreal-engine"),
    ("ue4editor", "unreal-engine"),
    ("pass-cli", "proton-pass"),
    ("pup", "datadog"),
    ("ntn", "notion"),
];

/// Script path suffixes matched at a `/` boundary.
const SCRIPTS: &[(&str, &str)] = &[
    ("copilot/npm-loader.js", "copilot"),
    ("pi-coding-agent/dist/cli.js", "pi"),
    ("pi-coding-agent/dist/bundle/cli.js", "pi"),
    ("vibe/_bin/vibe-rs", "mistral"),
];

/// Slugs that should not match directly as command names (for example, .NET uses `dotnet`).
const NOT_COMMANDS: &[&str] = &["shell", "net"];

/// Built-in stroke-drawn icons: `(slug, tile_color, path)`, with Shell first.
const DRAWN: &[(&str, u32, &str)] = &[
    ("shell", 0x4a4d55, "M5 6.5l5.5 5.5L5 17.5M12.5 18H19"),
    ("git-changes", 0x2da44e, "M12 4.5v8M8 8.5h8M8 18h8"),
];
const STROKE: &str = r#"fill="none" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round""#;

/// Shell at index 0, other built-in icons, then all bundled marks.
static ICONS: LazyLock<Vec<Icon>> = LazyLock::new(|| {
    let drawn = DRAWN.iter().map(|&(slug, hex, path)| {
        let glyph = |ink| format!(r#"<path d="{path}" {STROKE} stroke="{ink}"/>"#);
        Icon::new(slug, hex, &glyph("black"), &glyph("white"))
    });
    let marks = simple::MARKS.iter().map(|m| {
        let ink = if luminance(m.hex) > 0.45 { "black" } else { "white" };
        Icon::new(m.slug, m.hex, &format!(r#"<path d="{}"/>"#, m.path), &format!(r#"<path d="{}" fill="{ink}"/>"#, m.path))
    });
    drawn.chain(marks).collect()
});

/// Horizontal offset per stacked tile, as a fraction of tile size.
const STACK_STEP: f32 = 0.28;

static BY_COMMAND: LazyLock<HashMap<&'static str, &'static Icon>> = LazyLock::new(|| {
    let mut map: HashMap<_, _> =
        ICONS.iter().filter(|icon| !NOT_COMMANDS.contains(&icon.slug)).map(|icon| (icon.slug, icon)).collect();
    for (command, slug) in ALIASES {
        if let Some(icon) = by_slug(slug) {
            map.insert(command, icon);
        }
    }
    map
});

fn handle(body: &str) -> svg::Handle {
    svg::Handle::from_memory(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>"#).into_bytes())
}

/// Rounded square tile in `hex` with the glyph centered at 5/8 scale and `over` overlaid.
fn tile(hex: u32, glyph: &str, over: &str) -> svg::Handle {
    handle(&format!(
        r##"<rect width="24" height="24" rx="5.5" fill="#{hex:06x}"/><g transform="translate(4.5 4.5) scale(0.625)">{glyph}</g>{over}"##
    ))
}

/// Stacked tab tiles matching Rex on macOS: focused pane in front, remaining tiles peeking right and darkened.
pub fn stack<'a>(icons: &[(&'static Icon, bool)], size: f32, active: bool) -> Element<'a, Message> {
    let step = (size * STACK_STEP).round();
    let layers = icons.iter().enumerate().rev().map(|(i, &(icon, colored))| {
        let left = Padding { left: step * i as f32, ..Padding::ZERO };
        widget::container(icon.badge(size, colored, active, i > 0)).padding(left).into()
    });
    Stack::with_children(layers).width(Length::Fixed(stack_width(icons.len(), size))).height(Length::Fixed(size)).into()
}

pub fn stack_width(count: usize, size: f32) -> f32 {
    if count == 0 { 0.0 } else { size + (size * STACK_STEP).round() * (count - 1) as f32 }
}

fn by_slug(slug: &str) -> Option<&'static Icon> {
    ICONS.iter().find(|icon| icon.slug == slug)
}

/// Fallback icon for plain shells and unmatched programs.
pub fn shell() -> &'static Icon {
    &ICONS[0]
}

/// Match a pane's program icon by name, then script path, then executable, falling back to Shell.
pub fn of(program: &Program) -> &'static Icon {
    (program.name.as_deref().and_then(command))
        .or_else(|| program.script.as_deref().and_then(script))
        .or_else(|| program.executable.as_deref().and_then(command))
        .unwrap_or_else(shell)
}

/// Up to `count` distinct icons for a tab's panes (focused first), defaulting to Shell when empty.
pub fn of_tab(programs: &[Program], count: u8) -> Vec<(&'static Icon, Option<&str>)> {
    let count = usize::from(count);
    let mut icons: Vec<(&'static Icon, Option<&str>)> = Vec::with_capacity(count);
    for program in programs {
        if icons.len() == count {
            break;
        }
        let icon = of(program);
        if icons.iter().all(|(other, _)| other.slug != icon.slug) {
            icons.push((icon, program.name.as_deref()));
        }
    }
    if count > 0 && icons.is_empty() {
        icons.push((shell(), None));
    }
    icons
}

fn script(path: &str) -> Option<&'static Icon> {
    SCRIPTS
        .iter()
        .find(|(end, _)| path.strip_suffix(end).is_some_and(|before| before.is_empty() || before.ends_with('/')))
        .and_then(|(_, slug)| by_slug(slug))
}

/// Match a command name ignoring directory prefix, case, `.exe`, and trailing version suffixes.
fn command(command: &str) -> Option<&'static Icon> {
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let name = name.trim_start_matches('-').to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    BY_COMMAND.get(name).copied().or_else(|| {
        let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
        (!bare.is_empty() && bare != name).then(|| BY_COMMAND.get(bare).copied()).flatten()
    })
}

impl Icon {
    fn new(slug: &'static str, hex: u32, glyph: &str, on_tile: &str) -> Self {
        const SHADE: &str = r#"<rect width="24" height="24" rx="5.5" fill="black" fill-opacity="0.38"/>"#;
        Self { slug, hex, glyph: handle(glyph), tile: tile(hex, on_tile, ""), shade: tile(hex, on_tile, SHADE) }
    }

    /// Brand hue adjusted to rex-rune's target luminance (0.65 on dark chrome, 0.14 on light).
    pub fn tint(&self, dark: bool) -> Color {
        let rgb = toward(self.hex, if dark { 0.65 } else { 0.14 });
        let [_, r, g, b] = rgb.to_be_bytes();
        Color::from_rgb8(r, g, b)
    }

    pub fn glyph_handle(&self) -> &svg::Handle {
        &self.glyph
    }

    /// Render the glyph in a `size` square, tinted if `colored` or using chrome text ink otherwise.
    pub fn glyph<'a>(&'static self, size: f32, colored: bool, active: bool) -> Element<'a, Message> {
        widget::svg(self.glyph.clone())
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .class(theme::Svg::custom(move |t: &Theme| {
                let c = t.cosmic();
                let color = if colored {
                    self.tint(c.is_dark)
                } else {
                    Color { a: if active { 0.95 } else { 0.62 }, ..c.on_bg_color().into() }
                };
                widget::svg::Style { color: Some(color) }
            }))
            .into()
    }

    /// Render the full-color tile in a `size` square.
    pub fn tile<'a>(&self, size: f32) -> Element<'a, Message> {
        widget::svg(self.tile.clone()).width(Length::Fixed(size)).height(Length::Fixed(size)).into()
    }

    /// Render a tab tile in brand color if `colored` or a muted opaque tile otherwise (`behind` dims stacked tiles).
    fn badge<'a>(&'static self, size: f32, colored: bool, active: bool, behind: bool) -> Element<'a, Message> {
        if colored {
            let handle = if behind { &self.shade } else { &self.tile };
            return widget::svg(handle.clone()).width(Length::Fixed(size)).height(Length::Fixed(size)).into();
        }
        let ink = move |t: &Theme| {
            let c = t.cosmic();
            let on: Color = c.on_bg_color().into();
            Color { a: if behind { 0.4 } else if active { 0.95 } else { 0.62 }, ..on }
        };
        let glyph = widget::svg(self.glyph.clone())
            .width(Length::Fixed(size * 0.625))
            .height(Length::Fixed(size * 0.625))
            .class(theme::Svg::custom(move |t: &Theme| widget::svg::Style { color: Some(ink(t)) }));
        widget::container(glyph)
            .center(Length::Fixed(size))
            .class(theme::Container::custom(move |t: &Theme| {
                let c = t.cosmic();
                let (bg, on): (Color, Color) = (c.bg_color().into(), c.on_bg_color().into());
                let share = if behind { 0.1 } else { 0.18 };
                let mix = |a: f32, b: f32| a + (b - a) * share;
                widget::container::Style {
                    background: Some(Background::Color(Color::from_rgb(mix(bg.r, on.r), mix(bg.g, on.g), mix(bg.b, on.b)))),
                    border: Border { radius: (size * 5.5 / 24.0).into(), ..Default::default() },
                    ..Default::default()
                }
            }))
            .into()
    }
}

/// Adjust `rgb` to `target` relative luminance while preserving hue (pure black becomes gray).
fn toward(rgb: u32, target: f32) -> u32 {
    let decode = |c: u32| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let encode = |v: f32| {
        let c = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (c.clamp(0.0, 1.0) * 255.0).round() as u32
    };
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let linear = [decode((rgb >> 16) & 255), decode((rgb >> 8) & 255), decode(rgb & 255)];
    let l = lum(linear);
    let out = if l <= 0.0 {
        [target; 3]
    } else {
        let scaled = linear.map(|c| c * target / l);
        if scaled.iter().all(|&c| c <= 1.0) {
            scaled
        } else {
            let top = linear.iter().copied().fold(0.0, f32::max);
            let brightest = linear.map(|c| c / top);
            let t = (target - lum(brightest)) / (1.0 - lum(brightest));
            brightest.map(|c| c + (1.0 - c) * t)
        }
    };
    (encode(out[0]) << 16) | (encode(out[1]) << 8) | encode(out[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: Option<&str>, script: Option<&str>, executable: Option<&str>) -> Program {
        let own = |s: Option<&str>| s.map(str::to_owned);
        Program { name: own(name), script: own(script), executable: own(executable) }
    }

    fn slug(name: &str) -> &'static str {
        of(&program(Some(name), None, None)).slug
    }

    #[test]
    fn a_program_is_known_by_its_name_then_its_script_then_its_executable() {
        assert_eq!(slug("claude"), "claude-code");
        assert_eq!(slug("claude-code"), "claude-code", "a status report names the slug itself");
        assert_eq!(slug("/usr/local/bin/Python3.12"), "python", "path, case and version ignored");
        assert_eq!(slug("-zsh"), "shell", "a login shell");
        assert_eq!(slug("npx"), "node");
        assert_eq!(slug("dotnet"), "net", ".NET's command, not its slug");
        assert_eq!(slug("net"), "shell");
        let pi = program(Some("node"), Some("/opt/x/pi-coding-agent/dist/cli.js"), Some("/usr/bin/node"));
        assert_eq!(of(&pi).slug, "node", "the name first");
        let script = program(Some("mystery"), Some("/usr/lib/node_modules/copilot/npm-loader.js"), Some("/usr/bin/node"));
        assert_eq!(of(&script).slug, "copilot", "then where its script lives");
        let pi = program(Some("mystery"), Some("/opt/x/pi-coding-agent/dist/cli.js"), Some("/usr/bin/node"));
        assert_eq!(of(&pi).slug, "node", "a script without a mark here falls to its executable");
        assert_eq!(of(&program(Some("x"), Some("/a/not-copilot/npm-loader.js"), None)).slug, "shell", "only at a /");
        assert_eq!(of(&program(Some("app.py"), None, Some("/usr/bin/python3"))).slug, "python");
        assert_eq!(of(&program(None, None, None)).slug, "shell");
        assert_eq!(slug("cargo"), "rust");
        assert_eq!(slug("nvim"), "neovim");
        assert_eq!(slug("emacs"), "shell", "its mark is GPL, so not here");
        assert_eq!(slug("lazygit"), "git-changes", "Git Changes, our own glyph");
        assert_eq!(slug("tig"), "git-changes");
        assert_eq!(slug("git"), "git", "git itself keeps the Git mark");
    }

    #[test]
    fn a_stack_widens_by_a_step_per_tile_behind() {
        assert_eq!(stack_width(0, 18.0), 0.0);
        assert_eq!(stack_width(1, 18.0), 18.0);
        assert_eq!(stack_width(3, 18.0), 28.0, "two tiles behind, 5 px each");
        assert_eq!(shell().slug, "shell");
    }

    #[test]
    fn a_tab_shows_its_distinct_icons_up_to_its_count_and_shell_when_empty() {
        let tab = [program(Some("vim"), None, None), program(Some("vi"), None, None), program(Some("zsh"), None, None)];
        let slugs = |count| of_tab(&tab, count).into_iter().map(|(icon, _)| icon.slug).collect::<Vec<_>>();
        assert_eq!(slugs(5), ["vim", "shell"], "vi is vim again");
        assert_eq!(slugs(1), ["vim"]);
        assert!(slugs(0).is_empty());
        assert_eq!(of_tab(&tab, 1)[0].1, Some("vim"));
        assert_eq!(of_tab(&[], 2).iter().map(|(icon, _)| icon.slug).collect::<Vec<_>>(), ["shell"]);
    }

    #[test]
    fn every_mark_is_used_and_every_table_entry_names_a_rex_slug() {
        let named: Vec<&str> = ALIASES.iter().chain(SCRIPTS).map(|(_, slug)| *slug).collect();
        for mark in simple::MARKS {
            assert!(mark.path.starts_with(['M', 'm']), "{}", mark.slug);
            assert!(by_slug(mark.slug).is_some(), "{}", mark.slug);
            let command = !NOT_COMMANDS.contains(&mark.slug);
            assert!(command || named.contains(&mark.slug), "{} is reachable", mark.slug);
        }
        let mut slugs: Vec<&str> = ICONS.iter().map(|i| i.slug).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), ICONS.len(), "slugs are unique");
    }

    #[test]
    fn a_glyph_keeps_its_hue_at_the_chromes_lightness() {
        let lum = |c: Color| luminance(u32::from_be_bytes([0, (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8]));
        for icon in ICONS.iter() {
            assert!((lum(icon.tint(true)) - 0.65).abs() < 0.03, "{} on dark", icon.slug);
            assert!((lum(icon.tint(false)) - 0.14).abs() < 0.03, "{} on light", icon.slug);
        }
        assert_eq!(toward(0x000000, 0.65), toward(0x101010, 0.65), "black is grey");
        let blue = toward(0x0000ff, 0.65);
        assert!(blue & 0xff > (blue >> 16) & 0xff, "still blue");
    }
}
