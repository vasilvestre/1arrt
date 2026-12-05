#![cfg(feature = "media")]
use onerarrt::naming::{render, sanitize};
use std::collections::BTreeMap;

#[test]
fn sanitize_table() {
    let cases = [
        ("hello", Some("hello")),
        ("a<b>c", Some("abc")),
        ("trailing.  ", Some("trailing")),
        ("foo.", Some("foo")),
        ("foo ", Some("foo")),
        ("CON", None),
        ("PRN", None),
        ("AUX", None),
        ("NUL", None),
        ("COM1", None),
        ("LPT9", None),
        ("", Some("_")),
    ];
    for (input, expected) in cases {
        match expected {
            Some(e) => assert_eq!(sanitize(input).unwrap(), e, "input={input}"),
            None => assert!(sanitize(input).is_err(), "input={input} should be reserved"),
        }
    }
}

#[test]
fn sanitize_unicode_truncate() {
    let s = "é".repeat(200);
    let out = sanitize(&s).unwrap();
    assert!(out.len() <= 255);
    // valid utf8
    assert!(std::str::from_utf8(out.as_bytes()).is_ok());
}

#[test]
fn render_table() {
    let mut v = BTreeMap::new();
    v.insert("Movie Title".into(), "The Matrix".into());
    v.insert("Release Year".into(), "1999".into());
    v.insert("Quality Full".into(), "Bluray-1080p".into());
    v.insert("Video Codec".into(), "x264".into());
    v.insert("Audio Codec".into(), "DTS".into());
    v.insert("Audio Channels".into(), "5.1".into());
    v.insert("Release Group".into(), "GROUP".into());
    let t = "{Movie Title} ({Release Year}) [{Quality Full}][{Video Codec} {Audio Codec} {Audio Channels}]-{Release Group}";
    assert_eq!(
        render(t, &v),
        "The Matrix (1999) [Bluray-1080p][x264 DTS 5.1]-GROUP"
    );
}

#[test]
fn sanitize_strips_forbidden() {
    assert_eq!(sanitize("a<>:\"/\\|?*b").unwrap(), "ab");
}

#[test]
fn sanitize_truncates() {
    let long = "a".repeat(300);
    let s = sanitize(&long).unwrap();
    assert!(s.len() <= 255);
}

#[test]
fn render_basic() {
    let mut v = BTreeMap::new();
    v.insert("Movie Title".into(), "Foo".into());
    v.insert("Release Year".into(), "2020".into());
    let t = "{Movie Title} ({Release Year})";
    assert_eq!(render(t, &v), "Foo (2020)");
}

#[test]
fn render_padded() {
    let mut v = BTreeMap::new();
    v.insert("season".into(), "1".into());
    v.insert("episode".into(), "2".into());
    let t = "S{season:00}E{episode:00}";
    assert_eq!(render(t, &v), "S01E02");
}

#[test]
fn render_multi_episode_raw() {
    let mut v = BTreeMap::new();
    v.insert("season".into(), "1".into());
    v.insert("episode".into(), "01-E02".into());
    let t = "S{season:00}E{episode}";
    assert_eq!(render(t, &v), "S01E01-E02");
}
