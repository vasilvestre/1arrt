//! Minimal UI translations.
//!
//! The dictionary covers navigation and page chrome. Unknown keys fall back to
//! the English text, so a missing translation never renders an empty label.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Fr => "Français",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }
}

/// Translate `key`, falling back to the key itself.
pub fn t(lang: Lang, key: &str) -> String {
    match (lang, key) {
        (Lang::Fr, "Home") => "Accueil".into(),
        (Lang::Fr, "Library") => "Bibliothèque".into(),
        (Lang::Fr, "Discover") => "Découvrir".into(),
        (Lang::Fr, "Search") => "Recherche".into(),
        (Lang::Fr, "Calendar") => "Calendrier".into(),
        (Lang::Fr, "Wanted") => "Recherchés".into(),
        (Lang::Fr, "Subtitles") => "Sous-titres".into(),
        (Lang::Fr, "Collections") => "Collections".into(),
        (Lang::Fr, "Studios") => "Studios".into(),
        (Lang::Fr, "Import Lists") => "Listes d'import".into(),
        (Lang::Fr, "Activity") => "Activité".into(),
        (Lang::Fr, "Downloads") => "Téléchargements".into(),
        (Lang::Fr, "Requests") => "Demandes".into(),
        (Lang::Fr, "Tasks") => "Tâches".into(),
        (Lang::Fr, "System") => "Système".into(),
        (Lang::Fr, "Settings") => "Paramètres".into(),
        (Lang::Fr, "Player") => "Lecteur".into(),
        (Lang::Fr, "Login") => "Connexion".into(),
        (Lang::Fr, "Item details") => "Détails".into(),
        (Lang::Fr, "ItemDetail") => "Détails".into(),
        (Lang::Fr, "Seasons") => "Saisons".into(),
        (Lang::Fr, "Continue watching and recently added") => "Reprendre et ajouts récents".into(),
        (Lang::Fr, "Browse your media") => "Parcourir vos médias".into(),
        (Lang::Fr, "Sign in to your library") => "Connectez-vous à votre bibliothèque".into(),
        (Lang::Fr, "Find releases across indexers") => {
            "Trouver des versions sur les indexeurs".into()
        }
        (Lang::Fr, "Search TMDB metadata and confirm filename matches") => {
            "Rechercher des métadonnées TMDB".into()
        }
        (Lang::Fr, "Upcoming releases") => "Sorties à venir".into(),
        (Lang::Fr, "Monitored items missing from disk") => "Éléments manquants".into(),
        (Lang::Fr, "Detected subtitle sidecars") => "Sous-titres détectés".into(),
        (Lang::Fr, "Movie collections") => "Collections de films".into(),
        (Lang::Fr, "Studios and networks") => "Studios et réseaux".into(),
        (Lang::Fr, "Trakt/IMDb/TMDB/TVDB/RSS lists") => "Listes Trakt/IMDb/TMDB/TVDB/RSS".into(),
        (Lang::Fr, "Active download queue") => "File de téléchargement".into(),
        (Lang::Fr, "Request new media") => "Demander un média".into(),
        (Lang::Fr, "Configure indexers, clients and roots") => {
            "Configurer indexeurs, clients et racines".into()
        }
        (Lang::Fr, "Scheduled background tasks") => "Tâches planifiées".into(),
        (Lang::Fr, "Playback") => "Lecture".into(),
        (Lang::Fr, "Language") => "Langue".into(),
        _ => key.to_string(),
    }
}
