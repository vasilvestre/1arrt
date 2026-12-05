# Plan du lecteur vidéo

Objectif: un lecteur qui gère les cas d'un lecteur récent, avec le saut hors zone transcodée comme cas central. Aujourd'hui un saut à une heure attend un transcodage depuis zéro ou échoue, parce qu'une seule session ffmpeg est liée à l'item et commence toujours à 0.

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

Rune cache son `<video>`. Pour Picture-in-Picture, pistes de sous-titres, pistes audio, plein écran et statistiques, l'application doit posséder son propre `<video>` en superposition du canvas, ou étendre l'API Rune. Le plan recommande l'élément possédé, avec:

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

### Phase 3. Contrôles et UX

- Reprise explicite: `Reprendre à 1:02:03` ou `Recommencer`.
- Lecture, pause, `-10s`, `+30s`, vitesse, volume, mute.
- Plein écran, Picture-in-Picture.
- Raccourcis: espace, flèches, J/L, K, M, F, C.
- Menu qualité, vitesse et statistiques (`encoded`, `buffered`, `dropped`, `bitrate`).
- Fin de lecture: épisode suivant, autoplay, retour à la fiche.
- Sous-titres et pistes audio dans le menu.

Critère: toutes les actions sont utilisables au clavier et à la souris, sans perte de position.

### Phase 4. Pistes et sous-titres

- Sous-titres WebVTT générés depuis les pistes embarquées.
- Sous-titres externes et préférences de langue.
- Piste audio par session: `-map 0:a:<index>`, position conservée.
- Sous-titres image: burn-in avec avertissement.
- Style, taille, décalage, position.

Critère: changer de piste audio ou de sous-titre conserve la position à la seconde près.

### Phase 5. Direct play et codecs

- Détection des capacités du navigateur, pas seulement du conteneur.
- Remux sans réencodage quand le codec est supporté.
- HEVC, AV1, HDR: décision directe, remux ou tone mapping.
- Audio non supporté: transcodage audio seul.
- Direct play avec HTTP Range et saut natif.
- Message clair quand le direct play n'est pas possible.

Critère: un MP4 H.264/AAC part en direct, un MKV HEVC part en HLS, et le saut fonctionne dans les deux.

### Phase 6. Résilience et tests

- Retry avec backoff sur 503, 404 et coupure réseau.
- Session perdue ou serveur redémarré: nouvelle session à la position courante.
- Messages d'erreur actionnables.
- Tests unitaires du registre et du calcul de keyframe.
- Tests d'intégration ffmpeg avec un fichier court.
- Test navigateur du MSE: lecture, saut avant, saut arrière, changement de qualité.
- Matrice de saut: buffer, encodé, hors encodé, avant rétention, arrière rétention.

Critère: aucun ffmpeg orphelin après arrêt, et la matrice de saut passe sur Chrome et Safari.

## Cas d'usage à couvrir

- Démarrer à 0, reprendre, recommencer.
- Saut dans le buffer, dans l'encodé, au-delà de l'encodé, en arrière dans et hors rétention.
- Glissement rapide, double-clic, raccourcis clavier.
- Changement de qualité, de vitesse, de piste audio, de sous-titre.
- Coupure réseau, 503, 404, session perdue, serveur redémarré.
- Deux clients sur le même item, un en direct et un en transcodage.
- Plein écran, PiP, fin de lecture, épisode suivant.
- Direct play, remux, transcodage complet.

## Risques

- Le redémarrage ffmpeg ajoute une latence de une à trois secondes sur NVENC.
- Le keyframe avant la cible peut être dix secondes plus tôt.
- Plusieurs sessions augmentent le disque et l'usage GPU. Le plafond et le TTL sont obligatoires.
- Le changement de piste audio par nouvelle session est simple mais peu fluide. Une version ultérieure peut utiliser plusieurs `SourceBuffer`.
- Le Picture-in-Picture impose de posséder l'élément vidéo, donc de quitter le lecteur Rune pour la surface vidéo.
