#![cfg(feature = "media")]

//! Property tests for naming sanitizing and rendering, using tear-pbt.
//!
//! These are the pilot properties for the tear evaluation: each one states a
//! rule the caller relies on, and the generator hunts for inputs that break it.

use std::collections::BTreeMap;

use onerarrt::domain::naming::{render, sanitize, sanitize_relaxed};
use tear_pbt::prelude::*;

fn messy_string() -> Gen<String> {
    // Printable unicode plus the characters Windows refuses, so the generator
    // hits reserved names, trailing dots and forbidden bytes.
    gens::string()
        .max_len(320)
        .charset(Charset::Unicode)
        .map(|s| format!("{s} .<>:\"/\\|?*\u{0007}"))
}

#[tear_pbt::test(runs = 200)]
fn sanitize_output_is_a_safe_component() {
    property(messy_string(), |_cx, input| {
        if let Ok(out) = sanitize(&input) {
            assert!(!out.is_empty(), "empty output for {input:?}");
            assert!(out.len() <= 255, "too long: {} bytes", out.len());
            assert!(
                !out.chars()
                    .any(|c| "<>:\"/\\|?*".contains(c) || c.is_control()),
                "forbidden char in {out:?}"
            );
            assert!(
                !out.ends_with(' ') && !out.ends_with('.'),
                "trailing dot or space in {out:?}"
            );
        }
    })
    .check();
}

#[tear_pbt::test(runs = 200)]
fn sanitize_is_idempotent() {
    property(messy_string(), |_cx, input| {
        if let Ok(out) = sanitize(&input) {
            let twice = sanitize(&out).unwrap();
            assert_eq!(out, twice);
        }
    })
    .check();
}

#[tear_pbt::test(runs = 200)]
fn sanitize_relaxed_always_succeeds() {
    property(messy_string(), |_cx, input| {
        let out = sanitize_relaxed(&input);
        assert!(!out.is_empty());
        assert!(!out.ends_with(' '));
        assert!(!out.ends_with('.'));
    })
    .check();
}

#[tear_pbt::test(runs = 200)]
fn render_replaces_known_keys_and_never_panics() {
    property(
        (
            gens::string().max_len(64),
            gens::string()
                .charset(Charset::Alphanumeric)
                .min_len(1)
                .max_len(16),
            gens::string().max_len(32),
        ),
        |_cx, (template, key, value)| {
            // Keys are identifiers in practice: no braces or colons.
            let key: String = key
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if key.is_empty() {
                return;
            }
            let mut vars = BTreeMap::new();
            vars.insert(key.clone(), value.clone());
            let _ = render(&template, &vars);
            let exact = render(&format!("{{{key}}}"), &vars);
            assert_eq!(exact, value);
        },
    )
    .check();
}
