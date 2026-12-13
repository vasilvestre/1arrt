//! Layout goldens for the component gallery, rendered headless: no window, no GPU.
//!
//! Each golden is one element per line: path, accessibility role, rect, fill, and the text
//! with its colour. That catches a component that moves, loses its colour, or drops a label.
//!
//! Run: `cargo test -p onerarrt-ui --test gallery_golden`.
//! Accept an intended change with `RUNE_BLESS=1`, then review the diff before committing.

use std::fmt::Write as _;
use std::path::PathBuf;

use onerarrt_ui::gallery;
use onerarrt_ui::theme;
use rune::text::TextSystem;
use rune::{Env, Runtime};

const WIDTH: f32 = 1200.0;
const HEIGHT: f32 = 900.0;

fn str_json(s: &str) -> String {
    serde_json::to_string(s).expect("string serializes")
}

/// Renders the gallery at one theme and appearance, twice so springs settle, and dumps the tree.
fn dump(theme_name: &'static str, dark: bool) -> String {
    let text = TextSystem::new(&[], ("Inter", "ui-monospace"));
    let mut rt = Runtime::with_text(
        gallery::state(theme_name, dark),
        gallery::view,
        (WIDTH, HEIGHT),
        Env::new(dark, 1.0),
        text,
    );
    // sRGB blending on would resolve translucent tokens differently on every backend.
    rt.set_srgb_blend(false);
    let _ = rt.frame(0.0);
    let _ = rt.frame(1.0);

    let els = rt.elements();
    let mut out = String::from("[\n");
    for (i, e) in els.iter().enumerate() {
        let [x, y, w, h] = e.rect;
        write!(
            out,
            "{{\"path\":{},\"role\":{},\"rect\":[{x:.1},{y:.1},{w:.1},{h:.1}],\"fill\":\"{}\"",
            str_json(&e.path),
            str_json(e.role),
            e.fill.hex(),
        )
        .expect("writing to a String cannot fail");
        if let Some(key) = &e.key {
            write!(out, ",\"key\":{}", str_json(key)).expect("write");
        }
        if let Some(t) = &e.text {
            write!(out, ",\"text\":{}", str_json(t)).expect("write");
        }
        if let Some(c) = e.text_color {
            write!(out, ",\"color\":\"{}\"", c.hex()).expect("write");
        }
        if e.opacity != 1.0 {
            write!(out, ",\"opacity\":{:.3}", e.opacity).expect("write");
        }
        out.push('}');
        out.push_str(if i + 1 < els.len() { ",\n" } else { "\n" });
    }
    out.push_str("]\n");
    out
}

fn check(name: &str, actual: String) {
    serde_json::from_str::<serde_json::Value>(&actual)
        .unwrap_or_else(|e| panic!("golden {name} is not valid JSON: {e}"));
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.json"));
    if std::env::var_os("RUNE_BLESS").is_some_and(|v| v != "0") {
        std::fs::create_dir_all(golden.parent().expect("golden has a parent")).expect("mkdir");
        std::fs::write(&golden, &actual).expect("write golden");
        return;
    }
    let want = std::fs::read_to_string(&golden)
        .unwrap_or_else(|_| panic!("missing golden {name}; run with RUNE_BLESS=1"));
    let want = want.replace("\r\n", "\n");
    if want == actual {
        return;
    }
    let fresh = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.json"));
    std::fs::write(&fresh, &actual).expect("write fresh tree");
    let line = want
        .lines()
        .zip(actual.lines())
        .position(|(a, b)| a != b)
        .unwrap_or(want.lines().count().min(actual.lines().count()));
    let at = |s: &str| s.lines().nth(line).unwrap_or("<end of file>").to_string();
    panic!(
        "golden differs: {name} at line {}\n  golden: {}\n  fresh:  {}\n  full fresh tree: {}\n  accept with RUNE_BLESS=1 after review",
        line + 1,
        at(&want),
        at(&actual),
        fresh.display(),
    );
}

#[test]
fn default_dark() {
    check("gallery-default-dark", dump(theme::DEFAULT_THEME, true));
}

#[test]
fn glass_dark() {
    check("gallery-glass-dark", dump(theme::GLASS_THEME, true));
}

#[test]
fn every_theme_lays_out() {
    let mut seen: Vec<(&str, String)> = Vec::new();
    for name in theme::THEMES {
        let dumped = dump(name, true);
        assert!(
            dumped.lines().count() > 20,
            "{name} rendered almost nothing"
        );
        assert!(
            !dumped.contains("NaN"),
            "{name} produced a non-finite rect or colour"
        );
        seen.push((name, dumped));
    }
    let glass = seen
        .iter()
        .find(|(name, _)| *name == theme::GLASS_THEME)
        .map(|(_, dumped)| dumped)
        .expect("the glass scheme is listed");
    let default = seen
        .iter()
        .find(|(name, _)| *name == theme::DEFAULT_THEME)
        .map(|(_, dumped)| dumped)
        .expect("the default scheme is listed");
    assert_ne!(
        glass, default,
        "the glass scheme must not look like the default one"
    );
}
