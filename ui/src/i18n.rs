//! Minimal UI translations.
//!
//! The dictionary covers navigation and page chrome. Unknown keys fall back to
//! the English text, so a missing translation never renders an empty label.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
    Es,
    De,
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Fr => "Français",
            Self::Es => "Español",
            Self::De => "Deutsch",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::De => "de",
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
        (Lang::Fr, "Watch") => "Regarder".into(),
        (Lang::Fr, "Get media") => "Obtenir des médias".into(),
        (Lang::Fr, "Organize") => "Organiser".into(),
        (Lang::Fr, "Continue watching") => "Reprendre".into(),
        (Lang::Fr, "Next up") => "À suivre".into(),
        (Lang::Fr, "Recently added") => "Ajouts récents".into(),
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
        (Lang::Es, "Home") => "Inicio".into(),
        (Lang::Es, "Library") => "Biblioteca".into(),
        (Lang::Es, "Discover") => "Descubrir".into(),
        (Lang::Es, "Search") => "Buscar".into(),
        (Lang::Es, "Calendar") => "Calendario".into(),
        (Lang::Es, "Wanted") => "Buscados".into(),
        (Lang::Es, "Subtitles") => "Subtítulos".into(),
        (Lang::Es, "Collections") => "Colecciones".into(),
        (Lang::Es, "Studios") => "Estudios".into(),
        (Lang::Es, "Import Lists") => "Listas de importación".into(),
        (Lang::Es, "Watch") => "Ver".into(),
        (Lang::Es, "Get media") => "Conseguir medios".into(),
        (Lang::Es, "Organize") => "Organizar".into(),
        (Lang::Es, "Continue watching") => "Seguir viendo".into(),
        (Lang::Es, "Next up") => "A continuación".into(),
        (Lang::Es, "Recently added") => "Añadido recientemente".into(),
        (Lang::Es, "Activity") => "Actividad".into(),
        (Lang::Es, "Downloads") => "Descargas".into(),
        (Lang::Es, "Requests") => "Solicitudes".into(),
        (Lang::Es, "Tasks") => "Tareas".into(),
        (Lang::Es, "System") => "Sistema".into(),
        (Lang::Es, "Settings") => "Ajustes".into(),
        (Lang::Es, "Player") => "Reproductor".into(),
        (Lang::Es, "Login") => "Iniciar sesión".into(),
        (Lang::Es, "Item details") => "Detalles".into(),
        (Lang::Es, "ItemDetail") => "Detalles".into(),
        (Lang::Es, "Seasons") => "Temporadas".into(),
        (Lang::Es, "Continue watching and recently added") => "Seguir viendo y añadidos".into(),
        (Lang::Es, "Browse your media") => "Explorar tus medios".into(),
        (Lang::Es, "Sign in to your library") => "Inicia sesión en tu biblioteca".into(),
        (Lang::Es, "Find releases across indexers") => "Buscar versiones en indexadores".into(),
        (Lang::Es, "Search TMDB metadata and confirm filename matches") => {
            "Buscar metadatos de TMDB".into()
        }
        (Lang::Es, "Upcoming releases") => "Próximos estrenos".into(),
        (Lang::Es, "Monitored items missing from disk") => "Elementos que faltan".into(),
        (Lang::Es, "Detected subtitle sidecars") => "Subtítulos detectados".into(),
        (Lang::Es, "Movie collections") => "Colecciones de películas".into(),
        (Lang::Es, "Studios and networks") => "Estudios y cadenas".into(),
        (Lang::Es, "Trakt/IMDb/TMDB/TVDB/RSS lists") => "Listas Trakt/IMDb/TMDB/TVDB/RSS".into(),
        (Lang::Es, "Active download queue") => "Cola de descargas".into(),
        (Lang::Es, "Request new media") => "Solicitar medios".into(),
        (Lang::Es, "Configure indexers, clients and roots") => {
            "Configurar indexadores, clientes y rutas".into()
        }
        (Lang::Es, "Scheduled background tasks") => "Tareas programadas".into(),
        (Lang::Es, "Playback") => "Reproducción".into(),
        (Lang::Es, "Language") => "Idioma".into(),
        (Lang::De, "Home") => "Start".into(),
        (Lang::De, "Library") => "Bibliothek".into(),
        (Lang::De, "Discover") => "Entdecken".into(),
        (Lang::De, "Search") => "Suche".into(),
        (Lang::De, "Calendar") => "Kalender".into(),
        (Lang::De, "Wanted") => "Gesucht".into(),
        (Lang::De, "Subtitles") => "Untertitel".into(),
        (Lang::De, "Collections") => "Sammlungen".into(),
        (Lang::De, "Studios") => "Studios".into(),
        (Lang::De, "Import Lists") => "Importlisten".into(),
        (Lang::De, "Watch") => "Ansehen".into(),
        (Lang::De, "Get media") => "Medien beschaffen".into(),
        (Lang::De, "Organize") => "Organisieren".into(),
        (Lang::De, "Continue watching") => "Weiterschauen".into(),
        (Lang::De, "Next up") => "Als Nächstes".into(),
        (Lang::De, "Recently added") => "Kürzlich hinzugefügt".into(),
        (Lang::De, "Activity") => "Aktivität".into(),
        (Lang::De, "Downloads") => "Downloads".into(),
        (Lang::De, "Requests") => "Anfragen".into(),
        (Lang::De, "Tasks") => "Aufgaben".into(),
        (Lang::De, "System") => "System".into(),
        (Lang::De, "Settings") => "Einstellungen".into(),
        (Lang::De, "Player") => "Player".into(),
        (Lang::De, "Login") => "Anmelden".into(),
        (Lang::De, "Item details") => "Details".into(),
        (Lang::De, "ItemDetail") => "Details".into(),
        (Lang::De, "Seasons") => "Staffeln".into(),
        (Lang::De, "Continue watching and recently added") => "Weiterschauen und neu".into(),
        (Lang::De, "Browse your media") => "Medien durchsuchen".into(),
        (Lang::De, "Sign in to your library") => "In deiner Bibliothek anmelden".into(),
        (Lang::De, "Find releases across indexers") => "Releases über Indexer finden".into(),
        (Lang::De, "Search TMDB metadata and confirm filename matches") => {
            "TMDB-Metadaten suchen".into()
        }
        (Lang::De, "Upcoming releases") => "Kommende Releases".into(),
        (Lang::De, "Monitored items missing from disk") => "Fehlende Elemente".into(),
        (Lang::De, "Detected subtitle sidecars") => "Erkannte Untertitel".into(),
        (Lang::De, "Movie collections") => "Filmsammlungen".into(),
        (Lang::De, "Studios and networks") => "Studios und Sender".into(),
        (Lang::De, "Trakt/IMDb/TMDB/TVDB/RSS lists") => "Trakt/IMDb/TMDB/TVDB/RSS-Listen".into(),
        (Lang::De, "Active download queue") => "Aktive Download-Warteschlange".into(),
        (Lang::De, "Request new media") => "Neue Medien anfragen".into(),
        (Lang::De, "Configure indexers, clients and roots") => {
            "Indexer, Clients und Pfade konfigurieren".into()
        }
        (Lang::De, "Scheduled background tasks") => "Geplante Aufgaben".into(),
        (Lang::De, "Playback") => "Wiedergabe".into(),
        (Lang::De, "Language") => "Sprache".into(),
        (Lang::Fr, "History") => "Historique".into(),
        (Lang::Es, "History") => "Historial".into(),
        (Lang::De, "History") => "Verlauf".into(),
        _ => key.to_string(),
    }
}
