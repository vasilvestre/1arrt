#![cfg(feature = "arr")]
use onerarrt::indexers::Release;
use onerarrt::quality::{
    self, MB, QualityProfile, builtin_profile, builtin_profiles, parse_size, rank, save_profile,
    score, seed_builtin_profiles, stored_profile_body, stored_profiles,
};
use onerarrt::rss;

const GB: u64 = 1_000 * 1_000 * 1_000;

fn release(title: &str, size: u64) -> Release {
    Release {
        title: title.to_string(),
        download_url: format!("https://indexer.test/download/{}", title.len()),
        size,
        indexer: "test".to_string(),
        quality_hint: None,
        magnet: None,
    }
}

struct Case {
    title: &'static str,
    size: u64,
    accepted: bool,
    total: i32,
    reason: &'static str,
}

fn check_cases(profile: &QualityProfile, cases: &[Case]) {
    for case in cases {
        let value = score(profile, &release(case.title, case.size));
        assert_eq!(
            value.rejected.is_none(),
            case.accepted,
            "{} -> {value:?}",
            case.title
        );
        assert_eq!(value.total, case.total, "{} -> {value:?}", case.title);
        if case.accepted {
            assert!(value.reason.starts_with("accepted"), "{}", case.title);
        } else {
            assert!(
                value
                    .rejected
                    .as_deref()
                    .is_some_and(|reason| reason.contains(case.reason)),
                "{} expected reason containing {:?}, got {value:?}",
                case.title,
                case.reason
            );
        }
    }
}

#[test]
fn loads_profiles_from_directory() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/domain/quality/profiles");
    let profiles = QualityProfile::load_dir(dir).unwrap();
    let names: Vec<_> = profiles.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Anime",
            "Bilingual 1080p",
            "French 1080p",
            "HD 1080p",
            "UHD 2160p"
        ]
    );

    let hd = profiles
        .iter()
        .find(|item| item.name == "HD 1080p")
        .unwrap();
    assert_eq!(hd.cutoff, Some(quality::Quality::Hd1080p));
    assert_eq!(
        hd.allowed,
        [
            quality::Quality::Sd480p,
            quality::Quality::Sd576p,
            quality::Quality::Hd720p,
            quality::Quality::Hd1080p,
        ]
    );
    assert!(hd.upgrade_allowed);
    assert_eq!(hd.languages, ["en", "multi"]);
    let range = hd.sizes.get(&quality::Quality::Hd1080p).unwrap();
    assert_eq!(range.min, GB);
    assert_eq!(range.max, 20 * GB);
    assert!(hd.cutoff_reached(quality::Quality::Hd1080p));
    assert!(!hd.cutoff_reached(quality::Quality::Hd720p));
    assert!(
        hd.custom_formats
            .iter()
            .any(|format| format.name == "cam" && format.forbidden)
    );
}

#[test]
fn loads_builtin_profiles() {
    let profiles = builtin_profiles().unwrap();
    assert_eq!(profiles.len(), 5);
    assert_eq!(builtin_profile("anime").unwrap().name, "Anime");
    assert_eq!(
        builtin_profile("bilingual-1080p").unwrap().name,
        "Bilingual 1080p"
    );
    assert_eq!(builtin_profile("fr-1080p").unwrap().name, "French 1080p");
    assert!(builtin_profile("missing").is_err());
}

#[test]
fn parses_sizes() {
    assert_eq!(parse_size("1GB"), Some(GB));
    assert_eq!(parse_size("1.5 GB"), Some(GB + GB / 2));
    assert_eq!(parse_size("700MB"), Some(700 * MB));
    assert_eq!(parse_size("1024"), Some(1_024));
    assert_eq!(parse_size("2GiB"), Some(2 * 1_024 * 1_024 * 1_024));
    assert_eq!(parse_size("nope"), None);
}

#[test]
fn scores_hd_profile_table() {
    let profile = builtin_profile("hd-1080p").unwrap();
    let cases = [
        Case {
            title: "The.Matrix.1999.1080p.BluRay.x264-GROUP",
            size: 8 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        Case {
            title: "The.Matrix.1999.1080p.BluRay.x265-GROUP",
            size: 8 * GB,
            accepted: true,
            total: 25,
            reason: "",
        },
        Case {
            title: "The.Matrix.1999.2160p.BluRay.x265-GROUP",
            size: 20 * GB,
            accepted: false,
            total: 25,
            reason: "quality not allowed",
        },
        Case {
            title: "Movie.2020.1080p.CAM.x264",
            size: GB + GB / 2,
            accepted: false,
            total: 5,
            reason: "forbidden format: cam",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264",
            size: 500 * MB,
            accepted: false,
            total: 15,
            reason: "size below minimum",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264",
            size: 25 * GB,
            accepted: false,
            total: 15,
            reason: "size above maximum",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.ITA.x264",
            size: 8 * GB,
            accepted: false,
            total: 15,
            reason: "language not allowed: it",
        },
        Case {
            title: "Movie.2020.720p.BluRay.x264",
            size: 3 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        Case {
            title: "Movie.2020.480p.BluRay.x264",
            size: GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.WEB-DL.x264",
            size: 2 * GB,
            accepted: true,
            total: 11,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x265.HDR10",
            size: 8 * GB,
            accepted: true,
            total: 33,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x265.DV",
            size: 8 * GB,
            accepted: true,
            total: 37,
            reason: "",
        },
        Case {
            title: "Movie.2020.Extended.1080p.BluRay.x265",
            size: 8 * GB,
            accepted: true,
            total: 29,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264.PROPER",
            size: 8 * GB,
            accepted: true,
            total: 20,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264.ENG",
            size: 8 * GB,
            accepted: true,
            total: 18,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264.MULTI",
            size: 8 * GB,
            accepted: true,
            // MULTi counts as English for the `english` custom format (+3).
            total: 20,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.REMUX.x265",
            size: 15 * GB,
            accepted: true,
            total: 35,
            reason: "",
        },
        Case {
            title: "Movie.2020.720p.BluRay.x264",
            size: 500 * MB,
            accepted: false,
            total: 15,
            reason: "size below minimum",
        },
        Case {
            title: "Movie.2020.Unknown.Source",
            size: 8 * GB,
            accepted: false,
            total: 0,
            reason: "quality not allowed: unknown",
        },
        Case {
            title: "Movie.2020.1080p.TS.x264",
            size: GB + GB / 2,
            accepted: false,
            total: 5,
            reason: "forbidden format: telesync",
        },
        Case {
            title: "Movie.2020.1080p.WEBRip.x264",
            size: 2 * GB,
            accepted: true,
            total: 5,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.AV1",
            size: 8 * GB,
            accepted: true,
            total: 10,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264.DTS",
            size: 8 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264.MULTI.ENG",
            size: 8 * GB,
            accepted: true,
            total: 20,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264-NTB",
            size: 8 * GB,
            accepted: true,
            total: 22,
            reason: "",
        },
        Case {
            title: "Scream.2022.1080p.BluRay.x264",
            size: 8 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
    ];
    check_cases(&profile, &cases);

    let value = score(
        &profile,
        &release("The.Matrix.1999.1080p.BluRay.x265-GROUP", 8 * GB),
    );
    assert_eq!(value.matched_formats, ["x265", "bluray"]);
}

#[test]
fn scores_uhd_profile_table() {
    let profile = builtin_profile("uhd-2160p").unwrap();
    let cases = [
        Case {
            title: "Movie.2020.2160p.REMUX.BluRay.x265.DV.TrueHD.7.1.Atmos",
            size: 50 * GB,
            accepted: true,
            total: 72,
            reason: "",
        },
        Case {
            title: "Movie.2020.2160p.WEB-DL.x265.HDR10",
            size: 20 * GB,
            accepted: true,
            total: 30,
            reason: "",
        },
        Case {
            title: "Movie.2020.1080p.BluRay.x264",
            size: 8 * GB,
            accepted: false,
            total: 10,
            reason: "quality not allowed",
        },
        Case {
            title: "Movie.2020.2160p.BluRay.x265",
            size: 4 * GB,
            accepted: false,
            total: 25,
            reason: "size below minimum",
        },
        Case {
            title: "Movie.2020.2160p.WEB-DL.AV1.DTS-HD.5.1",
            size: 20 * GB,
            accepted: true,
            total: 29,
            reason: "",
        },
        Case {
            title: "Movie.2020.2160p.CAM.x265",
            size: 20 * GB,
            accepted: false,
            total: 15,
            reason: "forbidden format: cam",
        },
        Case {
            title: "Movie.2020.2160p.WEB-DL.x265.ITA",
            size: 20 * GB,
            accepted: false,
            total: 20,
            reason: "language not allowed: it",
        },
    ];
    check_cases(&profile, &cases);
}

#[test]
fn scores_anime_profile_table() {
    let profile = builtin_profile("anime").unwrap();
    let cases = [
        Case {
            title: "[Group] Show S01E01 [1080p][x265][JPN][Dual-Audio][Subbed]",
            size: GB + GB / 2,
            accepted: true,
            total: 23,
            reason: "",
        },
        Case {
            title: "Show.S02E05.720p.BluRay.x264.JPN",
            size: GB,
            accepted: true,
            total: 18,
            reason: "",
        },
        Case {
            title: "Show.S02E06.1080p.WEB-DL.x265.ENG",
            size: 2 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        Case {
            title: "Show.S02E07.1080p.CAM.x264",
            size: GB,
            accepted: false,
            total: 5,
            reason: "forbidden format: cam",
        },
        Case {
            title: "Show.S02E08.2160p.BluRay.x265",
            size: 4 * GB,
            accepted: false,
            total: 20,
            reason: "quality not allowed",
        },
        Case {
            title: "Show.S02E09.1080p.BluRay.x264",
            size: 50 * MB,
            accepted: false,
            total: 15,
            reason: "size below minimum",
        },
        Case {
            title: "Show.S02E10.1080p.WEB-DL.x265.FRE",
            size: 2 * GB,
            accepted: false,
            total: 15,
            reason: "language not allowed: fr",
        },
        Case {
            title: "Show.S02E11.1080p.BluRay.x265.JPN.Dual-Audio",
            size: GB + GB / 2,
            accepted: true,
            total: 31,
            reason: "",
        },
    ];
    check_cases(&profile, &cases);
}

#[test]
fn french_profile_prefers_the_dub_and_falls_back_to_subtitles() {
    let profile = builtin_profile("fr-1080p").unwrap();
    let cases = [
        // French dub: first tier.
        Case {
            title: "Show.S01E01.1080p.WEB-DL.TRUEFRENCH.x264-GROUP",
            size: 2 * GB,
            accepted: true,
            total: 35,
            reason: "",
        },
        // Dual audio counts as French audio, so a French + original release
        // lands on the first tier too.
        Case {
            title: "Attack.On.Titan.S04E29.1080p.CR.WEB-DL.DUAL.DDP2.0.H.264-Dooky",
            size: 3 * GB,
            accepted: true,
            total: 35,
            reason: "",
        },
        // No French dub for that season: French subtitles over the original
        // audio are the fallback instead of an empty season.
        Case {
            title: "Attack.On.Titan.S04E29.1080p.WEB-DL.VOSTFR.x264-GROUP",
            size: 3 * GB,
            accepted: true,
            total: 15,
            reason: "",
        },
        // English only, no French track and no French subtitles.
        Case {
            title: "Show.S01E01.1080p.WEB-DL.ENG.x264-GROUP",
            size: 2 * GB,
            accepted: false,
            total: 5,
            reason: "language not preferred: en",
        },
        Case {
            title: "Show.S01E01.2160p.WEB-DL.TRUEFRENCH.x265-GROUP",
            size: 5 * GB,
            accepted: false,
            total: 40,
            reason: "quality not allowed",
        },
    ];
    check_cases(&profile, &cases);

    let dubbed = score(
        &profile,
        &release("Show.S01E01.1080p.WEB-DL.TRUEFRENCH.x264-GROUP", 2 * GB),
    );
    assert!(dubbed.reason.contains("French audio"), "{dubbed:?}");
    let subbed = score(
        &profile,
        &release("Show.S01E01.1080p.WEB-DL.VOSTFR.x264-GROUP", 2 * GB),
    );
    assert!(subbed.reason.contains("French subtitles"), "{subbed:?}");
}

#[test]
fn the_audio_check_follows_the_matched_language_tier() {
    let profile = builtin_profile("fr-1080p").unwrap();
    // A French dub must really carry a French track.
    assert_eq!(
        profile.required_audio_for("Show.S01E01.1080p.WEB-DL.TRUEFRENCH.x264-GROUP"),
        ["fr"]
    );
    // The subtitle fallback asks for no French audio, so it imports.
    assert!(
        profile
            .required_audio_for("Show.S01E01.1080p.WEB-DL.VOSTFR.x264-GROUP")
            .is_empty()
    );

    // A profile with no tiers keeps its flat `required_audio`.
    let bilingual = builtin_profile("bilingual-1080p").unwrap();
    assert_eq!(
        bilingual.required_audio_for("Show.S01E01.1080p.WEB-DL.ENG.x264-GROUP"),
        ["en", "es-419"]
    );
}

#[test]
fn every_custom_format_criterion_matches() {
    let profile = QualityProfile::from_toml_str(
        r#"
name = "Criteria"
allowed = ["1080p"]

[[custom_formats]]
name = "everything"
score = 7
regex = "(?i)special"
source = "web-dl"
resolution = "1080p"
video_codec = "x265"
audio_codec = "eac3"
channels = "5.1"
hdr = "hdr10"
release_group = "NTB"
edition = "extended"
language = "en"
"#,
    )
    .unwrap();

    let matched = release(
        "Movie.Extended.Special.1080p.WEB-DL.x265.DDP5.1.HDR10.ENG-NTB",
        2 * GB,
    );
    let value = score(&profile, &matched);
    assert_eq!(value.total, 7, "{value:?}");
    assert_eq!(value.matched_formats, ["everything"]);

    let missed = release(
        "Movie.Extended.Special.1080p.WEB-DL.x264.DDP5.1.HDR10.ENG-NTB",
        2 * GB,
    );
    assert_eq!(score(&profile, &missed).total, 0);
}

#[test]
fn ranks_deterministically() {
    let profile = builtin_profile("hd-1080p").unwrap();
    let releases = vec![
        release("Alpha.1080p.WEB-DL.x264", 2 * GB),
        release("Beta.1080p.BluRay.x265", 8 * GB),
        release("Gamma.1080p.BluRay.x265", 8 * GB),
        release("Delta.1080p.BluRay.x265", 10 * GB),
        release("Epsilon.1080p.CAM.x264", 9 * GB),
    ];
    let ranked = rank(&profile, &releases);
    let titles: Vec<_> = ranked.iter().map(|(item, _)| item.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Delta.1080p.BluRay.x265",
            "Beta.1080p.BluRay.x265",
            "Gamma.1080p.BluRay.x265",
            "Alpha.1080p.WEB-DL.x264",
            "Epsilon.1080p.CAM.x264",
        ]
    );
    assert!(ranked[4].1.rejected.is_some());

    let again = rank(&profile, &releases);
    assert_eq!(ranked, again);
}

#[test]
fn rejects_bad_profile_toml() {
    let bad_regex = r#"
name = "bad"
[[custom_formats]]
name = "broken"
regex = "("
"#;
    assert!(QualityProfile::from_toml_str(bad_regex).is_err());

    let no_criteria = r#"
name = "bad"
[[custom_formats]]
name = "empty"
score = 1
"#;
    assert!(QualityProfile::from_toml_str(no_criteria).is_err());
}

const RSS_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Test feed</title>
    <item>
      <title>Show.S01E01.1080p.WEB-DL.x264-GROUP</title>
      <link>https://indexer.test/download/1</link>
      <enclosure url="https://indexer.test/download/1.torrent" length="1500000000" type="application/x-bittorrent"/>
      <torznab:attr name="size" value="1500000000"/>
    </item>
    <item>
      <title>Show.S01E02.2160p.WEB-DL.x265-GROUP</title>
      <guid>magnet:?xt=urn:btih:abc123</guid>
      <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:abc123"/>
    </item>
    <item>
      <title>Show.S01E03.720p.HDTV.x264</title>
      <guid isPermaLink="false">opaque-guid</guid>
    </item>
  </channel>
</rss>"#;

#[test]
fn parses_rss_fixture() {
    let releases = rss::parse_rss_xml(RSS_FIXTURE, "fixture").unwrap();
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0].title, "Show.S01E01.1080p.WEB-DL.x264-GROUP");
    assert_eq!(
        releases[0].download_url,
        "https://indexer.test/download/1.torrent"
    );
    assert_eq!(releases[0].size, 1_500_000_000);
    assert_eq!(releases[0].quality_hint.as_deref(), Some("1080p"));
    assert_eq!(releases[1].title, "Show.S01E02.2160p.WEB-DL.x265-GROUP");
    assert_eq!(releases[1].download_url, "magnet:?xt=urn:btih:abc123");
    assert!(releases[1].magnet.is_some());
}

#[test]
fn builds_rss_urls() {
    let tv = rss::build_url(
        "https://indexer.test/api",
        &rss::RssQuery::tv([5000, 5030]).with_api_key("secret"),
    )
    .unwrap();
    assert!(tv.contains("t=tvsearch"), "{tv}");
    assert!(tv.contains("cat=5000%2C5030"), "{tv}");
    assert!(tv.contains("apikey=secret"), "{tv}");

    let search =
        rss::build_url("https://indexer.test", &rss::RssQuery::search("the matrix")).unwrap();
    assert!(search.starts_with("https://indexer.test/api?"), "{search}");
    assert!(search.contains("t=search"), "{search}");
    assert!(search.contains("q=the+matrix"), "{search}");
}

#[tokio::test]
async fn stores_and_seeds_profiles() {
    use sqlx::sqlite::SqlitePoolOptions;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::query(include_str!("../migrations/0005_profiles.sql"))
        .execute(&pool)
        .await
        .unwrap();

    let body = include_str!("../src/domain/quality/profiles/hd-1080p.toml");
    save_profile(&pool, "hd-1080p", body).await.unwrap();
    assert_eq!(
        stored_profile_body(&pool, "hd-1080p")
            .await
            .unwrap()
            .as_deref(),
        Some(body)
    );
    assert_eq!(stored_profile_body(&pool, "missing").await.unwrap(), None);

    let written = seed_builtin_profiles(&pool).await.unwrap();
    assert_eq!(written, 5);
    let rows = stored_profiles(&pool).await.unwrap();
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "anime",
            "bilingual-1080p",
            "fr-1080p",
            "hd-1080p",
            "uhd-2160p"
        ]
    );
    assert!(rows.iter().all(|row| row.updated_at.is_some()));

    // A cap saved by an older UI holds the display name; it still resolves.
    let by_name = onerarrt::quality::resolve_profile(&pool, "French 1080p")
        .await
        .unwrap();
    assert_eq!(by_name.name, "French 1080p");
}

mod basic_ranking {
    use onerarrt::indexers::Release;
    use onerarrt::quality::{builtin_profile, rank};

    fn release(title: &str) -> Release {
        Release {
            title: title.to_string(),
            download_url: "https://indexer.test/download/1".to_string(),
            size: 5_000_000_000,
            indexer: "test".to_string(),
            quality_hint: None,
            magnet: None,
        }
    }

    #[test]
    fn deterministic_ranking() {
        let profile = builtin_profile("hd-1080p").unwrap();
        let releases = vec![
            release("Movie.2020.1080p.BluRay.x264-GROUP"),
            release("Movie.2020.1080p.BluRay.x265-GROUP"),
        ];
        let ranked = rank(&profile, &releases);
        assert_eq!(ranked[0].0.title, "Movie.2020.1080p.BluRay.x265-GROUP");
        assert!(ranked[0].1.rejected.is_none());
        assert_eq!(ranked[0].1.total, 25);
    }
}

#[test]
fn bilingual_profile_requires_english_and_latino_audio() {
    let profile = builtin_profile("bilingual-1080p").expect("bilingual builtin");
    assert_eq!(profile.required_audio, ["en", "es-419"]);

    for title in [
        "Movie.2024.1080p.WEB-DL.DDP5.1.H.264-ENG-LATINO",
        "Movie.2024.MULTi.1080p.WEB-DL.DDP5.1.H.264-GRP",
        "Movie.2024.1080p.WEB-DL.Latino.ENG-GRP",
    ] {
        let value = score(&profile, &release(title, 5 * GB));
        assert!(value.rejected.is_none(), "{title} -> {value:?}");
    }

    for (title, reason) in [
        (
            "Movie.2024.1080p.WEB-DL.DDP5.1.H.264-GRP",
            "missing required audio",
        ),
        (
            "Movie.2024.1080p.WEB-DL.Latino-GRP",
            "missing required audio",
        ),
        ("Movie.2024.1080p.WEB-DL.Castellano.ENG-GRP", "not allowed"),
    ] {
        let value = score(&profile, &release(title, 5 * GB));
        assert!(
            value
                .rejected
                .as_deref()
                .is_some_and(|rejected| rejected.contains(reason)),
            "{title} -> {value:?}"
        );
    }
}

#[test]
fn spanish_variants_and_multi_satisfy_languages() {
    use onerarrt::quality::{canonical_language, language_satisfies, missing_languages};

    assert_eq!(canonical_language("spa"), Some("es"));
    assert_eq!(canonical_language("es-MX"), Some("es-419"));
    assert_eq!(canonical_language("es-ES"), Some("es-ES"));
    assert!(language_satisfies("en", &["multi"]));
    assert!(language_satisfies("es-419", &["es"]));
    assert!(!language_satisfies("es-419", &["es-ES"]));
    assert_eq!(
        missing_languages(&["en".to_string(), "es-419".to_string()], &["en", "es-ES"]),
        vec!["es-419".to_string()]
    );
}
