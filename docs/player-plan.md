# Video player plan

Goal: a player that covers the cases a recent player handles, with seeking outside the encoded window as the central case. Today a seek to one hour waits for a transcode from zero or fails, because one ffmpeg session belongs to the item and always starts at 0.

## Core decisions

### 1. A playback session, not an item session

The registry must be keyed by `session_id`, not `item_id`. A session carries:

- `item_id`
- `start_seconds`: real position of the first segment
- `quality`, `speed`
- `playhead_seconds`: position reported by the client
- `created_at`, `last_seen`
- `work_dir`, `pid`, `paused`

One item can have several live sessions, for example one at 0 and one at 3600 after a seek. An idle session stops after a timeout. The number of sessions per item is bounded.

### 2. Session API

New routes:

```
POST /api/v1/items/{id}/playback-session
  { quality, speed, start_seconds, mode }
  -> { session_id, playlist_url, start_seconds, duration_seconds, ... }

GET  /api/v1/playback/{session_id}/master.m3u8
GET  /api/v1/playback/{session_id}/{segment}
POST /api/v1/playback/{session_id}/position   { position_seconds }
POST /api/v1/playback/{session_id}/stop
```

The current routes stay for compatibility and create an implicit session. Playlist and segment URLs contain the `session_id`, so a segment can never be served from another session.

### 3. Absolute time on the client

A session playlist is relative to `start_seconds`. The client always computes:

```
absolute_position = start_seconds + media_time
```

The bar, current time and buffered time use `absolute_position`. A seek to 3600 creates a session whose `start_seconds` is the nearest keyframe before 3600, then the client seeks to `3600 - start_seconds` in the media.

### 4. Video element owned by the app

Rune hides its `<video>`. For Picture-in-Picture, subtitle tracks, audio tracks, fullscreen, Media Session and statistics, the app must own its own `<video>` overlaid on the canvas, or extend the Rune API. The plan recommends the owned element, with:

- position and size synced with the video area of the layout
- `pointer-events: none` except on the controls
- shown only while the player is open over the page
- MSE for HLS, direct source for direct play

## Seek policy

| Situation | Behavior |
|---|---|
| Target inside the MSE buffer | local `currentTime`, no server request |
| Target inside the encoded window but not buffered | the MSE fetcher advances to the target |
| Target beyond the encoded window | new session at `target - margin`, new playlist, MSE reset |
| Target backward inside the retention window | play from the buffer or retained segments |
| Target backward outside retention | new session at `target - margin` |
| Fast drag on the bar | no session during the drag, one session when it ends |
| Quality or speed changed | new session at the current position, not 0 |

The safety margin is two segments. The server picks the nearest keyframe before the target and returns `start_seconds`. The client displays the absolute position.

## Use case catalogue

### Start and resume

- Start at zero.
- Explicit resume: `Resume at 1:02:03` and `Start over`.
- Resume per episode, not only per series.
- Resume synced across devices.
- Mark as watched at the end, or after a configurable threshold.
- Resume after a server restart or a page reload.
- Resume after a quality, speed or audio track change.
- Default behavior choice: ask, resume, start over.

### Play and pause

- Play, pause, resume.
- Pause when the tab goes to the background, optional.
- Resume on visibility if the user allows it.
- Stop and save the position when the player closes (back arrow or Escape).
- Pause when the transcode stops, with a clear message.
- Resume after an empty buffer.
- Playback rate from 0.5x to 2x, preserving pitch.
- Skip backward and forward: `-10s`, `+30s`, `-5s`, `+5s` as configured.
- Play the next track or the next episode.
- End of playback: end screen, autoplay, return to the details page.

### Progress bar

- Current time, total duration, remaining time.
- Buffered range, distinct from the server encoded range.
- Encoded range shown during transcoding.
- Chapters and markers.
- Time preview on hover.
- Thumbnail preview on hover when available.
- Preview during drag, without starting a session.
- Keyboard seek and accessible value with ARIA.
- Auto-hide with the controls.
- Always visible while paused, in error, while buffering, and while a menu is open.
- Double-click or double-tap left and right for `-10s` and `+10s`.
- Drag on the bar with debounce, one session when it ends.
- Loading indicator when the target is not encoded yet.

### Controls and chrome

- Controls visible on load, then hidden after three seconds of inactivity while playing.
- Reappear on mouse move, tap, key, focus, and when a menu opens.
- Cursor hidden with the controls.
- Center play and pause overlay.
- Buffering spinner.
- Error overlay with `Retry`, `Change quality`, `Report`.
- Volume, mute, remembered volume.
- Fullscreen and exit fullscreen.
- Picture-in-Picture.
- Media Session: metadata, play, pause, seek, next and previous track, hardware keys and lock screen.
- Shortcuts: space, arrows, J/L, K, M, F, C, P, `,` and `.`.
- Context menu: quality, speed, audio, subtitles, statistics.
- Control auto-hide can be disabled in settings.

### Player settings

- Default quality: auto, source, 1080p, 720p, 480p, 360p.
- Default speed.
- Resume behavior.
- Autoplay the next episode.
- Countdown delay before the next episode.
- Automatically skip intro and credits.
- Subtitle size, color, background and position.
- Preferred audio and subtitle languages.
- Default volume and normalization.
- Control auto-hide and delay.
- Show statistics.
- Light, dark or system theme.
- Reset settings.
- Settings persisted per user, not only in the browser.

### Series and play queue

- `Next episode` button visible before the end.
- Autoplay countdown with cancel.
- Automatically move to the next episode.
- Skip the end credits.
- `Skip intro` button when a marker exists.
- Season and episode navigation.
- Play queue: next, previous, add to queue.
- Mark the episode watched and move on.
- Resume the series at the next unwatched episode.
- End screen with next episode, return to the series, and replay.

### Audio tracks and subtitles

- Choose the audio track per session, position preserved.
- Choose the default audio language.
- Subtitles on, off, forced.
- Embedded subtitles converted to WebVTT.
- External subtitles.
- Subtitle delay.
- Style and position.
- Image subtitles: burn-in with a warning.
- Subtitles in fullscreen and PiP.

### Quality, network and codecs

- Automatic quality based on bandwidth.
- Manual quality.
- Quality change without losing position.
- Data saver mode.
- Browser capability detection.
- Direct play, remux without re-encoding, full transcode.
- HEVC, AV1, HDR and tone mapping.
- Unsupported audio: audio-only transcode.
- Network drop: resume with backoff.
- Slow server: message, offer a lower quality.
- 503, 404, missing segment: retry, then an actionable error.

### Fullscreen, PiP and mobile

- Native fullscreen with accessible controls.
- PiP with play, pause and seek.
- Orientation and safe area on mobile.
- Touch gestures: tap for controls, double-tap to seek, vertical drag for volume or brightness when available.
- Control lock.
- Background audio playback when allowed.
- Resume after the screen locks.

### Accessibility

- Full keyboard navigation.
- Visible focus.
- ARIA values for the bar, volume and menus.
- Accessible subtitles.
- Sufficient contrast.
- Respect `prefers-reduced-motion`.
- Announce state changes: loading, error, next episode.

### Statistics and diagnostics

- Resolution, codecs, bitrate.
- `encoded`, `buffered`, `currentTime`, `duration`.
- Dropped frames, latency, buffer state.
- Session id and quality.
- Copy statistics button.

## Phases

### Phase 0. Foundations

- Extract `PlaySession` and a multi-session registry.
- Add session routes and lifecycle tests.
- Add `start_seconds` and absolute time in the UI.
- Stop idle sessions automatically and cap sessions.
- Metrics: live sessions, encoded, playhead, errors.

Criterion: two sessions of the same item coexist, each with its own segments, without collisions.

### Phase 1. Complete seek

- `-ss` before the ffmpeg input, nearest keyframe before the target.
- Session response with `start_seconds`.
- Reset the `MediaSource` and `SourceBuffer` on a session change.
- Debounce the drag and cancel the previous session.
- Backward seek outside retention: new session.
- UI states: `Seeking`, `Transcoding`, `Playing`, `Error`.

Criterion: seek to one hour with two minutes encoded. The first frame arrives in under three seconds on NVENC, the bar shows one hour, no 503, one ffmpeg after the drag.

### Phase 2. Buffer, pacing and retention

- Playhead reported by the client every second.
- `SIGSTOP` above 60 seconds ahead, `SIGCONT` below 30 seconds.
- Per-session retention, `ONERARRT_HLS_RETENTION_SECONDS`.
- Optional delete after read, `ONERARRT_HLS_REMOVE_ON_READ`.
- Disk cap per session and per item.
- Stall recovery: restart the fetcher, resume at the last complete segment.
- Separate `buffered` and `encoded` indicators.

Criterion: a client that seeks forward never grows the disk beyond the window, and a backward seek inside the window replays without ffmpeg.

### Phase 3. Playback surface and chrome

- `<video>` element owned by the app, positioned over the video area.
- Play, pause, resume, speed.
- Controls that hide after inactivity and return on movement, tap and key.
- Bar with current, duration, buffer, encoded, chapters and preview.
- Fullscreen, PiP, Media Session.
- Loading and error overlays.
- Full keyboard shortcuts.

Criterion: every playback action works with mouse, keyboard and touch, and the controls never hide an error or buffering state.

### Phase 4. Settings and preferences

- Player settings menu.
- Per-user persistence.
- Quality, speed, resume, autoplay, subtitles, audio, volume, controls.
- Preferred languages.
- Optional statistics.

Criterion: a setting changes behavior on the next load, without a server restart.

### Phase 5. Series and play queue

- Next episode, autoplay and countdown.
- Skip intro and credits when markers exist.
- Play queue.
- Per-episode resume.
- End screen.

Criterion: after an episode, the next one starts at the right position, or the user can cancel the countdown.

### Phase 6. Tracks, subtitles and audio

- WebVTT from embedded tracks.
- External subtitles and style.
- Audio track per session, position preserved.
- Burn-in for image subtitles.

Criterion: changing the audio track or subtitle keeps the position within one second.

### Phase 7. Direct play, codecs and network

- Real browser capability detection.
- Remux without re-encoding.
- HEVC, AV1, HDR, tone mapping.
- Audio-only transcode.
- Direct play with HTTP Range.
- Network resume and backoff.

Criterion: an H.264/AAC MP4 plays directly, an HEVC MKV plays over HLS, and seeking works in both.

### Phase 8. Resilience, accessibility and tests

- Lost session or restarted server: new session at the current position.
- Actionable error messages.
- Unit tests for the registry and keyframe math.
- ffmpeg integration tests.
- Browser MSE tests: play, seek, quality, tracks.
- Seek matrix and failure matrix.
- Accessibility audit.

Criterion: no orphan ffmpeg after stop, and the seek matrix passes on Chrome and Safari.

## Seek matrix

| Target | Current session | Action |
|---|---|---|
| Inside the buffer | yes | local seek |
| Inside the encoded window | yes | fetcher advances |
| Beyond the encoded window | no | new session |
| Backward inside retention | yes | local seek or fetcher |
| Backward outside retention | no | new session |
| Drag in progress | no | preview only |
| Drag finished | depends on target | one action |

## Risks

- Restarting ffmpeg adds one to three seconds of latency on NVENC.
- The keyframe before the target can be ten seconds earlier.
- Several sessions increase disk and GPU use. The cap and TTL are mandatory.
- Changing the audio track with a new session is simple but not fluid. A later version can use several `SourceBuffer`s.
- Rune draws the video into its canvas, so browser text tracks never show natively: the app attaches a WebVTT track with `Player::add_text_track` and draws the active cue itself with `Player::active_text_cue`, and asks for Picture-in-Picture with `Player::request_picture_in_picture` (anomalyco/rune#4045, shipped in dev `8a154c0e`).
- Per-user settings need server storage, not only `localStorage`.
