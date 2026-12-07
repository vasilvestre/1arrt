//! Golden tests for the naming template engine and destination builder.
#![cfg(feature = "media")]

use onerarrt::domain::MediaKind;
use onerarrt::importer::{ImportMetadata, build_destination};
use onerarrt::naming::{
    ANIME_FILE_TEMPLATE, MOVIE_FILE_TEMPLATE, MOVIE_FOLDER_TEMPLATE, MUSIC_FILE_TEMPLATE,
    MUSIC_FOLDER_TEMPLATE, NamingContext, SERIES_DATED_TEMPLATE, SERIES_FILE_TEMPLATE, episode_tag,
    episode_var, format_medium, format_season, music_disc_template, render, sanitize,
    sanitize_relaxed, subtitle_path, subtitle_suffix,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn movie_context() -> NamingContext {
    let mut context = NamingContext::new();
    context.insert("Movie Title", "The Matrix");
    context.insert("Release Year", "1999");
    context.insert("Year", "1999");
    context.insert("Quality Full", "Bluray-1080p");
    context.insert("Video Codec", "x264");
    context.insert("Audio Codec", "DTS");
    context.insert("Audio Channels", "5.1");
    context.insert("Release Group", "GROUP");
    context.insert("MediaInfo VideoCodec", "AVC");
    context.insert("MediaInfo AudioCodec", "DTS-HD MA");
    context.insert("MediaInfo AudioChannels", "6");
    context.insert("TmdbId", "603");
    context.insert("ImdbId", "tt0133093");
    context.insert("Original Title", "The Matrix");
    context.insert("Original Filename", "the.matrix.1999.1080p.mkv");
    context
}

#[test]
fn golden_movie_free_variables() {
    let context = movie_context();
    let cases = [
        ("{Movie Title}", "The Matrix"),
        ("{Release Year}", "1999"),
        ("{Year}", "1999"),
        ("{Quality Full}", "Bluray-1080p"),
        ("{Video Codec}", "x264"),
        ("{Audio Codec}", "DTS"),
        ("{Audio Channels}", "5.1"),
        ("{Release Group}", "GROUP"),
        ("{MediaInfo VideoCodec}", "AVC"),
        ("{MediaInfo AudioCodec}", "DTS-HD MA"),
        ("{MediaInfo AudioChannels}", "6"),
        ("{TmdbId}", "603"),
        ("{ImdbId}", "tt0133093"),
        ("{Original Title}", "The Matrix"),
        ("{Original Filename}", "the.matrix.1999.1080p.mkv"),
    ];
    for (template, expected) in cases {
        assert_eq!(context.render(template), expected, "template={template}");
    }
}

#[test]
fn golden_movie_full_line() {
    let context = movie_context();
    let template = "{Movie Title} ({Release Year}) [{Quality Full}][{Video Codec} {Audio Codec} {Audio Channels}]-{Release Group}";
    assert_eq!(
        context.render(template),
        "The Matrix (1999) [Bluray-1080p][x264 DTS 5.1]-GROUP"
    );
}

#[test]
fn golden_movie_constants() {
    let context = movie_context();
    assert_eq!(context.render(MOVIE_FOLDER_TEMPLATE), "The Matrix (1999)");
    assert_eq!(
        context.render(MOVIE_FILE_TEMPLATE),
        "The Matrix (1999) [Bluray-1080p]"
    );
}

#[test]
fn golden_movie_destination_full() {
    let metadata = ImportMetadata {
        title: "The Matrix".to_string(),
        original_title: Some("The Matrix".to_string()),
        year: Some(1999),
        quality_full: Some("Bluray-1080p".to_string()),
        video_codec: Some("x264".to_string()),
        audio_codec: Some("DTS".to_string()),
        audio_channels: Some("5.1".to_string()),
        release_group: Some("GROUP".to_string()),
        tmdb_id: Some(603),
        imdb_id: Some("tt0133093".to_string()),
        ..Default::default()
    };
    let path = build_destination(Path::new("/movies"), MediaKind::Movie, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/movies/The Matrix (1999)/The Matrix (1999) [Bluray-1080p]-GROUP.mkv")
    );
}

#[test]
fn golden_movie_without_group_or_quality() {
    let metadata = ImportMetadata {
        title: "Solaris".to_string(),
        year: Some(1972),
        ..Default::default()
    };
    let path = build_destination(Path::new("/movies"), MediaKind::Movie, &metadata, "MKV").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/movies/Solaris (1972)/Solaris (1972).MKV")
    );
}

#[test]
fn golden_movie_unicode_title() {
    let metadata = ImportMetadata {
        title: "Amélie".to_string(),
        year: Some(2001),
        quality_full: Some("Bluray-1080p".to_string()),
        ..Default::default()
    };
    let path = build_destination(Path::new("/movies"), MediaKind::Movie, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/movies/Amélie (2001)/Amélie (2001) [Bluray-1080p].mkv")
    );
}

#[test]
fn golden_movie_title_with_illegal_chars() {
    let metadata = ImportMetadata {
        title: "Face/Off: <Director's Cut>".to_string(),
        year: Some(1997),
        ..Default::default()
    };
    let path = build_destination(Path::new("/movies"), MediaKind::Movie, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/movies/FaceOff Director's Cut (1997)/FaceOff Director's Cut (1997).mkv")
    );
}

#[test]
fn golden_reserved_folder_names_are_prefixed() {
    let metadata = ImportMetadata {
        title: "Song".to_string(),
        track: Some(1),
        track_title: Some("Song".to_string()),
        album: Some("NUL".to_string()),
        artist: Some("CON".to_string()),
        ..Default::default()
    };
    let path = build_destination(Path::new("/music"), MediaKind::Music, &metadata, "mkv").unwrap();
    assert_eq!(path, PathBuf::from("/music/_CON/_NUL/01 - Song.mkv"));
}

#[test]
fn golden_series_standard() {
    let metadata = ImportMetadata {
        title: "Breaking Bad".to_string(),
        series_title: Some("Breaking Bad".to_string()),
        season: Some(1),
        episodes: vec![2],
        ..Default::default()
    };
    let path = build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/tv/Breaking Bad/Season 01/Breaking Bad - S01E02.mkv")
    );
}

#[test]
fn golden_series_season_padding() {
    let context = {
        let mut c = NamingContext::new();
        c.insert("Series Title", "Show");
        c.insert("season", "12");
        c.insert("episode", episode_var(&[7]));
        c
    };
    assert_eq!(context.render(SERIES_FILE_TEMPLATE), "Show - S12E07");
}

#[test]
fn golden_series_specials() {
    let metadata = ImportMetadata {
        title: "Show".to_string(),
        series_title: Some("Show".to_string()),
        season: Some(0),
        episodes: vec![3],
        ..Default::default()
    };
    let path = build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
    assert_eq!(path, PathBuf::from("/tv/Show/Specials/Show - S00E03.mkv"));
}

#[test]
fn golden_series_multi_episode() {
    let metadata = ImportMetadata {
        title: "Show".to_string(),
        series_title: Some("Show".to_string()),
        season: Some(1),
        episodes: vec![1, 2],
        ..Default::default()
    };
    let path = build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/tv/Show/Season 01/Show - S01E01-E02.mkv")
    );
}

#[test]
fn golden_series_multi_episode_three() {
    let metadata = ImportMetadata {
        title: "Show".to_string(),
        series_title: Some("Show".to_string()),
        season: Some(2),
        episodes: vec![1, 2, 4],
        ..Default::default()
    };
    let path = build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/tv/Show/Season 02/Show - S02E01-E02-E04.mkv")
    );
}

#[test]
fn golden_series_dated_episode() {
    let metadata = ImportMetadata {
        title: "The Daily Show".to_string(),
        series_title: Some("The Daily Show".to_string()),
        air_date: Some("2011-05-01".to_string()),
        ..Default::default()
    };
    let path = build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/tv/The Daily Show/Specials/The Daily Show - 2011-05-01.mkv")
    );
}

#[test]
fn golden_series_dated_template() {
    let mut context = NamingContext::new();
    context.insert("Series Title", "The Daily Show");
    context.insert("Air Date", "2011-05-01");
    assert_eq!(
        context.render(SERIES_DATED_TEMPLATE),
        "The Daily Show - 2011-05-01"
    );
}

#[test]
fn golden_anime_absolute() {
    let metadata = ImportMetadata {
        title: "One Piece".to_string(),
        series_title: Some("One Piece".to_string()),
        absolute: Some(7),
        ..Default::default()
    };
    let path = build_destination(Path::new("/anime"), MediaKind::Anime, &metadata, "mkv").unwrap();
    assert_eq!(path, PathBuf::from("/anime/One Piece/One Piece - 007.mkv"));
}

#[test]
fn golden_anime_absolute_large() {
    let metadata = ImportMetadata {
        title: "One Piece".to_string(),
        series_title: Some("One Piece".to_string()),
        absolute: Some(1086),
        ..Default::default()
    };
    let path = build_destination(Path::new("/anime"), MediaKind::Anime, &metadata, "mkv").unwrap();
    assert_eq!(path, PathBuf::from("/anime/One Piece/One Piece - 1086.mkv"));
}

#[test]
fn golden_anime_template() {
    let mut context = NamingContext::new();
    context.insert("Series Title", "One Piece");
    context.insert("absolute", "7");
    assert_eq!(context.render(ANIME_FILE_TEMPLATE), "One Piece - 007");
}

#[test]
fn golden_anime_falls_back_to_series_template() {
    let metadata = ImportMetadata {
        title: "Show".to_string(),
        series_title: Some("Show".to_string()),
        season: Some(1),
        episodes: vec![2],
        ..Default::default()
    };
    let path = build_destination(Path::new("/anime"), MediaKind::Anime, &metadata, "mkv").unwrap();
    assert_eq!(path, PathBuf::from("/anime/Show/Show - S01E02.mkv"));
}

#[test]
fn golden_music_single_disc() {
    let metadata = ImportMetadata {
        title: "Song".to_string(),
        track: Some(3),
        track_title: Some("Song".to_string()),
        album: Some("Album".to_string()),
        artist: Some("Artist".to_string()),
        ..Default::default()
    };
    let path = build_destination(Path::new("/music"), MediaKind::Music, &metadata, "flac").unwrap();
    assert_eq!(path, PathBuf::from("/music/Artist/Album/03 - Song.flac"));
}

#[test]
fn golden_music_multi_disc() {
    let metadata = ImportMetadata {
        title: "Song".to_string(),
        track: Some(3),
        track_title: Some("Song".to_string()),
        album: Some("Album".to_string()),
        artist: Some("Artist".to_string()),
        medium: Some(2),
        medium_count: Some(2),
        ..Default::default()
    };
    let path = build_destination(Path::new("/music"), MediaKind::Music, &metadata, "flac").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/music/Artist/Album/CD02/03 - Song.flac")
    );
}

#[test]
fn golden_music_track_padding() {
    let mut context = NamingContext::new();
    context.insert("track", "7");
    context.insert("Track Title", "Song");
    assert_eq!(context.render(MUSIC_FILE_TEMPLATE), "07 - Song");
}

#[test]
fn golden_music_folder_template() {
    let mut context = NamingContext::new();
    context.insert("Artist", "Artist");
    context.insert("Album", "Album");
    assert_eq!(context.render(MUSIC_FOLDER_TEMPLATE), "Artist/Album");
}

#[test]
fn golden_music_disc_template() {
    assert_eq!(music_disc_template(1), MUSIC_FILE_TEMPLATE);
    assert_eq!(
        music_disc_template(2),
        "CD{medium:00}/{track:00} - {Track Title}"
    );
}

#[test]
fn golden_music_missing_metadata_fallbacks() {
    let metadata = ImportMetadata::default();
    let path = build_destination(Path::new("/music"), MediaKind::Track, &metadata, "mp3").unwrap();
    assert_eq!(
        path,
        PathBuf::from("/music/Unknown Artist/Unknown Album/_.mp3")
    );
}

#[test]
fn golden_subtitle_suffixes() {
    assert_eq!(subtitle_suffix("fr", false), ".fr.srt");
    assert_eq!(subtitle_suffix("en", true), ".en.forced.srt");
    assert_eq!(subtitle_suffix("pt-BR", false), ".pt-BR.srt");
}

#[test]
fn golden_subtitle_paths() {
    let video = Path::new("/media/Movie.mkv");
    assert_eq!(
        subtitle_path(video, "fr", false),
        PathBuf::from("/media/Movie.fr.srt")
    );
    assert_eq!(
        subtitle_path(video, "en", true),
        PathBuf::from("/media/Movie.en.forced.srt")
    );
}

#[test]
fn golden_episode_helpers() {
    assert_eq!(episode_var(&[]), "");
    assert_eq!(episode_var(&[3]), "03");
    assert_eq!(episode_var(&[1, 2]), "01-E02");
    assert_eq!(episode_var(&[1, 2, 4]), "01-E02-E04");
    assert_eq!(episode_tag(0, &[5]), "S00E05");
    assert_eq!(episode_tag(1, &[1, 2]), "S01E01-E02");
}

#[test]
fn golden_padding_helpers() {
    assert_eq!(format_season(0), "00");
    assert_eq!(format_season(1), "01");
    assert_eq!(format_season(12), "12");
    assert_eq!(format_medium(1), "01");
    assert_eq!(format_medium(10), "10");
}

#[test]
fn golden_sanitize_forbidden_chars() {
    assert_eq!(sanitize("a<>:\"/\\|?*b").unwrap(), "ab");
    assert_eq!(sanitize("normal name").unwrap(), "normal name");
}

#[test]
fn golden_sanitize_trailing() {
    assert_eq!(sanitize("trailing.  ").unwrap(), "trailing");
    assert_eq!(sanitize("foo.").unwrap(), "foo");
    assert_eq!(sanitize("foo ").unwrap(), "foo");
    assert_eq!(sanitize("...").unwrap(), "_");
}

#[test]
fn golden_sanitize_empty_and_control() {
    assert_eq!(sanitize("").unwrap(), "_");
    assert_eq!(sanitize("a\u{0000}b\tc").unwrap(), "abc");
    assert_eq!(sanitize("\n\r").unwrap(), "_");
}

#[test]
fn golden_sanitize_reserved() {
    for name in [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM9", "LPT1", "LPT9", "con", "Com5", "CON.txt",
    ] {
        assert!(sanitize(name).is_err(), "{name} must be reserved");
    }
}

#[test]
fn golden_sanitize_not_reserved() {
    for name in ["CONSOLE", "COM10", "LPT0", "NULL", "CON_", "COM"] {
        assert!(sanitize(name).is_ok(), "{name} must not be reserved");
    }
}

#[test]
fn golden_sanitize_relaxed_reserved() {
    assert_eq!(sanitize_relaxed("CON"), "_CON");
    assert_eq!(sanitize_relaxed("COM1.mkv"), "_COM1.mkv");
    assert_eq!(sanitize_relaxed("LPT9"), "_LPT9");
    assert_eq!(sanitize_relaxed("normal"), "normal");
}

#[test]
fn golden_sanitize_truncation() {
    let ascii = "a".repeat(255);
    assert_eq!(sanitize(&ascii).unwrap(), ascii);

    let long = "a".repeat(300);
    assert_eq!(sanitize(&long).unwrap().len(), 255);

    let unicode = "é".repeat(200);
    let out = sanitize(&unicode).unwrap();
    assert!(out.len() <= 255);
    assert_eq!(out.len() % 2, 0);

    let emoji = "😀".repeat(100);
    let out = sanitize(&emoji).unwrap();
    assert!(out.len() <= 255);
    assert!(std::str::from_utf8(out.as_bytes()).is_ok());
}

#[test]
fn golden_sanitize_truncation_does_not_leave_trailing_space() {
    let input = format!("{} ", "a".repeat(300));
    let out = sanitize(&input).unwrap();
    assert!(out.len() <= 255);
    assert!(!out.ends_with(' '));
    assert!(!out.ends_with('.'));
}

#[test]
fn golden_render_unknown_variable_is_empty() {
    let context = NamingContext::new();
    assert_eq!(context.render("a{Missing}b"), "ab");
    assert_eq!(context.render("a{Missing:00}b"), "ab");
}

#[test]
fn golden_render_plain_map() {
    let mut vars = BTreeMap::new();
    vars.insert("season".to_string(), "1".to_string());
    vars.insert("episode".to_string(), "2".to_string());
    assert_eq!(render("S{season:00}E{episode:00}", &vars), "S01E02");
}

#[test]
fn golden_render_non_integer_padding_is_ignored() {
    let mut context = NamingContext::new();
    context.insert("Audio Channels", "5.1");
    assert_eq!(context.render("{Audio Channels:00}"), "5.1");
}

#[test]
fn golden_render_unclosed_brace_is_literal() {
    let context = NamingContext::new();
    assert_eq!(context.render("a{unclosed"), "a{unclosed");
}
