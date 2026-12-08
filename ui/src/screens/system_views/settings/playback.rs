//! Player preferences. The player's own settings panel shows these same controls.

use super::{ChipAction, chips, group};
use crate::State;
use crate::i18n::MEDIA_LANGUAGES;
use rune::{El, col};
use rune_kit::{Kit, Slider};

pub const QUALITIES: [(&str, &str); 6] = [
    ("auto", "Automatic"),
    ("source", "Original"),
    ("1080p", "1080p"),
    ("720p", "720p"),
    ("480p", "480p"),
    ("360p", "360p"),
];
pub const SPEEDS: [(&str, &str); 3] = [
    ("fast", "Fast start"),
    ("balanced", "Balanced"),
    ("quality", "Best picture"),
];
const RESUME: [(&str, &str); 3] = [
    ("ask", "Ask"),
    ("resume", "Resume"),
    ("start_over", "Start over"),
];

/// Choices from `(value, label)` pairs; `pick` stores the pressed one, then it is saved.
fn choices<T: Clone + 'static, C: PartialEq<T>>(
    current: C,
    options: impl IntoIterator<Item = (T, &'static str)>,
    pick: fn(&mut State, T),
) -> Vec<(String, bool, ChipAction)> {
    options
        .into_iter()
        .map(|(value, label)| {
            let active = current == value;
            let action: ChipAction = Box::new(move |state: &mut State| {
                pick(state, value.clone());
                save(state);
            });
            (label.to_string(), active, action)
        })
        .collect()
}

/// Quality, start-up and player behaviour.
pub fn controls(state: &State, kit: &Kit) -> El {
    let settings = &state.player_settings;
    let volume = Slider::new("settings-volume", settings.volume as f32)
        .range(0.0..=1.0)
        .width(220.0)
        .label("Default volume")
        .on_change(|state: &mut State, value, _done| {
            state.player_settings.volume = f64::from(value);
            save(state);
        })
        .build(kit);
    col()
        .w_full()
        .gap(16.0)
        .child(
            group(kit, "Picture", "")
                .child(chips(
                    kit,
                    "Quality",
                    choices(settings.quality.as_str(), QUALITIES, |s, v| {
                        s.player_settings.quality = v.to_string()
                    }),
                ))
                .child(chips(
                    kit,
                    "When converting, favour",
                    choices(settings.speed.as_str(), SPEEDS, |s, v| {
                        s.player_settings.speed = v.to_string()
                    }),
                )),
        )
        .child(
            group(kit, "Starting and finishing", "")
                .child(chips(
                    kit,
                    "A started video",
                    choices(settings.resume_behavior.as_str(), RESUME, |s, v| {
                        s.player_settings.resume_behavior = v.to_string()
                    }),
                ))
                .child(chips(
                    kit,
                    "Play the next episode",
                    choices(
                        settings.autoplay_next,
                        [(true, "Automatically"), (false, "Never")],
                        |s, v| s.player_settings.autoplay_next = v,
                    ),
                )),
        )
        .child(
            group(kit, "Player", "")
                .child(chips(
                    kit,
                    "Controls",
                    choices(
                        settings.auto_hide,
                        [(true, "Hide while playing"), (false, "Always show")],
                        |s, v| s.player_settings.auto_hide = v,
                    ),
                ))
                .child(volume),
        )
}

/// Preferred audio and subtitle languages.
pub fn languages(state: &State, kit: &Kit) -> El {
    let settings = &state.player_settings;
    let names = || MEDIA_LANGUAGES.iter().map(|(code, name, _)| (*code, *name));
    col()
        .w_full()
        .gap(16.0)
        .child(
            group(
                kit,
                "Audio",
                "Played when the file has it. Otherwise the file's default track plays.",
            )
            .child(chips(
                kit,
                "Preferred language",
                choices(
                    settings.audio_language.as_str(),
                    std::iter::once(("", "File default")).chain(names()),
                    |s, v| s.player_settings.audio_language = v.to_string(),
                ),
            )),
        )
        .child(
            group(
                kit,
                "Library titles",
                "Titles and overviews come from TMDB translations when the item has them.",
            )
            .child(chips(
                kit,
                "Show titles in",
                choices(
                    settings.metadata_language.as_str(),
                    std::iter::once(("", "Original")).chain(names()),
                    |s, v| s.player_settings.metadata_language = v.to_string(),
                ),
            )),
        )
        .child(
            group(
                kit,
                "Subtitles",
                "Turned on when the file or a downloaded subtitle has this language.",
            )
            .child(chips(
                kit,
                "Show subtitles in",
                choices(
                    settings.subtitle_language.as_str(),
                    std::iter::once(("", "Off")).chain(names()),
                    |s, v| s.player_settings.subtitle_language = v.to_string(),
                ),
            )),
        )
}

/// Store the player preferences on the server.
pub fn save(state: &mut State) {
    let settings = &state.player_settings;
    let body = serde_json::json!({
        "user": "default",
        "quality": settings.quality,
        "speed": settings.speed,
        "resume_behavior": settings.resume_behavior,
        "autoplay_next": settings.autoplay_next,
        "volume": settings.volume,
        "auto_hide": settings.auto_hide,
        "audio_language": settings.audio_language,
        "subtitle_language": settings.subtitle_language,
        "metadata_language": settings.metadata_language,
    })
    .to_string();
    crate::client::spawn_post_json("player-settings", body, |state, response| {
        if response.contains("error") {
            state.status = format!("Could not save: {response}");
        }
    });
}
