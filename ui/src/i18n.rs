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

    /// The language a stored code names, when it names one.
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        // `fr-CA` or `fr_BE` still show the French interface.
        let code = code.split(['-', '_']).next().unwrap_or_default();
        match code {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            "es" => Some(Self::Es),
            "de" => Some(Self::De),
            _ => None,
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
        (Lang::Fr, "All") => "Tout".into(),
        (Lang::Fr, "Movies") => "Films".into(),
        (Lang::Fr, "Series") => "Séries".into(),
        (Lang::Fr, "Anime") => "Animés".into(),
        (Lang::Fr, "Music") => "Musique".into(),
        (Lang::Fr, "Search the library") => "Rechercher dans la bibliothèque".into(),
        (Lang::Fr, "Select") => "Sélectionner".into(),
        (Lang::Fr, "Done") => "Terminé".into(),
        (Lang::Fr, "{n} title") => "{n} titre".into(),
        (Lang::Fr, "{n} titles") => "{n} titres".into(),
        (Lang::Fr, "Nothing found") => "Aucun résultat".into(),
        (Lang::Fr, "No title matches this search and filter.") => {
            "Aucun titre ne correspond à cette recherche.".into()
        }
        (Lang::Fr, "No media yet") => "Aucun média".into(),
        (Lang::Fr, "Add a library folder in Settings, then run a scan from Tasks.") => {
            "Ajoutez un dossier dans Paramètres, puis lancez une analyse dans Tâches.".into()
        }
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
        (Lang::Es, "All") => "Todo".into(),
        (Lang::Es, "Movies") => "Películas".into(),
        (Lang::Es, "Series") => "Series".into(),
        (Lang::Es, "Anime") => "Anime".into(),
        (Lang::Es, "Music") => "Música".into(),
        (Lang::Es, "Search the library") => "Buscar en la biblioteca".into(),
        (Lang::Es, "Select") => "Seleccionar".into(),
        (Lang::Es, "Done") => "Listo".into(),
        (Lang::Es, "{n} title") => "{n} título".into(),
        (Lang::Es, "{n} titles") => "{n} títulos".into(),
        (Lang::Es, "Nothing found") => "Sin resultados".into(),
        (Lang::Es, "No title matches this search and filter.") => {
            "Ningún título coincide con esta búsqueda.".into()
        }
        (Lang::Es, "No media yet") => "Sin medios".into(),
        (Lang::Es, "Add a library folder in Settings, then run a scan from Tasks.") => {
            "Añade una carpeta en Ajustes y lanza un análisis en Tareas.".into()
        }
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
        (Lang::De, "All") => "Alle".into(),
        (Lang::De, "Movies") => "Filme".into(),
        (Lang::De, "Series") => "Serien".into(),
        (Lang::De, "Anime") => "Anime".into(),
        (Lang::De, "Music") => "Musik".into(),
        (Lang::De, "Search the library") => "Bibliothek durchsuchen".into(),
        (Lang::De, "Select") => "Auswählen".into(),
        (Lang::De, "Done") => "Fertig".into(),
        (Lang::De, "{n} title") => "{n} Titel".into(),
        (Lang::De, "{n} titles") => "{n} Titel".into(),
        (Lang::De, "Nothing found") => "Nichts gefunden".into(),
        (Lang::De, "No title matches this search and filter.") => {
            "Kein Titel passt zu dieser Suche.".into()
        }
        (Lang::De, "No media yet") => "Noch keine Medien".into(),
        (Lang::De, "Add a library folder in Settings, then run a scan from Tasks.") => {
            "Füge einen Ordner in den Einstellungen hinzu und starte einen Scan unter Aufgaben."
                .into()
        }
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
        (Lang::Fr, "General") => "Général".into(),
        (Lang::Es, "General") => "General".into(),
        (Lang::De, "General") => "Allgemein".into(),
        (Lang::Fr, "Audio & subtitles") => "Audio et sous-titres".into(),
        (Lang::Es, "Audio & subtitles") => "Audio y subtítulos".into(),
        (Lang::De, "Audio & subtitles") => "Audio und Untertitel".into(),
        (Lang::Fr, "Transcoding") => "Transcodage".into(),
        (Lang::Es, "Transcoding") => "Transcodificación".into(),
        (Lang::De, "Transcoding") => "Transkodierung".into(),
        (Lang::Fr, "Libraries") => "Bibliothèques".into(),
        (Lang::Es, "Libraries") => "Bibliotecas".into(),
        (Lang::De, "Libraries") => "Bibliotheken".into(),
        (Lang::Fr, "Indexers") => "Indexeurs".into(),
        (Lang::Es, "Indexers") => "Indexadores".into(),
        (Lang::De, "Indexers") => "Indexer".into(),
        (Lang::Fr, "Notifications") => "Notifications".into(),
        (Lang::Es, "Notifications") => "Notificaciones".into(),
        (Lang::De, "Notifications") => "Benachrichtigungen".into(),
        (Lang::Fr, "Remote access") => "Accès distant".into(),
        (Lang::Es, "Remote access") => "Acceso remoto".into(),
        (Lang::De, "Remote access") => "Fernzugriff".into(),
        (Lang::Fr, "Users") => "Utilisateurs".into(),
        (Lang::Fr, "Request rules") => "Règles de demande".into(),
        (Lang::Fr, "Quality profiles") => "Profils de qualité".into(),
        (Lang::Fr, "Torrents") => "Torrents".into(),
        (Lang::Fr, "Automation") => "Automatisation".into(),
        (Lang::Fr, "Sessions") => "Sessions".into(),
        (Lang::Fr, "Run the setup again") => "Relancer la configuration".into(),
        (Lang::Es, "Run the setup again") => "Repetir la configuración".into(),
        (Lang::De, "Run the setup again") => "Einrichtung wiederholen".into(),
        (Lang::Fr, "Get started") => "Commencer".into(),
        (Lang::Es, "Get started") => "Empezar".into(),
        (Lang::De, "Get started") => "Loslegen".into(),
        (Lang::Fr, "Back") => "Retour".into(),
        (Lang::Es, "Back") => "Atrás".into(),
        (Lang::De, "Back") => "Zurück".into(),
        (Lang::Fr, "Next") => "Suivant".into(),
        (Lang::Es, "Next") => "Siguiente".into(),
        (Lang::De, "Next") => "Weiter".into(),
        (Lang::Fr, "Skip setup") => "Passer".into(),
        (Lang::Es, "Skip setup") => "Omitir".into(),
        (Lang::De, "Skip setup") => "Überspringen".into(),
        (Lang::Fr, "Scan and start") => "Scanner et commencer".into(),
        (Lang::Es, "Scan and start") => "Escanear y empezar".into(),
        (Lang::De, "Scan and start") => "Scannen und loslegen".into(),
        (Lang::Fr, "Setup") => "Configuration".into(),
        (Lang::Es, "Setup") => "Configuración".into(),
        (Lang::De, "Setup") => "Einrichtung".into(),
        (Lang::Fr, "Welcome to onerarrt") => "Bienvenue dans onerarrt".into(),
        (Lang::Es, "Welcome to onerarrt") => "Bienvenido a onerarrt".into(),
        (Lang::De, "Welcome to onerarrt") => "Willkommen bei onerarrt".into(),
        (Lang::Fr, "Where is your media?") => "Où sont vos médias ?".into(),
        (Lang::Es, "Where is your media?") => "¿Dónde están tus medios?".into(),
        (Lang::De, "Where is your media?") => "Wo sind deine Medien?".into(),
        (Lang::Fr, "Posters and titles") => "Affiches et titres".into(),
        (Lang::Es, "Posters and titles") => "Pósteres y títulos".into(),
        (Lang::De, "Posters and titles") => "Poster und Titel".into(),
        (Lang::Fr, "Audio and subtitles") => "Audio et sous-titres".into(),
        (Lang::Es, "Audio and subtitles") => "Audio y subtítulos".into(),
        (Lang::De, "Audio and subtitles") => "Audio und Untertitel".into(),
        (Lang::Fr, "Download client") => "Client de téléchargement".into(),
        (Lang::Es, "Download client") => "Cliente de descargas".into(),
        (Lang::De, "Download client") => "Download-Client".into(),
        (Lang::Fr, "All set") => "C'est prêt".into(),
        (Lang::Es, "All set") => "Todo listo".into(),
        (Lang::De, "All set") => "Alles bereit".into(),
        (Lang::Fr, "Everything this server does, one area at a time") => {
            "Tout le serveur, une rubrique à la fois".into()
        }
        (Lang::Es, "Everything this server does, one area at a time") => {
            "Todo el servidor, sección por sección".into()
        }
        (Lang::De, "Everything this server does, one area at a time") => {
            "Der ganze Server, Bereich für Bereich".into()
        }
        // Detail, season and episode pages: the facts a non-technical reader reads first.
        (Lang::Fr, "Year") => "Année".into(),
        (Lang::Es, "Year") => "Año".into(),
        (Lang::De, "Year") => "Jahr".into(),
        (Lang::Fr, "Duration") => "Durée".into(),
        (Lang::Es, "Duration") => "Duración".into(),
        (Lang::De, "Duration") => "Dauer".into(),
        (Lang::Fr, "Rating") => "Note".into(),
        (Lang::Es, "Rating") => "Nota".into(),
        (Lang::De, "Rating") => "Bewertung".into(),
        (Lang::Fr, "Added") => "Ajouté le".into(),
        (Lang::Es, "Added") => "Añadido el".into(),
        (Lang::De, "Added") => "Hinzugefügt".into(),
        (Lang::Fr, "Aired") => "Diffusé le".into(),
        (Lang::Es, "Aired") => "Emitido".into(),
        (Lang::De, "Aired") => "Ausgestrahlt".into(),
        (Lang::Fr, "Status") => "Statut".into(),
        (Lang::Es, "Status") => "Estado".into(),
        (Lang::De, "Status") => "Status".into(),
        (Lang::Fr, "Size") => "Taille".into(),
        (Lang::Es, "Size") => "Tamaño".into(),
        (Lang::De, "Size") => "Größe".into(),
        (Lang::Fr, "Cast") => "Distribution".into(),
        (Lang::Es, "Cast") => "Reparto".into(),
        (Lang::De, "Cast") => "Besetzung".into(),
        (Lang::Fr, "Crew") => "Équipe technique".into(),
        (Lang::Es, "Crew") => "Equipo técnico".into(),
        (Lang::De, "Crew") => "Crew".into(),
        (Lang::Fr, "Guest cast") => "Invités".into(),
        (Lang::Es, "Guest cast") => "Reparto invitado".into(),
        (Lang::De, "Guest cast") => "Gastdarsteller".into(),
        // TMDB reports the production state in English only.
        (Lang::Fr, "Returning Series") => "En cours".into(),
        (Lang::Fr, "Ended") => "Terminée".into(),
        (Lang::Fr, "Canceled") => "Annulée".into(),
        (Lang::Fr, "In Production") => "En production".into(),
        (Lang::Fr, "Planned") => "Prévue".into(),
        (Lang::Fr, "Released") => "Sorti".into(),
        (Lang::Fr, "Post Production") => "Post-production".into(),
        (Lang::Es, "Returning Series") => "En emisión".into(),
        (Lang::Es, "Ended") => "Finalizada".into(),
        (Lang::Es, "Canceled") => "Cancelada".into(),
        (Lang::Es, "In Production") => "En producción".into(),
        (Lang::Es, "Planned") => "Planeada".into(),
        (Lang::Es, "Released") => "Estrenada".into(),
        (Lang::Es, "Post Production") => "Postproducción".into(),
        (Lang::De, "Returning Series") => "Läuft".into(),
        (Lang::De, "Ended") => "Beendet".into(),
        (Lang::De, "Canceled") => "Abgesetzt".into(),
        (Lang::De, "In Production") => "In Produktion".into(),
        (Lang::De, "Planned") => "Geplant".into(),
        (Lang::De, "Released") => "Erschienen".into(),
        (Lang::De, "Post Production") => "Postproduktion".into(),
        (Lang::Fr, "Details") => "Détails".into(),
        (Lang::Fr, "Episode") => "Épisode".into(),
        (Lang::Es, "Episode") => "Episodio".into(),
        (Lang::De, "Episode") => "Folge".into(),
        (Lang::Fr, "Item not found") => "Élément introuvable".into(),
        (Lang::Es, "Item not found") => "Elemento no encontrado".into(),
        (Lang::De, "Item not found") => "Eintrag nicht gefunden".into(),
        (Lang::Es, "Details") => "Detalles".into(),
        (Lang::De, "Details") => "Details".into(),
        (Lang::Fr, "Request") => "Demander".into(),
        (Lang::Es, "Request") => "Pedir".into(),
        (Lang::De, "Request") => "Anfordern".into(),
        (Lang::Fr, "Play") => "Lecture".into(),
        (Lang::Es, "Play") => "Reproducir".into(),
        (Lang::De, "Play") => "Abspielen".into(),
        (Lang::Fr, "More info") => "Plus d'infos".into(),
        (Lang::Es, "More info") => "Más información".into(),
        (Lang::De, "More info") => "Mehr Infos".into(),
        (Lang::Fr, "The {n}s") => "Années {n}".into(),
        (Lang::Es, "The {n}s") => "Años {n}".into(),
        (Lang::De, "The {n}s") => "{n}er".into(),
        (Lang::Fr, "Other") => "Autres".into(),
        (Lang::Es, "Other") => "Otros".into(),
        (Lang::De, "Other") => "Sonstige".into(),
        (Lang::Fr, "See all") => "Tout voir".into(),
        (Lang::Es, "See all") => "Ver todo".into(),
        (Lang::De, "See all") => "Alle anzeigen".into(),
        (Lang::Fr, "New") => "Nouveau".into(),
        (Lang::Es, "New") => "Nuevo".into(),
        (Lang::De, "New") => "Neu".into(),
        (Lang::Fr, "Up next") => "Épisode suivant".into(),
        (Lang::Es, "Up next") => "Siguiente episodio".into(),
        (Lang::De, "Up next") => "Nächste Folge".into(),
        (Lang::Fr, "Play from start") => "Depuis le début".into(),
        (Lang::Es, "Play from start") => "Desde el inicio".into(),
        (Lang::De, "Play from start") => "Von vorne".into(),
        (Lang::Fr, "Resume at {t}") => "Reprendre à {t}".into(),
        (Lang::Es, "Resume at {t}") => "Continuar en {t}".into(),
        (Lang::De, "Resume at {t}") => "Weiter ab {t}".into(),
        (Lang::Fr, "Watched") => "Vu".into(),
        (Lang::Es, "Watched") => "Visto".into(),
        (Lang::De, "Watched") => "Gesehen".into(),
        (Lang::Fr, "Mark watched") => "Marquer comme vu".into(),
        (Lang::Es, "Mark watched") => "Marcar como visto".into(),
        (Lang::De, "Mark watched") => "Als gesehen markieren".into(),
        (Lang::Fr, "Mark unwatched") => "Marquer comme non vu".into(),
        (Lang::Es, "Mark unwatched") => "Marcar como no visto".into(),
        (Lang::De, "Mark unwatched") => "Als ungesehen markieren".into(),
        (Lang::Fr, "Mark all watched") => "Tout marquer comme vu".into(),
        (Lang::Es, "Mark all watched") => "Marcar todo como visto".into(),
        (Lang::De, "Mark all watched") => "Alle als gesehen markieren".into(),
        (Lang::Fr, "Mark all unwatched") => "Tout marquer comme non vu".into(),
        (Lang::Es, "Mark all unwatched") => "Marcar todo como no visto".into(),
        (Lang::De, "Mark all unwatched") => "Alle als ungesehen markieren".into(),
        (Lang::Fr, "Not monitored") => "Non surveillé".into(),
        (Lang::Es, "Not monitored") => "No monitorizado".into(),
        (Lang::De, "Not monitored") => "Nicht überwacht".into(),
        (Lang::Fr, "Profile") => "Profil".into(),
        (Lang::Es, "Profile") => "Perfil".into(),
        (Lang::De, "Profile") => "Profil".into(),
        (Lang::Fr, "Quality profile") => "Profil de qualité".into(),
        (Lang::Es, "Quality profile") => "Perfil de calidad".into(),
        (Lang::De, "Quality profile") => "Qualitätsprofil".into(),
        (Lang::Fr, "Audio") => "Audio".into(),
        (Lang::Es, "Audio") => "Audio".into(),
        (Lang::De, "Audio") => "Audio".into(),
        (Lang::Fr, "Any language") => "Toutes les langues".into(),
        (Lang::Es, "Any language") => "Cualquier idioma".into(),
        (Lang::De, "Any language") => "Jede Sprache".into(),
        (Lang::Fr, "Up to {q}") => "Jusqu'à {q}".into(),
        (Lang::Es, "Up to {q}") => "Hasta {q}".into(),
        (Lang::De, "Up to {q}") => "Bis {q}".into(),
        (Lang::Fr, "Season {n}") => "Saison {n}".into(),
        (Lang::Es, "Season {n}") => "Temporada {n}".into(),
        (Lang::De, "Season {n}") => "Staffel {n}".into(),
        (Lang::Fr, "Episode {n}") => "Épisode {n}".into(),
        (Lang::Es, "Episode {n}") => "Episodio {n}".into(),
        (Lang::De, "Episode {n}") => "Folge {n}".into(),
        (Lang::Fr, "{n} episode") => "{n} épisode".into(),
        (Lang::Es, "{n} episode") => "{n} episodio".into(),
        (Lang::De, "{n} episode") => "{n} Folge".into(),
        (Lang::Fr, "{n} episodes") => "{n} épisodes".into(),
        (Lang::Es, "{n} episodes") => "{n} episodios".into(),
        (Lang::De, "{n} episodes") => "{n} Folgen".into(),
        (Lang::Fr, "{n} in your library") => "{n} dans votre bibliothèque".into(),
        (Lang::Es, "{n} in your library") => "{n} en tu biblioteca".into(),
        (Lang::De, "{n} in your library") => "{n} in deiner Bibliothek".into(),
        (Lang::Fr, "{n} watched") => "{n} vus".into(),
        (Lang::Es, "{n} watched") => "{n} vistos".into(),
        (Lang::De, "{n} watched") => "{n} gesehen".into(),
        (Lang::Fr, "{n} missing") => "{n} manquants".into(),
        (Lang::Es, "{n} missing") => "{n} faltan".into(),
        (Lang::De, "{n} missing") => "{n} fehlen".into(),
        (Lang::Fr, "Request {n} missing") => "Demander {n} manquants".into(),
        (Lang::Es, "Request {n} missing") => "Pedir {n} faltantes".into(),
        (Lang::De, "Request {n} missing") => "{n} fehlende anfordern".into(),
        (Lang::Fr, "No file yet") => "Pas encore de fichier".into(),
        (Lang::Es, "No file yet") => "Aún sin archivo".into(),
        (Lang::De, "No file yet") => "Noch keine Datei".into(),
        (Lang::Fr, "Series not found") => "Série introuvable".into(),
        (Lang::Es, "Series not found") => "Serie no encontrada".into(),
        (Lang::De, "Series not found") => "Serie nicht gefunden".into(),
        (Lang::Fr, "The provider lists no episode at this number, so there is no synopsis.") => "Le fournisseur ne liste aucun épisode à ce numéro, il n'y a donc pas de synopsis.".into(),
        (Lang::Fr, "Episode not found") => "Épisode introuvable".into(),
        (Lang::Es, "The provider lists no episode at this number, so there is no synopsis.") => "El proveedor no lista ningún episodio en este número, así que no hay sinopsis.".into(),
        (Lang::Es, "Episode not found") => "Episodio no encontrado".into(),
        (Lang::De, "The provider lists no episode at this number, so there is no synopsis.") => "Der Anbieter führt unter dieser Nummer keine Folge, daher gibt es keine Beschreibung.".into(),
        (Lang::De, "Episode not found") => "Folge nicht gefunden".into(),
        (Lang::Fr, "It may have been removed by the last scan.") => {
            "Il a peut-être été retiré par le dernier scan.".into()
        }
        (Lang::Es, "It may have been removed by the last scan.") => {
            "Puede que el último escaneo lo haya quitado.".into()
        }
        (Lang::De, "It may have been removed by the last scan.") => {
            "Der letzte Scan hat es womöglich entfernt.".into()
        }
        // Downloads screen.
        (Lang::Fr, "Active") => "Actifs".into(),
        (Lang::Fr, "Queued") => "En attente".into(),
        (Lang::Fr, "Completed") => "Terminés".into(),
        (Lang::Fr, "Down speed") => "Vitesse".into(),
        (Lang::Fr, "Pause") => "Mettre en pause".into(),
        (Lang::Fr, "Resume") => "Reprendre".into(),
        (Lang::Fr, "Remove") => "Retirer".into(),
        (Lang::Fr, "paused") => "en pause".into(),
        (Lang::Fr, "Nothing downloading") => "Rien en téléchargement".into(),
        (Lang::Fr, "Search a release and grab it to start a download. Progress shows up here.") => {
            "Cherchez une release et prenez-la pour lancer un téléchargement. La progression s'affiche ici.".into()
        }
        (Lang::Fr, "Recent grabs · {n}") => "Prises récentes · {n}".into(),
        (Lang::Fr, "{n} seeds") => "{n} sources".into(),
        (Lang::Fr, "ratio {r}") => "ratio {r}".into(),
        (Lang::Fr, "less than a minute left") => "moins d'une minute restante".into(),
        (Lang::Fr, "about a minute left") => "environ une minute restante".into(),
        (Lang::Fr, "{n} min left") => "{n} min restantes".into(),
        (Lang::Fr, "{n} h {m} min left") => "{n} h {m} min restantes".into(),
        (Lang::Fr, "Download paused") => "Téléchargement en pause".into(),
        (Lang::Fr, "Download resumed") => "Téléchargement repris".into(),
        (Lang::Fr, "Download removed") => "Téléchargement retiré".into(),
        (Lang::Fr, "imported") => "importé".into(),
        (Lang::Fr, "failed") => "échec".into(),
        (Lang::Fr, "grabbed") => "prise".into(),
        (Lang::Fr, "downloading") => "en cours".into(),
        (Lang::Es, "Active") => "Activos".into(),
        (Lang::Es, "Queued") => "En cola".into(),
        (Lang::Es, "Completed") => "Completados".into(),
        (Lang::Es, "Down speed") => "Velocidad".into(),
        (Lang::Es, "Pause") => "Pausar".into(),
        (Lang::Es, "Resume") => "Reanudar".into(),
        (Lang::Es, "Remove") => "Quitar".into(),
        (Lang::Es, "paused") => "en pausa".into(),
        (Lang::Es, "Nothing downloading") => "Nada descargando".into(),
        (Lang::Es, "Search a release and grab it to start a download. Progress shows up here.") => {
            "Busca una release y tómala para iniciar una descarga. El progreso aparece aquí.".into()
        }
        (Lang::Es, "Recent grabs · {n}") => "Capturas recientes · {n}".into(),
        (Lang::Es, "{n} seeds") => "{n} fuentes".into(),
        (Lang::Es, "ratio {r}") => "ratio {r}".into(),
        (Lang::Es, "less than a minute left") => "queda menos de un minuto".into(),
        (Lang::Es, "about a minute left") => "queda cerca de un minuto".into(),
        (Lang::Es, "{n} min left") => "quedan {n} min".into(),
        (Lang::Es, "{n} h {m} min left") => "quedan {n} h {m} min".into(),
        (Lang::Es, "Download paused") => "Descarga en pausa".into(),
        (Lang::Es, "Download resumed") => "Descarga reanudada".into(),
        (Lang::Es, "Download removed") => "Descarga quitada".into(),
        (Lang::Es, "imported") => "importado".into(),
        (Lang::Es, "failed") => "falló".into(),
        (Lang::Es, "grabbed") => "capturada".into(),
        (Lang::Es, "downloading") => "descargando".into(),
        (Lang::De, "Active") => "Aktiv".into(),
        (Lang::De, "Queued") => "Wartend".into(),
        (Lang::De, "Completed") => "Abgeschlossen".into(),
        (Lang::De, "Down speed") => "Geschwindigkeit".into(),
        (Lang::De, "Pause") => "Pausieren".into(),
        (Lang::De, "Resume") => "Fortsetzen".into(),
        (Lang::De, "Remove") => "Entfernen".into(),
        (Lang::De, "paused") => "pausiert".into(),
        (Lang::De, "Nothing downloading") => "Nichts wird geladen".into(),
        (Lang::De, "Search a release and grab it to start a download. Progress shows up here.") => {
            "Suche eine Release und starte sie, um einen Download zu beginnen. Der Fortschritt erscheint hier.".into()
        }
        (Lang::De, "Recent grabs · {n}") => "Letzte Zugriffe · {n}".into(),
        (Lang::De, "{n} seeds") => "{n} Quellen".into(),
        (Lang::De, "ratio {r}") => "Ratio {r}".into(),
        (Lang::De, "less than a minute left") => "weniger als eine Minute".into(),
        (Lang::De, "about a minute left") => "etwa eine Minute".into(),
        (Lang::De, "{n} min left") => "noch {n} Min".into(),
        (Lang::De, "{n} h {m} min left") => "noch {n} Std {m} Min".into(),
        (Lang::De, "Download paused") => "Download pausiert".into(),
        (Lang::De, "Download resumed") => "Download fortgesetzt".into(),
        (Lang::De, "Download removed") => "Download entfernt".into(),
        (Lang::De, "imported") => "importiert".into(),
        (Lang::De, "failed") => "fehlgeschlagen".into(),
        (Lang::De, "grabbed") => "geladen".into(),
        (Lang::De, "downloading") => "lädt".into(),
        (Lang::Fr, "{n} grabs failed") => "{n} prises ont échoué".into(),
        (Lang::Fr, "Open downloads") => "Voir les téléchargements".into(),
        (Lang::Fr, "No TMDB key yet: no synopsis, poster or cast for new titles.") => {
            "Pas encore de clé TMDB : ni synopsis, ni affiche, ni casting pour les nouveautés.".into()
        }
        (Lang::Fr, "Add a key") => "Ajouter une clé".into(),
        (Lang::Es, "{n} grabs failed") => "{n} capturas fallaron".into(),
        (Lang::Es, "Open downloads") => "Ver descargas".into(),
        (Lang::Es, "No TMDB key yet: no synopsis, poster or cast for new titles.") => {
            "Aún no hay clave TMDB: sin sinopsis, cartel ni reparto para las novedades.".into()
        }
        (Lang::Es, "Add a key") => "Añadir una clave".into(),
        (Lang::De, "{n} grabs failed") => "{n} Zugriffe fehlgeschlagen".into(),
        (Lang::De, "Open downloads") => "Downloads öffnen".into(),
        (Lang::De, "No TMDB key yet: no synopsis, poster or cast for new titles.") => {
            "Noch kein TMDB-Schlüssel: keine Inhaltsangabe, kein Poster, keine Besetzung.".into()
        }
        (Lang::De, "Add a key") => "Schlüssel hinzufügen".into(),
        (Lang::Fr, "1 grab failed") => "Une prise a échoué".into(),
        (Lang::Es, "1 grab failed") => "1 captura falló".into(),
        (Lang::De, "1 grab failed") => "1 Zugriff fehlgeschlagen".into(),
        // Queue states, from the download client's own enum names.
        (Lang::Fr, "Seeding") => "en partage".into(),
        (Lang::Fr, "Downloading") => "en cours".into(),
        (Lang::Fr, "Paused") => "en pause".into(),
        (Lang::Fr, "Error") => "erreur".into(),
        (Lang::Fr, "Unknown") => "inconnu".into(),
        (Lang::Es, "Seeding") => "compartiendo".into(),
        (Lang::Es, "Downloading") => "descargando".into(),
        (Lang::Es, "Paused") => "en pausa".into(),
        (Lang::Es, "Error") => "error".into(),
        (Lang::Es, "Unknown") => "desconocido".into(),
        (Lang::De, "Seeding") => "wird geteilt".into(),
        (Lang::De, "Downloading") => "lädt herunter".into(),
        (Lang::De, "Paused") => "pausiert".into(),
        (Lang::De, "Error") => "Fehler".into(),
        (Lang::De, "Unknown") => "unbekannt".into(),
        // Health: a library nobody has scanned for a week stops finding new titles.
        (Lang::Fr, "No scan for {n} days") => "Aucune analyse depuis {n} jours".into(),
        (Lang::Es, "No scan for {n} days") => "Sin análisis desde hace {n} días".into(),
        (Lang::De, "No scan for {n} days") => "Seit {n} Tagen kein Scan".into(),
        (Lang::Fr, "Run a scan") => "Lancer une analyse".into(),
        (Lang::Es, "Run a scan") => "Lanzar un análisis".into(),
        (Lang::De, "Run a scan") => "Scan starten".into(),
        (Lang::Fr, "Scan started") => "Analyse lancée".into(),
        (Lang::Es, "Scan started") => "Análisis iniciado".into(),
        (Lang::De, "Scan started") => "Scan gestartet".into(),
        // Singular kind, used in tile captions; the plural keys belong to the filter chips.
        // English needs these too: without them the caption printed the raw key.
        (Lang::En, "kind-movie") => "Movie".into(),
        (Lang::En, "kind-series") => "Series".into(),
        (Lang::En, "kind-anime") => "Anime".into(),
        (Lang::En, "kind-music") => "Music".into(),
        (Lang::Fr, "kind-movie") => "Film".into(),
        (Lang::Fr, "kind-series") => "Série".into(),
        (Lang::Fr, "kind-anime") => "Animé".into(),
        (Lang::Fr, "kind-music") => "Musique".into(),
        (Lang::Es, "kind-movie") => "Película".into(),
        (Lang::Es, "kind-series") => "Serie".into(),
        (Lang::Es, "kind-anime") => "Anime".into(),
        (Lang::Es, "kind-music") => "Música".into(),
        (Lang::De, "kind-movie") => "Film".into(),
        (Lang::De, "kind-series") => "Serie".into(),
        (Lang::De, "kind-anime") => "Anime".into(),
        (Lang::De, "kind-music") => "Musik".into(),
        (Lang::Fr, "Search releases") => "Rechercher des versions".into(),
        (Lang::Es, "Search releases") => "Buscar lanzamientos".into(),
        (Lang::De, "Search releases") => "Releases suchen".into(),
        (Lang::Fr, "All indexers") => "Tous les indexeurs".into(),
        (Lang::Es, "All indexers") => "Todos los indexadores".into(),
        (Lang::De, "All indexers") => "Alle Indexer".into(),
        (Lang::Fr, "No releases found") => "Aucune version trouvée".into(),
        (Lang::Es, "No releases found") => "No se encontraron lanzamientos".into(),
        (Lang::De, "No releases found") => "Keine Releases gefunden".into(),
        (Lang::Fr, "Enter a title and press Search.") => "Saisissez un titre et lancez la recherche.".into(),
        (Lang::Es, "Enter a title and press Search.") => "Escribe un título y pulsa Buscar.".into(),
        (Lang::De, "Enter a title and press Search.") => "Titel eingeben und suchen.".into(),
        (Lang::Fr, "Type a title to search the indexers") => "Saisissez un titre pour chercher dans les indexeurs".into(),
        (Lang::Es, "Type a title to search the indexers") => "Escribe un título para buscar en los indexadores".into(),
        (Lang::De, "Type a title to search the indexers") => "Titel eingeben, um die Indexer zu durchsuchen".into(),
        (Lang::Fr, "Nothing on this indexer") => "Rien sur cet indexeur".into(),
        (Lang::Es, "Nothing on this indexer") => "Nada en este indexador".into(),
        (Lang::De, "Nothing on this indexer") => "Nichts bei diesem Indexer".into(),
        (Lang::Fr, "Pick All indexers to see every result for this search.") => "Choisissez Tous les indexeurs pour voir tous les résultats.".into(),
        (Lang::Es, "Pick All indexers to see every result for this search.") => "Elige Todos los indexadores para ver todos los resultados.".into(),
        (Lang::De, "Pick All indexers to see every result for this search.") => "Alle Indexer wählen, um alle Ergebnisse zu sehen.".into(),
        (Lang::Fr, "Copy") => "Copier".into(),
        (Lang::Fr, "Dismiss") => "Fermer".into(),
        (Lang::Es, "Copy") => "Copiar".into(),
        (Lang::Es, "Dismiss") => "Cerrar".into(),
        (Lang::De, "Copy") => "Kopieren".into(),
        (Lang::De, "Dismiss") => "Schliessen".into(),
        (Lang::Fr, "1 download running") => "1 téléchargement en cours".into(),
        (Lang::Fr, "{n} downloads running") => "{n} téléchargements en cours".into(),
        (Lang::Fr, "1 waiting") => "1 en attente".into(),
        (Lang::Fr, "{n} waiting") => "{n} en attente".into(),
        (Lang::Es, "1 download running") => "1 descarga en curso".into(),
        (Lang::Es, "{n} downloads running") => "{n} descargas en curso".into(),
        (Lang::Es, "1 waiting") => "1 en espera".into(),
        (Lang::Es, "{n} waiting") => "{n} en espera".into(),
        (Lang::De, "1 download running") => "1 Download läuft".into(),
        (Lang::De, "{n} downloads running") => "{n} Downloads laufen".into(),
        (Lang::De, "1 waiting") => "1 wartet".into(),
        (Lang::De, "{n} waiting") => "{n} warten".into(),
        (Lang::Fr, "Find subtitles") => "Trouver des sous-titres".into(),
        (Lang::Fr, "Search the provider for this file.") => "Cherchez ce fichier chez le fournisseur.".into(),
        (Lang::Fr, "Download") => "Télécharger".into(),
        (Lang::Fr, "Subtitle added") => "Sous-titre ajouté".into(),
        (Lang::Fr, "Subtitle added, timing adjusted") => "Sous-titre ajouté, cadence ajustée".into(),
        (Lang::Fr, "1 download") => "1 téléchargement".into(),
        (Lang::Fr, "{n} downloads") => "{n} téléchargements".into(),
        (Lang::Fr, "Hard of hearing") => "Sourds et malentendants".into(),
        (Lang::Fr, "Machine translated") => "Traduction automatique".into(),
        (Lang::Fr, "Unnamed release") => "Version sans nom".into(),
        (Lang::Es, "Find subtitles") => "Buscar subtítulos".into(),
        (Lang::Es, "Search the provider for this file.") => "Busca este archivo en el proveedor.".into(),
        (Lang::Es, "Download") => "Descargar".into(),
        (Lang::Es, "Subtitle added") => "Subtítulo añadido".into(),
        (Lang::Es, "Subtitle added, timing adjusted") => "Subtítulo añadido, cadencia ajustada".into(),
        (Lang::Es, "1 download") => "1 descarga".into(),
        (Lang::Es, "{n} downloads") => "{n} descargas".into(),
        (Lang::Es, "Hard of hearing") => "Personas sordas".into(),
        (Lang::Es, "Machine translated") => "Traducción automática".into(),
        (Lang::Es, "Unnamed release") => "Versión sin nombre".into(),
        (Lang::De, "Find subtitles") => "Untertitel finden".into(),
        (Lang::De, "Search the provider for this file.") => "Suche diese Datei beim Anbieter.".into(),
        (Lang::De, "Download") => "Herunterladen".into(),
        (Lang::De, "Subtitle added") => "Untertitel hinzugefügt".into(),
        (Lang::De, "Subtitle added, timing adjusted") => "Untertitel hinzugefügt, Takt angepasst".into(),
        (Lang::De, "1 download") => "1 Download".into(),
        (Lang::De, "{n} downloads") => "{n} Downloads".into(),
        (Lang::De, "Hard of hearing") => "Gehörlose".into(),
        (Lang::De, "Machine translated") => "Automatisch übersetzt".into(),
        (Lang::De, "Unnamed release") => "Unbenannte Version".into(),
        (Lang::Fr, "Manage") => "Gérer".into(),
        (Lang::Fr, "Monitor mode: which releases the download pipeline keeps looking for.") => "Surveillance : les versions que le pipeline continue de chercher.".into(),
        (Lang::Fr, "All releases") => "Toutes les versions".into(),
        (Lang::Fr, "Future only") => "Futures seulement".into(),
        (Lang::Fr, "First only") => "Premières seulement".into(),
        (Lang::Fr, "Latest only") => "Dernières seulement".into(),
        (Lang::Fr, "None") => "Aucune".into(),
        (Lang::Es, "Manage") => "Gestionar".into(),
        (Lang::Es, "Monitor mode: which releases the download pipeline keeps looking for.") => "Seguimiento: las versiones que el pipeline sigue buscando.".into(),
        (Lang::Es, "All releases") => "Todas las versiones".into(),
        (Lang::Es, "Future only") => "Solo futuras".into(),
        (Lang::Es, "First only") => "Solo primeras".into(),
        (Lang::Es, "Latest only") => "Solo últimas".into(),
        (Lang::Es, "None") => "Ninguna".into(),
        (Lang::De, "Manage") => "Verwalten".into(),
        (Lang::De, "Monitor mode: which releases the download pipeline keeps looking for.") => "Überwachung: welche Versionen die Pipeline weiter sucht.".into(),
        (Lang::De, "All releases") => "Alle Versionen".into(),
        (Lang::De, "Future only") => "Nur künftige".into(),
        (Lang::De, "First only") => "Nur erste".into(),
        (Lang::De, "Latest only") => "Nur neueste".into(),
        (Lang::De, "None") => "Keine".into(),
        _ => key.to_string(),
    }
}

/// "1 episode" and "8 episodes" read correctly in every UI language.
pub fn episodes(lang: Lang, n: usize) -> String {
    let key = if n == 1 {
        "{n} episode"
    } else {
        "{n} episodes"
    };
    t(lang, key).replace("{n}", &n.to_string())
}

/// Languages offered for audio and subtitles: the code saved in the player settings, its
/// name, and the tags a media file may use for it (ISO 639-1 and both 639-2 forms).
pub const MEDIA_LANGUAGES: [(&str, &str, &[&str]); 12] = [
    ("en", "English", &["en", "eng"]),
    ("fr", "French", &["fr", "fra", "fre"]),
    ("es", "Spanish", &["es", "spa"]),
    ("de", "German", &["de", "deu", "ger"]),
    ("it", "Italian", &["it", "ita"]),
    ("pt", "Portuguese", &["pt", "por"]),
    ("nl", "Dutch", &["nl", "nld", "dut"]),
    ("ru", "Russian", &["ru", "rus"]),
    ("pl", "Polish", &["pl", "pol"]),
    ("ja", "Japanese", &["ja", "jpn"]),
    ("ko", "Korean", &["ko", "kor"]),
    ("zh", "Chinese", &["zh", "zho", "chi"]),
];

/// Whether a track tagged `tag` is in the language saved as `code`. Unknown codes match
/// themselves, so a hand-written `ita` still finds Italian tracks.
pub fn language_matches(code: &str, tag: &str) -> bool {
    let tag = tag.trim().to_ascii_lowercase();
    let code = code.trim().to_ascii_lowercase();
    if code.is_empty() || tag.is_empty() {
        return false;
    }
    MEDIA_LANGUAGES
        .iter()
        .find(|(known, _, _)| *known == code)
        .map_or(tag == code, |(_, _, tags)| tags.contains(&tag.as_str()))
}

#[cfg(test)]
mod tests {
    use super::{Lang, episodes, language_matches, t};

    #[test]
    fn one_episode_reads_in_the_singular() {
        assert_eq!(episodes(Lang::En, 1), "1 episode");
        assert_eq!(episodes(Lang::Fr, 1), "1 épisode");
        assert_eq!(episodes(Lang::Fr, 8), "8 épisodes");
        assert_eq!(t(Lang::Fr, "Watched"), "Vu");
        assert_eq!(Lang::from_code("fr-CA"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("FR"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("it"), None);
    }

    /// A key with no arm falls back to itself, which puts `kind-movie` on screen.
    #[test]
    fn every_tile_caption_key_is_translated() {
        for lang in [Lang::En, Lang::Fr, Lang::Es, Lang::De] {
            for kind in ["kind-movie", "kind-series", "kind-anime", "kind-music"] {
                assert_ne!(t(lang, kind), kind, "{kind} has no {lang:?} arm");
            }
        }
    }

    #[test]
    fn saved_codes_match_the_tags_files_use() {
        assert!(language_matches("fr", "fre"));
        assert!(language_matches("fr", "FRA"));
        assert!(language_matches("en", "eng"));
        assert!(!language_matches("en", "fre"));
        assert!(!language_matches("", "und"));
        assert!(language_matches("ita", "ita"));
    }
}
