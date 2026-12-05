# Plan du lecteur vidéo

Objectif: un lecteur qui couvre les cas d'un lecteur récent, avec le saut hors zone transcodée comme cas central. Aujourd'hui un saut à une heure attend un transcodage depuis zéro ou échoue, parce qu'une seule session ffmpeg est liée à l'item et commence toujours à 0.

## Décisions structurantes

### 1. Session de lecture, pas session d'item

Le registre doit être indexé par `session_id`, pas par `item_id`. Une session porte:

- `item_id`
- `start_seconds`: position réelle du premier segment
- `quality`, `speed`
- `playhead_seconds`: position rapportée par le client
- `created_at`, `last_seen`
- `work_dir`, `pid`, `paused`

Un item peut avoir plusieurs sessions vivantes, par exemple une à 0 et une à 3600 après un saut. Une session inactive est arrêtée après un délai. Le nombre de sessions par item est borné.

### 2. API de session

Nouvelles routes:

```
POST /api/v1/items/{id}/playback-session
  { quality, speed, start_seconds, mode }
  -> { session_id, playlist_url, start_seconds, duration_seconds, ... }

GET  /api/v1/playback/{session_id}/master.m3u8
GET  /api/v1/playback/{session_id}/{segment}
POST /api/v1/playback/{session_id}/position   { position_seconds }
POST /api/v1/playback/{session_id}/stop
```

Les routes actuelles restent pour compatibilité et créent une session implicite. Les URLs de playlist et de segment contiennent le `session_id`, donc un segment ne peut jamais être servi depuis une autre session.

### 3. Temps absolu côté client

La playlist d'une session est relative à `start_seconds`. Le client calcule toujours:

```
position_absolue = start_seconds + media_time
```

La barre, le temps courant et le buffered utilisent `position_absolue`. Un saut à 3600 crée une session dont `start_seconds` est le keyframe au plus proche avant 3600, puis le client se place à `3600 - start_seconds` dans le média.

### 4. Élément vidéo possédé par l'application

Rune cache son `<video>`. Pour Picture-in-Picture, pistes de sous-titres, pistes audio, plein écran, Media Session et statistiques, l'application doit posséder son propre `<video>` en superposition du canvas, ou étendre l'API Rune. Le plan recommande l'élément possédé, avec:

- position et taille synchronisées avec la zone vidéo du layout
- `pointer-events: none` sauf sur les contrôles
- masqué hors de l'écran Player
- MSE pour HLS, source directe pour le direct play

## Politique de saut

| Situation | Comportement |
|---|---|
| Cible dans le buffer MSE | `currentTime` local, aucune requête serveur |
| Cible dans la zone encodée mais non bufferisée | le fetcher MSE avance jusqu'à la cible |
| Cible au-delà de la zone encodée | nouvelle session à `cible - marge`, playlist neuve, MSE réinitialisé |
| Cible en arrière dans la fenêtre de rétention | lecture depuis le buffer ou les segments conservés |
| Cible en arrière hors rétention | nouvelle session à `cible - marge` |
| Glissement rapide sur la barre | pas de session pendant le drag, une seule à la fin |
| Qualité ou vitesse changée | nouvelle session à la position courante, pas à 0 |

La marge de sécurité est de deux segments. Le serveur choisit le keyframe au plus proche avant la cible et renvoie `start_seconds`. Le client affiche la position absolue.

## Catalogue des cas d'usage

### Démarrage et reprise

- Démarrage à zéro.
- Reprise explicite: bouton `Reprendre à 1:02:03`, bouton `Recommencer`.
- Reprise par épisode, pas seulement par série.
- Reprise synchronisée entre appareils.
- Marquer comme vu à la fin, ou après un seuil configurable.
- Reprendre après une coupure serveur ou un rechargement de page.
- Reprendre après un changement de qualité, de vitesse ou de piste audio.
- Choix du comportement par défaut: demander, reprendre, recommencer.

### Lecture et pause

- Lecture, pause, reprise.
- Pause automatique quand l'onglet passe en arrière-plan, optionnelle.
- Reprise à la visibilité, si l'utilisateur le permet.
- Pause à la navigation hors de l'écran Player, avec sauvegarde de la position.
- Pause quand le transcode est arrêté, message clair.
- Reprise après un buffer vide.
- Vitesse de lecture: 0.5x à 2x, avec conservation du pitch.
- Avance et recul: `-10s`, `+30s`, `-5s`, `+5s` selon la configuration.
- Lecture de la piste suivante ou de l'épisode suivant.
- Fin de lecture: écran de fin, autoplay, retour à la fiche.

### Barre de progression

- Temps courant, durée totale, temps restant.
- Zone bufferisée, distincte de la zone encodée par le serveur.
- Zone encodée affichée pendant le transcodage.
- Chapitres et marqueurs.
- Aperçu du temps au survol.
- Vignettes d'aperçu au survol, si disponibles.
- Aperçu pendant le drag, sans lancer de session.
- Saut clavier et accessibilité avec valeur ARIA.
- Masquage automatique avec les contrôles.
- Barre toujours visible en pause, en erreur, en buffering et quand un menu est ouvert.
- Double-clic ou double-tap à gauche et à droite pour `-10s` et `+10s`.
- Glissement sur la barre avec debounce, une seule session à la fin.
- Indicateur de chargement quand la cible n'est pas encore encodée.

### Contrôles et chrome

- Contrôles visibles au chargement puis masqués après trois secondes d'inactivité en lecture.
- Réapparition au mouvement de souris, au tap, au clavier, au focus et à l'ouverture d'un menu.
- Curseur masqué avec les contrôles.
- Overlay central lecture/pause.
- Spinner de buffering.
- Overlay d'erreur avec `Réessayer`, `Changer de qualité`, `Signaler`.
- Volume, mute, mémorisation du volume.
- Plein écran et sortie du plein écran.
- Picture-in-Picture.
- Media Session: métadonnées, lecture, pause, saut, piste suivante et précédente, touches matérielles et écran verrouillé.
- Raccourcis: espace, flèches, J/L, K, M, F, C, P, `,` et `.`.
- Menu contextuel: qualité, vitesse, audio, sous-titres, statistiques.
- Masquage des contrôles désactivable dans les réglages.

### Réglages du lecteur

- Qualité par défaut: auto, source, 1080p, 720p, 480p, 360p.
- Vitesse par défaut.
- Comportement de reprise.
- Lecture automatique de l'épisode suivant.
- Délai du compte à rebours avant l'épisode suivant.
- Saut automatique de l'intro et du générique.
- Taille, couleur, fond et position des sous-titres.
- Langue audio et langue de sous-titres préférées.
- Volume par défaut et normalisation.
- Masquage automatique des contrôles, délai.
- Affichage des statistiques.
- Thème clair, sombre ou système.
- Réinitialisation des réglages.
- Réglages persistés par utilisateur, pas seulement dans le navigateur.

### Séries et file de lecture

- Bouton `Épisode suivant` visible avant la fin.
- Compte à rebours d'autoplay avec annulation.
- Passage automatique à l'épisode suivant.
- Saut du générique de fin.
- Bouton `Passer l'intro` quand un marqueur existe.
- Navigation saison et épisode.
- File de lecture: suivant, précédent, ajout à la file.
- Marquer l'épisode comme vu et passer au suivant.
- Reprendre la série à l'épisode non vu suivant.
- Écran de fin avec épisode suivant, retour à la série et replay.

### Pistes audio et sous-titres

- Choix de la piste audio par session, position conservée.
- Choix de la langue audio par défaut.
- Sous-titres activés, désactivés, forcés.
- Sous-titres embarqués convertis en WebVTT.
- Sous-titres externes.
- Décalage des sous-titres.
- Style et position.
- Sous-titres image: burn-in avec avertissement.
- Sous-titres en plein écran et en PiP.

### Qualité, réseau et codecs

- Qualité automatique selon la bande passante.
- Qualité manuelle.
- Changement de qualité sans perdre la position.
- Mode économie de données.
- Détection des capacités du navigateur.
- Direct play, remux sans réencodage, transcodage complet.
- HEVC, AV1, HDR et tone mapping.
- Audio non supporté: transcodage audio seul.
- Coupure réseau: reprise avec backoff.
- Serveur lent: message, baisse de qualité proposée.
- 503, 404, segment manquant: réessai puis erreur actionnable.

### Plein écran, PiP et mobile

- Plein écran natif, contrôles accessibles.
- PiP avec lecture, pause et saut.
- Orientation et safe area sur mobile.
- Gestes tactiles: tap pour les contrôles, double-tap pour sauter, glissement vertical pour le volume ou la luminosité si disponible.
- Verrouillage des contrôles.
- Lecture en arrière-plan audio, si autorisé.
- Reprise après verrouillage de l'écran.

### Accessibilité

- Navigation complète au clavier.
- Focus visible.
- Valeurs ARIA pour la barre, le volume et les menus.
- Sous-titres accessibles.
- Contraste suffisant.
- Respect de `prefers-reduced-motion`.
- Annonces des changements d'état: chargement, erreur, épisode suivant.

### Statistiques et diagnostic

- Résolution, codecs, bitrate.
- `encoded`, `buffered`, `currentTime`, `duration`.
- Images perdues, latence, état du buffer.
- Identifiant de session et qualité.
- Bouton copier les statistiques.

## Phases

### Phase 0. Fondations

- Extraire `PlaySession` et un registre multi-sessions.
- Ajouter les routes de session et les tests de cycle de vie.
- Ajouter `start_seconds` et le temps absolu dans l'UI.
- Arrêt automatique des sessions inactives et plafond de sessions.
- Métriques: sessions actives, encodé, playhead, erreurs.

Critère: deux sessions du même item coexistent, chacune avec ses segments, sans collision.

### Phase 1. Saut complet

- `-ss` avant l'entrée ffmpeg, keyframe au plus proche avant la cible.
- Réponse de session avec `start_seconds`.
- Réinitialisation du `MediaSource` et du `SourceBuffer` au changement de session.
- Debounce du drag et annulation de la session précédente.
- Saut arrière hors rétention: nouvelle session.
- États UI: `Recherche`, `Transcodage`, `Lecture`, `Erreur`.

Critère: saut à 1h avec 2 minutes encodées. La première image arrive en moins de 3 secondes sur NVENC, la barre affiche 1h, aucun 503, un seul ffmpeg après le drag.

### Phase 2. Buffer, cadence et rétention

- Playhead rapporté par le client à chaque seconde.
- `SIGSTOP` au-dessus de 60 secondes d'avance, `SIGCONT` sous 30 secondes.
- Rétention par session, `ONERARRT_HLS_RETENTION_SECONDS`.
- Suppression après lecture optionnelle, `ONERARRT_HLS_REMOVE_ON_READ`.
- Plafond disque par session et par item.
- Récupération sur stall: relance du fetcher, reprise au dernier segment complet.
- Indicateur `buffered` et `encoded` séparés.

Critère: un client qui saute en avant ne fait jamais grossir le disque au-delà de la fenêtre, et un saut en arrière dans la fenêtre relit sans ffmpeg.

### Phase 3. Surface de lecture et chrome

- Élément `<video>` possédé par l'application, positionné sur la zone vidéo.
- Lecture, pause, reprise, vitesse.
- Contrôles qui se masquent après inactivité et reviennent au mouvement, au tap et au clavier.
- Barre avec courant, durée, buffer, encodé, chapitres et aperçu.
- Plein écran, PiP, Media Session.
- Overlays de chargement et d'erreur.
- Raccourcis clavier complets.

Critère: toutes les actions de lecture sont utilisables à la souris, au clavier et au tactile, et les contrôles ne cachent jamais un état d'erreur ou de buffering.

### Phase 4. Réglages et préférences

- Menu de réglages du lecteur.
- Persistance par utilisateur.
- Qualité, vitesse, reprise, autoplay, sous-titres, audio, volume, contrôles.
- Langues préférées.
- Statistiques activables.

Critère: un réglage change le comportement au prochain chargement, sans redémarrage du serveur.

### Phase 5. Séries et file de lecture

- Épisode suivant, autoplay et compte à rebours.
- Saut d'intro et de générique quand les marqueurs existent.
- File de lecture.
- Reprise par épisode.
- Écran de fin.

Critère: après un épisode, le suivant démarre à la bonne position, ou l'utilisateur peut annuler le compte à rebours.

### Phase 6. Pistes, sous-titres et audio

- WebVTT depuis les pistes embarquées.
- Sous-titres externes et style.
- Piste audio par session, position conservée.
- Burn-in pour les sous-titres image.

Critère: changer de piste audio ou de sous-titre conserve la position à la seconde près.

### Phase 7. Direct play, codecs et réseau

- Détection des capacités réelles du navigateur.
- Remux sans réencodage.
- HEVC, AV1, HDR, tone mapping.
- Transcodage audio seul.
- Direct play avec HTTP Range.
- Reprise réseau et backoff.

Critère: un MP4 H.264/AAC part en direct, un MKV HEVC part en HLS, et le saut fonctionne dans les deux.

### Phase 8. Résilience, accessibilité et tests

- Session perdue ou serveur redémarré: nouvelle session à la position courante.
- Messages d'erreur actionnables.
- Tests unitaires du registre et du keyframe.
- Tests d'intégration ffmpeg.
- Tests navigateur MSE: lecture, saut, qualité, pistes.
- Matrice de saut et matrice de panne.
- Audit accessibilité.

Critère: aucun ffmpeg orphelin après arrêt, et la matrice de saut passe sur Chrome et Safari.

## Matrice de saut

| Cible | Session actuelle | Action |
|---|---|---|
| Dans le buffer | oui | seek local |
| Dans l'encodé | oui | fetcher avance |
| Au-delà de l'encodé | non | nouvelle session |
| Arrière dans la rétention | oui | seek local ou fetcher |
| Arrière hors rétention | non | nouvelle session |
| Drag en cours | non | aperçu seulement |
| Drag terminé | selon la cible | une seule action |

## Risques

- Le redémarrage ffmpeg ajoute une latence de une à trois secondes sur NVENC.
- Le keyframe avant la cible peut être dix secondes plus tôt.
- Plusieurs sessions augmentent le disque et l'usage GPU. Le plafond et le TTL sont obligatoires.
- Le changement de piste audio par nouvelle session est simple mais peu fluide. Une version ultérieure peut utiliser plusieurs `SourceBuffer`.
- Le Picture-in-Picture impose de posséder l'élément vidéo, donc de quitter le lecteur Rune pour la surface vidéo.
- Les réglages par utilisateur demandent un stockage côté serveur, pas seulement `localStorage`.
