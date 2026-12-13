//! Repository maintenance tasks (`cargo run -p xtask -- TASK`), never built into the app.
//!
//! `simple-icons PACKAGE` generates `crates/cosmic/src/icons/simple.rs` and
//! `docs/licenses/simple-icons.txt` from an unpacked Simple Icons npm package. Run
//! `mise run icons:update [VERSION]` (`scripts/update-icons.sh`) to download, verify, unpack,
//! and invoke it:
//!
//! ```text
//! cargo run -p xtask -- simple-icons UNPACKED/package
//! ```
//!
//! Simple Icons is CC0-1.0, though individual icons can declare their own license. Icons without
//! one (or under CC0) are included as-is, CC BY and CC BY-SA icons are credited in the license
//! file, and MIT icons require an explicit copyright entry below. Any other license aborts the
//! task. All values read from the package are validated before writing Rust source. Marks remain
//! their owners' trademarks (see the package's DISCLAIMER.md).
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "usage: cargo run -p xtask -- simple-icons UNPACKED/package";
const MARKS_FILE: &str = "crates/cosmic/src/icons/simple.rs";
const LICENCE_FILE: &str = "docs/licenses/simple-icons.txt";

/// Mapping from rex-rune slug to Simple Icons slug, sorted by rex-rune slug.
const SLUGS: &[(&str, &str)] = &[
    ("android", "android"), ("bat", "bat"), ("bazel", "bazel"), ("buildkite", "buildkite"), ("bun", "bun"),
    ("caddy", "caddy"), ("clang", "llvm"), ("claude-code", "claude"), ("cloudflare", "cloudflare"),
    ("coder", "coder"), ("consul", "consul"), ("copilot", "githubcopilot"), ("cursor", "cursor"),
    ("dart", "dart"), ("datadog", "datadog"), ("docker", "docker"), ("duckdb", "duckdb"), ("elixir", "elixir"),
    ("expo", "expo"), ("flutter", "flutter"), ("gemini", "googlegemini"), ("git", "git"), ("github", "github"),
    ("gitlab", "gitlab"), ("gnu", "gnu"), ("go", "go"), ("gradle", "gradle"), ("helix", "helix"),
    ("homebrew", "homebrew"), ("htop", "htop"), ("hugging-face", "huggingface"), ("julia", "julia"),
    ("jupyter", "jupyter"), ("kimi", "kimi"), ("kubernetes", "kubernetes"), ("meta", "meta"),
    ("mistral", "mistralai"), ("modal", "modal"), ("neovim", "neovim"), ("net", "dotnet"),
    ("nextflow", "nextflow"), ("nix", "nixos"), ("node", "nodedotjs"), ("nomad", "nomad"), ("notion", "notion"),
    ("ollama", "ollama"), ("opencode", "opencode"), ("packer", "packer"), ("php", "php"), ("pnpm", "pnpm"),
    ("podman", "podman"), ("postgres", "postgresql"), ("proton-drive", "protondrive"), ("python", "python"),
    ("railway", "railway"), ("rclone", "rclone"), ("redis", "redis"), ("render", "render"), ("ruby", "ruby"),
    ("rust", "rust"), ("shopify", "shopify"), ("snowflake", "snowflake"), ("sqlite", "sqlite"),
    ("stripe", "stripe"), ("sublime", "sublimetext"), ("swift", "swift"), ("tailscale", "tailscale"),
    ("task", "task"), ("terraform", "terraform"), ("turborepo", "turborepo"), ("unreal-engine", "unrealengine"),
    ("uv", "uv"), ("vagrant", "vagrant"), ("vault", "vault"), ("vercel", "vercel"), ("vim", "vim"),
    ("vite", "vite"), ("xcode", "xcode"), ("zig", "zig"),
];

/// Verbatim attribution lines required by specific licensors, keyed by rex-rune slug.
const CREDITS: &[(&str, &str)] = &[
    (
        "android",
        "The Android robot is reproduced or modified from work created and shared by Google and used\n  \
         according to terms described in the Creative Commons 3.0 Attribution License.",
    ),
    ("git", "Git Logo by Jason Long is licensed under the Creative Commons Attribution 3.0 Unported License."),
];

/// Copyright lines for MIT-licensed marks, keyed by Simple Icons slug.
const MIT: &[(&str, &str)] =
    &[("githubcopilot", "Copyright (c) 2026 GitHub Inc. (Primer Octicons, https://github.com/primer/octicons)")];

const MIT_TEXT: &str = include_str!("mit.txt");

const CC0: &str = "CC0-1.0";
const CC_VERSIONS: &[&str] = &["1.0", "2.0", "2.5", "3.0", "4.0"];
const SVG_START: &str = r#"<svg role="img" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><title>"#;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.as_slice() {
        [task, package] if task == "simple-icons" => {
            root().and_then(|root| simple_icons(Path::new(package), &root.join(MARKS_FILE), &root.join(LICENCE_FILE)))
        }
        _ => Err(USAGE.to_owned()),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).map(Path::to_path_buf).ok_or("no workspace root".into())
}

fn simple_icons(package: &Path, marks_file: &Path, licence_file: &Path) -> Result<String, String> {
    let read = |name: &str| {
        let path = package.join(name);
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    let json = |name: &str| serde_json::from_str::<Value>(&read(name)?).map_err(|e| format!("{name}: {e}"));
    let meta = json("package.json")?;
    let version = meta
        .get("version")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)))
        .ok_or("package.json has no version")?;
    let data = json("data/simple-icons.json")?;
    let icons: HashMap<&str, &Value> = (data.as_array().ok_or("data/simple-icons.json is not a list")?.iter())
        .filter_map(|icon| Some((icon.get("slug")?.as_str()?, icon)))
        .collect();
    let (mut rows, mut credits) = (Vec::new(), Vec::new());
    for &(rex, slug) in SLUGS {
        let icon = icons.get(slug).ok_or_else(|| format!("Simple Icons has no {slug:?}"))?;
        let licence = licence_of(slug, icon)?;
        let svg = read(&format!("icons/{slug}.svg"))?;
        let path = path_of(&svg).ok_or_else(|| format!("{slug}.svg is not one path on a 24 by 24 view"))?;
        let hex = icon.get("hex").and_then(Value::as_str).filter(|h| is_hex(h));
        let hex = hex.ok_or_else(|| format!("{slug:?} has no color"))?.to_ascii_lowercase();
        let title = clean(icon.get("title").and_then(Value::as_str).unwrap_or_default());
        let note = if licence == CC0 { String::new() } else { format!(" ({licence})") };
        rows.push(format!("    // {title}{note}\n    Mark {{ slug: \"{rex}\", hex: 0x{hex}, path: \"{path}\" }},"));
        if licence != CC0 {
            credits.push(credit(rex, slug, icon, &title, licence)?);
        }
    }
    let marks = format!(
        "//! Generated by `cargo run -p xtask -- simple-icons` from Simple Icons {version}\n\
         //! (https://simpleicons.org), do not edit. CC0-1.0 unless a mark's comment names its license\n\
         //! (credits in docs/licenses/simple-icons.txt). Each mark is its owner's trademark.\n\
         use super::Mark;\n\n\
         #[rustfmt::skip]\n\
         pub const MARKS: &[Mark] = &[\n{}\n];\n",
        rows.join("\n")
    );
    let licence = format!(
        "Program icon marks in crates/cosmic/src/icons/simple.rs come from Simple Icons {version}\n\
         (https://simpleicons.org, https://github.com/simple-icons/simple-icons), released under CC0 1.0,\n\
         except the marks listed at the end, which keep their own license. Simple Icons redrew each as\n\
         one monochrome path, and cosmic-rex tints it or draws it on a colored tile. A tile drawn from a\n\
         CC BY-SA mark is shared under that same license. Each mark remains a trademark of its owner,\n\
         and using it here implies no affiliation or endorsement.\n\
         Generated by `cargo run -p xtask -- simple-icons`.\n\n\
         {}\n\n# Marks under their own licenses\n\n{}\n\n# MIT License (for the MIT marks above)\n\n{MIT_TEXT}",
        read("LICENSE.md")?.trim_end(),
        credits.join("\n")
    );
    let write = |path: &Path, text: &str| fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()));
    write(marks_file, &marks)?;
    write(licence_file, &licence)?;
    Ok(format!(
        "{} marks ({} credited) from Simple Icons {version} written to {MARKS_FILE} and {LICENCE_FILE}",
        rows.len(),
        credits.len()
    ))
}

/// Return the mark's license (defaulting to CC0), or error if this project cannot ship it.
fn licence_of<'a>(slug: &str, icon: &'a Value) -> Result<&'a str, String> {
    let licence = match icon.get("license") {
        None => CC0,
        Some(licence) => {
            licence.get("type").and_then(Value::as_str).ok_or_else(|| format!("{slug:?} has an unnamed license"))?
        }
    };
    if licence == CC0 || cc_deed(licence).is_some() || (licence == "MIT" && lookup(MIT, slug).is_some()) {
        Ok(licence)
    } else {
        Err(format!("{slug:?} is {licence}, which is not CC0, CC BY, CC BY-SA, or a known MIT mark"))
    }
}

/// Creative Commons deed URL for `CC-BY-*` / `CC-BY-SA-*` identifiers.
fn cc_deed(licence: &str) -> Option<String> {
    let rest = licence.strip_prefix("CC-")?;
    let (kind, version) =
        rest.strip_prefix("BY-SA-").map(|v| ("by-sa", v)).or_else(|| rest.strip_prefix("BY-").map(|v| ("by", v)))?;
    CC_VERSIONS.contains(&version).then(|| format!("https://creativecommons.org/licenses/{kind}/{version}/"))
}

fn credit(rex: &str, slug: &str, icon: &Value, title: &str, licence: &str) -> Result<String, String> {
    let source = icon.get("source").and_then(Value::as_str).filter(|s| is_url(s));
    let source = source.ok_or_else(|| format!("{slug:?} has no source"))?;
    let mut lines = vec![format!("- {title} ({rex}): {licence}, from {source}")];
    lines.extend(cc_deed(licence).map(|deed| format!("  {deed}")));
    if licence == "MIT" {
        lines.extend(lookup(MIT, slug).map(|line| format!("  {line}")));
    }
    lines.extend(lookup(CREDITS, rex).map(|line| format!("  {line}")));
    Ok(lines.join("\n"))
}

fn lookup(table: &'static [(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, value)| *value)
}

/// Extract a single validated SVG path string from a 24x24 Simple Icons file.
fn path_of(svg: &str) -> Option<&str> {
    let (title, rest) = svg.strip_prefix(SVG_START)?.split_once("</title>")?;
    let (path, rest) = rest.strip_prefix("<path d=\"")?.split_once("\"/></svg>")?;
    let drawn = |c: char| c.is_ascii_digit() || "MmLlHhVvCcSsQqTtAaZz.,- ".contains(c);
    (!title.contains('<') && rest.trim().is_empty() && !path.is_empty() && path.chars().all(drawn)).then_some(path)
}

fn is_hex(hex: &str) -> bool {
    hex.len() == 6 && hex.chars().all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c))
}

fn is_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || "_.-/~%#?=&+:".contains(c)))
}

/// Sanitize a title for safe use in a Rust comment line.
fn clean(title: &str) -> String {
    title.chars().filter(|&c| c.is_alphanumeric() || " .+&-_".contains(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_tables_are_sorted_and_name_marks_that_are_taken() {
        assert!(SLUGS.windows(2).all(|w| w[0].0 < w[1].0), "sorted by rex slug, no repeats");
        for (rex, _) in CREDITS {
            assert!(SLUGS.iter().any(|(r, _)| r == rex), "{rex}");
        }
        for (slug, _) in MIT {
            assert!(SLUGS.iter().any(|(_, s)| s == slug), "{slug}");
        }
    }

    #[test]
    fn a_licence_is_taken_only_when_this_project_can_ship_it() {
        let icon = |licence: &str| json!({ "license": { "type": licence } });
        assert_eq!(licence_of("x", &json!({})), Ok(CC0), "no licence of its own is CC0");
        assert_eq!(licence_of("x", &icon("CC-BY-SA-2.5")), Ok("CC-BY-SA-2.5"));
        assert_eq!(licence_of("githubcopilot", &icon("MIT")), Ok("MIT"));
        for kept_out in ["MIT", "GPL-2.0-or-later", "CC-BY-NC-4.0", "CC-BY-ND-4.0", "CC-BY-3.5", "CC-BY"] {
            assert!(licence_of("x", &icon(kept_out)).is_err(), "{kept_out}");
        }
        assert!(licence_of("x", &json!({ "license": { "url": "https://example.com" } })).is_err(), "unnamed");
        assert_eq!(cc_deed("CC-BY-SA-4.0").as_deref(), Some("https://creativecommons.org/licenses/by-sa/4.0/"));
        assert_eq!(cc_deed("CC-BY-3.0").as_deref(), Some("https://creativecommons.org/licenses/by/3.0/"));
    }

    #[test]
    fn only_one_plain_path_on_a_24_view_is_read() {
        let svg = |path: &str, after: &str| format!("{SVG_START}Git</title><path d=\"{path}\"/></svg>{after}");
        assert_eq!(path_of(&svg("M1 2.5L3-4z", "\n")), Some("M1 2.5L3-4z"));
        assert_eq!(path_of(&svg("M1 2\" onload=\"x", "")), None, "a quote cannot end the Rust string");
        assert_eq!(path_of(&svg("M1 2", "<path d=\"M3 4\"/>")), None, "a second shape");
        assert_eq!(path_of(&svg("", "")), None);
        assert_eq!(path_of(&svg("M1 2", "").replace("0 0 24 24", "0 0 48 48")), None, "another view");
    }

    #[test]
    fn a_credit_names_the_licence_its_deed_and_the_line_a_licensor_asks_for() {
        let icon = json!({ "source": "https://git-scm.com/community/logos" });
        let git = credit("git", "git", &icon, "Git", "CC-BY-3.0");
        assert_eq!(
            git.as_deref(),
            Ok("- Git (git): CC-BY-3.0, from https://git-scm.com/community/logos\n  \
                https://creativecommons.org/licenses/by/3.0/\n  \
                Git Logo by Jason Long is licensed under the Creative Commons Attribution 3.0 Unported License.")
        );
        let copilot = credit("copilot", "githubcopilot", &json!({ "source": "https://primer.style/x" }), "C", "MIT");
        let line = "\n  Copyright (c) 2026 GitHub Inc. (Primer Octicons, https://github.com/primer/octicons)";
        assert!(copilot.is_ok_and(|c| c.ends_with(line)), "its copyright line");
        assert!(credit("git", "git", &json!({ "source": "https://a b" }), "Git", "CC-BY-3.0").is_err(), "no source");
        assert_eq!(clean("Git\n<b>\"x\"</b>"), "Gitbxb");
        assert!(is_hex("F03C2E") && !is_hex("f03c2e") && !is_hex("F03C2"));
    }
}
